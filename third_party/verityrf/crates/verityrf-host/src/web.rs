//! The status port's web server (HTTP on one port, 8320 by default): the web interface, the
//! live feed as a WebSocket and as an event stream, and the `/api/…` endpoints, for any
//! [`Feed`] (the engine's status, the demo) and [`Api`].
//!
//! * `GET /` and `/assets/…`: the web interface (the same bundle the apps carry), no token
//!   needed (it holds no data).
//! * `GET /ws`: a WebSocket. The server sends the feed's JSON objects, one per text message
//!   (`hello`, `history`, the replayed `log`/`activity` lines, then `status`, `spectrum`, `log`,
//!   `activity`, `light`, `constellation` and `reply` as they come); the client sends commands
//!   as JSON text messages (`{"cmd":"host","line":"LISTEN ON"}`, see `status`).
//! * `GET /host`: the host interface (the command, data and KISS ports) over one WebSocket
//!   (`crate::host_ws`), when the server serves it.
//! * `GET /audio`: the received audio over a WebSocket (`crate::rx_audio`), when the server
//!   serves it.
//! * `GET /events`: the same objects as Server-Sent Events (event = the object's `type`), or as
//!   newline-delimited JSON with `?format=ndjson`, for scripts (`curl -N`). Read-only.
//! * `/api/NAME`: one endpoint per command of the interface ([`Api::endpoints`]): POST a JSON
//!   object of arguments (GET: none), the answer is the result as JSON, or
//!   `{"error":"…"}` with status 400.
//! * `GET /recordings/NAME` (or HEAD): a file of [`Api::recording`] (the engine: a recording or
//!   its sidecar, by the plain file name the `recordings` endpoint lists), streamed with its
//!   content type and `Content-Disposition: attachment`; a file still being written is sent as
//!   written so far, marked `X-VerityRF-Writing: 1`. Errors are `{"error":"…"}` (400 a name
//!   that is not a plain file name, 404 none such).
//! * `GET /logs/NAME` (or HEAD): a log file of [`Api::log_file`] (the engine: its activity, host
//!   or standard-error log or a rotated copy, by the name the `logs` endpoint lists), sent the
//!   same way as `text/plain; charset=utf-8`; the file being written is sent as written so far,
//!   marked `X-VerityRF-Writing: 1`. Errors as for `/recordings/NAME`.
//!
//! Every request but the interface's files passes [`verityrf_web::Guard`]: the token when one is
//! set, the Host header on a loopback bind, the Origin header always.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use verityrf_web::{assets, guard, stream, Conn, Guard, Response, Server};

/// Messages queued for one client before it is dropped (it reconnects and gets the replay).
pub const QUEUE: usize = 4096;
/// Connections served at once.
pub const MAX_CONNECTIONS: usize = 64;

/// A live feed of JSON objects with a replay for clients that join, and the commands its
/// WebSocket clients send.
pub trait Feed: Send + Sync {
    /// A new client: what brings it up to date (`hello` first), and its queue.
    fn join(&self) -> (Vec<Arc<str>>, Receiver<Arc<str>>, SyncSender<Arc<str>>);
    /// A command a WebSocket client sent; a reply goes to `own` (this client only).
    fn command(&self, v: &Value, own: &SyncSender<Arc<str>>);
}

/// The `/api/…` endpoints.
pub trait Api: Send + Sync {
    /// The endpoint names (the interface's command names).
    fn endpoints(&self) -> Vec<&'static str>;
    /// Run endpoint `name` with `args` (a JSON object).
    fn call(&self, name: &str, args: &Value) -> Result<Value, String>;
    /// The file `/recordings/NAME` sends; Err: the HTTP status and why.
    fn recording(&self, _name: &str) -> Result<FileBody, (u16, String)> {
        Err((404, "this server has no recordings".into()))
    }
    /// The file `/logs/NAME` sends; Err: the HTTP status and why.
    fn log_file(&self, _name: &str) -> Result<FileBody, (u16, String)> {
        Err((404, "this server offers no log files".into()))
    }
}

/// A file sent as it is on disk.
pub struct FileBody {
    pub file: std::fs::File,
    /// Bytes sent (from the start).
    pub len: u64,
    pub ctype: &'static str,
    /// The name the download is saved under.
    pub name: String,
    /// More headers.
    pub headers: Vec<(String, String)>,
}

/// The clients of a feed: bounded queues, a full or closed one dropped.
#[derive(Default)]
pub struct Clients(Mutex<Vec<SyncSender<Arc<str>>>>);

impl Clients {
    /// A new client's queue (receiver, and a sender for its own replies), registered.
    pub fn add(&self) -> (Receiver<Arc<str>>, SyncSender<Arc<str>>) {
        let (tx, rx) = std::sync::mpsc::sync_channel(QUEUE);
        self.0.lock().unwrap().push(tx.clone());
        (rx, tx)
    }

    /// Send `lines` to every client.
    pub fn send(&self, lines: &[Arc<str>]) {
        self.0.lock().unwrap().retain(|c| lines.iter().all(|l| match c.try_send(l.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }));
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Drop every client (their streams end).
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
}

/// Where and how the server listens.
#[derive(Clone)]
pub struct WebOptions {
    /// What the server is, for messages ("status port").
    pub what: &'static str,
    pub bind: String,
    pub port: u16,
    /// The token every request (but the interface's files) needs; None: none.
    pub token: Option<String>,
    /// A non-loopback bind needs the token (refused without one).
    pub require_token: bool,
    /// Paths served by their own handler, past the guard (`/host`, `/audio`); others: 404.
    pub routes: Vec<(&'static str, Route)>,
}

/// Serves one connection to a path of [`WebOptions::routes`].
pub type Route = Arc<dyn Fn(Conn) + Send + Sync>;

impl std::fmt::Debug for WebOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebOptions").field("what", &self.what).field("bind", &self.bind).field("port", &self.port)
            .field("token", &self.token.as_ref().map(|_| "set")).field("require_token", &self.require_token)
            .field("routes", &self.routes.iter().map(|r| r.0).collect::<Vec<_>>()).finish()
    }
}

/// The listen address of `bind:port`.
pub fn resolve(bind: &str, port: u16) -> Result<SocketAddr, String> {
    let b = bind.trim();
    let b = if b.is_empty() { "127.0.0.1" } else { b };
    let b = b.trim_start_matches('[').trim_end_matches(']');
    (b, port).to_socket_addrs().map_err(|e| format!("{b}: {e}"))?.next().ok_or_else(|| format!("{b}: no address"))
}

/// A running web server and the warning a wide bind logs.
pub struct Web {
    pub server: Server,
    pub warning: Option<String>,
}

/// Serve `feed` and `api` (see the module notes). Refuses a non-loopback bind without a token
/// when `opts.require_token`.
pub fn serve(opts: &WebOptions, feed: Arc<dyn Feed>, api: Arc<dyn Api>) -> Result<Web, String> {
    let addr = resolve(&opts.bind, opts.port)?;
    let warning = guard::bind_check(opts.what, &addr, opts.token.as_deref(), opts.require_token)?;
    let listener = std::net::TcpListener::bind(addr).map_err(|e| format!("{} {addr}: {e}", opts.what))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    let g = Guard::new(opts.token.as_deref(), &bound);
    let routes = opts.routes.clone();
    let handler: verityrf_web::server::Handler = Arc::new(move |c: Conn| handle(c, &g, &feed, &api, &routes));
    let server = Server::serve(listener, "verityrf-web", MAX_CONNECTIONS, handler).map_err(|e| e.to_string())?;
    Ok(Web { server, warning })
}

fn api_error(status: u16, text: &str) -> Response {
    Response::json(status, json!({"error": text}).to_string())
}

/// The answer to `/api/NAME`.
pub fn api_response(api: &dyn Api, name: &str, method: &str, body: &[u8]) -> Response {
    if !api.endpoints().contains(&name) {
        return api_error(404, &format!("no endpoint {name}"));
    }
    if method != "POST" && method != "GET" {
        return api_error(405, "POST (or GET without arguments)").with("Allow", "GET, POST");
    }
    let args: Value = if body.iter().all(|b| b.is_ascii_whitespace()) {
        json!({})
    } else {
        match serde_json::from_slice(body) {
            Ok(v @ Value::Object(_)) => v,
            _ => return api_error(400, "the arguments are a JSON object"),
        }
    };
    match api.call(name, &args) {
        Ok(v) => Response::json(200, v.to_string()),
        Err(e) => api_error(400, &e),
    }
}

fn handle(mut c: Conn, g: &Guard, feed: &Arc<dyn Feed>, api: &Arc<dyn Api>, routes: &[(&'static str, Route)]) {
    if let Some(r) = assets::static_response(&c.req) {
        c.respond(&r);
        return;
    }
    if let Err(r) = g.check(&c.req, c.peer.ip()) {
        c.respond(&r);
        return;
    }
    let path = c.req.path.clone();
    if let Some((_, r)) = routes.iter().find(|(p, _)| *p == path) {
        r(c);
        return;
    }
    match path.as_str() {
        "/ws" => {
            let (replay, rx, own) = feed.join();
            let f = feed.clone();
            stream::websocket(c, replay, rx, own, move |text, own| {
                if let Ok(v) = serde_json::from_str::<Value>(text) {
                    f.command(&v, own);
                }
            });
        }
        "/events" => {
            if !c.req.is_read() {
                c.respond(&Response::text(405, "GET only\n").with("Allow", "GET"));
                return;
            }
            let (replay, rx, own) = feed.join();
            drop(own);
            stream::events(c, replay, rx);
        }
        p => match p.strip_prefix("/api/") {
            Some(name) => {
                let r = api_response(api.as_ref(), name, &c.req.method, &c.req.body);
                c.respond(&r);
            }
            None => {
                if let Some(name) = p.strip_prefix("/recordings/") {
                    send_file(c, |n| api.recording(n), name)
                } else if let Some(name) = p.strip_prefix("/logs/") {
                    send_file(c, |n| api.log_file(n), name)
                } else {
                    c.respond(&Response::text(404, "not found\n"))
                }
            }
        },
    }
}

/// Answer `GET /recordings/NAME` or `/logs/NAME` with the file `open` gives for `name`: the
/// file's head, then its bytes copied from disk.
fn send_file(mut c: Conn, open: impl FnOnce(&str) -> Result<FileBody, (u16, String)>, name: &str) {
    if !c.req.is_read() {
        c.respond(&api_error(405, "GET only").with("Allow", "GET, HEAD"));
        return;
    }
    let fb = match open(name) {
        Ok(f) => f,
        Err((st, e)) => {
            c.respond(&api_error(st, &e));
            return;
        }
    };
    let safe: String = fb.name.chars().map(|ch| if ch.is_ascii_graphic() && ch != '"' && ch != '\\' { ch } else { '_' }).collect();
    let mut r = Response::new(200, fb.ctype, Vec::new())
        .with("Content-Disposition", format!("attachment; filename=\"{safe}\""))
        .with("Cache-Control", "no-store");
    for (k, v) in fb.headers {
        r = r.with(&k, v);
    }
    use std::io::{Read, Write};
    if c.stream.write_all(r.head(fb.len).as_bytes()).is_err() || c.req.method == "HEAD" {
        return;
    }
    let mut src = fb.file.take(fb.len);
    let _ = std::io::copy(&mut src, &mut c.stream);
    let _ = c.stream.flush();
}

/// Write `v` (an object with an `id`) as a `reply` to `own`.
pub fn reply(own: &SyncSender<Arc<str>>, id: &Value, cmd: &str, ok: bool, text: &str) {
    reply_data(own, id, cmd, ok, text, Value::Null);
}

/// A reply with `data` (left out when null).
pub fn reply_data(own: &SyncSender<Arc<str>>, id: &Value, cmd: &str, ok: bool, text: &str, data: Value) {
    if id.is_null() {
        return;
    }
    let mut m = json!({"type": "reply", "id": id, "cmd": cmd, "ok": ok, "text": text});
    if !data.is_null() {
        m["data"] = data;
    }
    let _ = own.try_send(m.to_string().into());
}
