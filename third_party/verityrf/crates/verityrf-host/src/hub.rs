//! The host's shared side: the settings (`Host`), the command, data and KISS clients, every
//! line written (one write per call, never split), the ordered delivery to the data port, the
//! host log, and the status the GUI's status port shows (taken from the lines themselves).

use std::io::Write;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use verityrf_audio::now;
use verityrf_log::RotatingFile;

use crate::activity::{self, Activity, ClientEvent, ClientPort, Entry, LinkNote};
use crate::iface::Constellation;
use crate::lights::LightEvent;
use crate::commands::{Host, HostOut, HostTimer};
use crate::deliver::Deliverer;
use crate::timers::TimerQueue;
use crate::kiss;
use crate::protocol::encode_lines;

/// What the status port reports (updated from the host lines as they are written).
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LinkStatus {
    pub state: String,
    pub peer: Option<String>,
    pub ptt: bool,
    pub busy: bool,
    pub bitrate_tx: Option<String>,
    pub bitrate_rx: Option<String>,
    pub snr: Option<f64>,
    pub buffer: Option<u64>,
    pub audio_ok: bool,
    pub cmd_client: bool,
    pub data_client: bool,
    pub kiss_clients: usize,
    /// The command client's address:port.
    pub cmd_peer: Option<String>,
    /// The data client's address:port.
    pub data_peer: Option<String>,
    /// Each KISS client's address:port.
    pub kiss_peers: Vec<String>,
    /// The devices the engine could not open (empty: none; `crate::fault`).
    pub faults: Vec<crate::fault::Fault>,
}

/// What a new client on the command or data port does to the current one (`host.new_client`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewClient {
    /// The current client is shut and the new one taken.
    #[default]
    Replace,
    /// The current client stays; the new connection is closed at once.
    Reject,
}

impl NewClient {
    /// `"replace"` or `"reject"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "replace" => Some(NewClient::Replace),
            "reject" => Some(NewClient::Reject),
            _ => None,
        }
    }
}

/// A connected client: where its output goes, its address and the local port it came in on.
pub struct Client {
    out: Sink,
    peer: SocketAddr,
    port: u16,
}

/// A client's output: a TCP port's stream, or one channel of a host WebSocket.
enum Sink {
    Tcp(TcpStream),
    Ws(Arc<WsWriter>, u8),
}

/// The write side of a host WebSocket, shared by its channels (`crate::host_ws`).
pub struct WsWriter {
    s: Mutex<Option<TcpStream>>,
}

impl WsWriter {
    pub fn new(s: TcpStream) -> Arc<Self> {
        Arc::new(WsWriter { s: Mutex::new(Some(s)) })
    }

    /// One binary message: `tag`, then `payload`.
    pub fn send(&self, tag: u8, payload: &[u8]) -> std::io::Result<()> {
        let mut msg = Vec::with_capacity(payload.len() + 1);
        msg.push(tag);
        msg.extend_from_slice(payload);
        match lock(&self.s).as_mut() {
            Some(s) => verityrf_web::ws::send_binary(s, &msg),
            None => Err(std::io::Error::from(std::io::ErrorKind::NotConnected)),
        }
    }

    /// A ping frame.
    pub fn ping(&self) -> std::io::Result<()> {
        match lock(&self.s).as_mut() {
            Some(s) => s.write_all(&verityrf_web::ws::frame_bytes(verityrf_web::ws::OP_PING, b"", None)),
            None => Err(std::io::Error::from(std::io::ErrorKind::NotConnected)),
        }
    }

    /// A pong frame answering a ping's `payload`.
    pub fn pong(&self, payload: &[u8]) {
        if let Some(s) = lock(&self.s).as_mut() {
            let _ = s.write_all(&verityrf_web::ws::frame_bytes(verityrf_web::ws::OP_PONG, payload, None));
        }
    }

    /// A close frame with `code` and `reason`, then the connection shut; later writes fail.
    pub fn close(&self, code: u16, reason: &str) {
        if let Some(mut s) = lock(&self.s).take() {
            let _ = verityrf_web::ws::send_close_reason(&mut s, code, reason);
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}

/// Close codes of a host WebSocket.
pub mod close {
    /// The engine is stopping or restarting.
    pub const STOPPING: u16 = 1001;
    /// A newer client took the command and data ports (`host.new_client = "replace"`).
    pub const REPLACED: u16 = 4001;
    /// Another client holds the command and data ports (`host.new_client = "reject"`).
    pub const REJECTED: u16 = 4002;
    /// A message the protocol does not allow (not binary).
    pub const PROTOCOL: u16 = 4003;
}

impl Client {
    /// A TCP port's client.
    pub fn tcp(s: TcpStream, peer: SocketAddr) -> Client {
        let port = s.local_addr().map(|a| a.port()).unwrap_or(0);
        Client { out: Sink::Tcp(s), peer, port }
    }

    /// One channel (`tag`) of a host WebSocket accepted on local port `port`.
    pub fn websocket(w: Arc<WsWriter>, tag: u8, peer: SocketAddr, port: u16) -> Client {
        Client { out: Sink::Ws(w, tag), peer, port }
    }

    fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        match &mut self.out {
            Sink::Tcp(s) => s.write_all(data),
            Sink::Ws(w, tag) => w.send(*tag, data),
        }
    }

    /// The connection ended by the modem: a TCP stream shut; a WebSocket closed with `code`.
    fn end(&self, code: u16, reason: &str) {
        match &self.out {
            Sink::Tcp(s) => {
                let _ = s.shutdown(Shutdown::Both);
            }
            Sink::Ws(w, _) => w.close(code, reason),
        }
    }

    /// The address shown for the client: `ADDR`, or `ws:ADDR` for a WebSocket.
    fn label(&self) -> String {
        match self.out {
            Sink::Tcp(_) => self.peer.to_string(),
            Sink::Ws(..) => format!("ws:{}", self.peer),
        }
    }
}

/// A line for the log / status port: `>` from the client, `<` to it, `#` a note.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LogLine {
    pub t: f64,
    pub dir: String,
    pub text: String,
}

type Listener = Box<dyn Fn(&LogLine) + Send + Sync>;

/// What the hub reports beside the log lines (the status port's further messages).
#[derive(Debug, Clone, PartialEq)]
pub enum HubEvent {
    /// An activity log line.
    Activity(Entry),
    /// A good frame's received symbol points.
    Constellation(Constellation),
    /// A burst light lit.
    Light(LightEvent),
    /// A data frame heard on a link: how much of its start and end carried no signal.
    Edges(FrameEdges),
    /// A burst heard on a link: its frequency offset (HF).
    Offset(crate::offset::Sample),
    /// A link runner's note (after its activity line).
    Note(LinkNote),
}

/// The time at a received frame's start and at its end whose symbols carried no signal while
/// the rest were clean (its transmitter keyed late or released early), s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameEdges {
    pub head: f64,
    pub tail: f64,
}

type EventListener = Box<dyn Fn(&HubEvent) + Send + Sync>;

/// Where received link data goes instead of the data port (the Tests page's driver).
pub type Tap = Box<dyn Fn(&[u8]) + Send + Sync>;

pub struct Hub {
    pub host: Mutex<Host>,
    cmd: Mutex<Option<Client>>,
    data: Mutex<Option<Client>>,
    kiss: Mutex<Vec<Client>>,
    reject_new: AtomicBool,
    /// How many times the command port's client has left (`ClientGone`), and when last.
    cmd_left: Mutex<(u64, f64)>,
    deliverer: Deliverer,
    /// The host's timers (`HostOut::after`), all on one thread.
    timers: TimerQueue<HostTimer>,
    log: Mutex<Option<RotatingFile>>,
    status: Mutex<LinkStatus>,
    listeners: Mutex<Vec<Listener>>,
    activity: Mutex<Activity>,
    activity_file: Mutex<Option<(String, RotatingFile)>>,
    events: Mutex<Vec<EventListener>>,
    tap: Mutex<Option<Tap>>,
    /// Every write, kept for tests (None: not kept).
    pub capture: Mutex<Option<Vec<(f64, Vec<String>)>>>,
    pub delivered: Mutex<Option<Vec<Vec<u8>>>>,
    /// The speed test's level steering of this station's receive side.
    pub steer: Arc<crate::steer::Steer>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Hub {
    /// `log`: the host log file (every line to and from the clients, with times).
    pub fn new(host: Host, log: Option<RotatingFile>) -> Arc<Self> {
        Arc::new_cyclic(|weak: &std::sync::Weak<Hub>| {
            let w = weak.clone();
            Hub {
                host: Mutex::new(host),
                cmd: Mutex::new(None),
                data: Mutex::new(None),
                kiss: Mutex::new(Vec::new()),
                reject_new: AtomicBool::new(false),
                cmd_left: Mutex::new((0, 0.0)),
                deliverer: Deliverer::new(move |b| {
                    if let Some(h) = w.upgrade() {
                        h.deliver(&b);
                    }
                }),
                timers: {
                    let w = weak.clone();
                    TimerQueue::new(move |t: HostTimer| {
                        if let Some(hub) = w.upgrade() {
                            let mut out = HubOut(hub.clone());
                            hub.host().fire(t, &mut out);
                        }
                    })
                },
                log: Mutex::new(log),
                status: Mutex::new(LinkStatus { state: "idle".into(), audio_ok: true,
                                                ..Default::default() }),
                listeners: Mutex::new(Vec::new()),
                activity: Mutex::new(Activity::new(8300)),
                activity_file: Mutex::new(None),
                events: Mutex::new(Vec::new()),
                tap: Mutex::new(None),
                capture: Mutex::new(None),
                delivered: Mutex::new(None),
                steer: Default::default(),
            }
        })
    }

    pub fn host(&self) -> MutexGuard<'_, Host> {
        lock(&self.host)
    }

    /// Each of the hub's locks and whether it is free now.
    pub fn lock_probe(&self) -> Vec<(&'static str, bool)> {
        use crate::stuck::free;
        vec![("host", free(&self.host)), ("command client", free(&self.cmd)), ("data client", free(&self.data)),
             ("KISS clients", free(&self.kiss)), ("host log", free(&self.log)), ("status", free(&self.status)),
             ("log listeners", free(&self.listeners)), ("activity", free(&self.activity)),
             ("activity file", free(&self.activity_file)), ("command client departures", free(&self.cmd_left)), ("event listeners", free(&self.events)),
             ("data tap", free(&self.tap))]
    }

    /// Lines in one write (and logged, and seen by the status).
    pub fn send(&self, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let blob = encode_lines(lines);
        let mut c = lock(&self.cmd);
        let t = now();
        for l in lines {
            self.logline("<", l, t);
            self.track(l);
        }
        if let Some(cap) = lock(&self.capture).as_mut() {
            cap.push((t, lines.to_vec()));
        }
        if let Some(cl) = c.as_mut() {
            if cl.write(&blob).is_err() {
                let cl = c.take().unwrap();
                {
                    let mut st = lock(&self.status);
                    st.cmd_client = false;
                    st.cmd_peer = None;
                }
                lock(&self.activity).set_cmd_client(false, now());
                self.cmd_left();
                self.client_event(ClientPort::Command, cl.port, ClientEvent::Disconnected(cl.label()));
            }
        }
    }

    /// The command client left: counted, with the time.
    fn cmd_left(&self) {
        let mut g = lock(&self.cmd_left);
        *g = (g.0 + 1, now());
    }

    /// How many times the command client has left since the hub was made, and when it last
    /// did (0, 0.0: never).
    pub fn cmd_departures(&self) -> (u64, f64) {
        *lock(&self.cmd_left)
    }

    pub fn send1(&self, line: &str) {
        self.send(&[line.to_string()]);
    }

    /// A warning line in the activity log (and its subscribers), not tied to a host line.
    pub fn activity_warn(&self, text: &str) {
        self.activity_out(vec![Entry { t: now(), kind: "warn", text: text.into() }]);
    }

    /// A note in the host log (`#`).
    pub fn note(&self, text: &str) {
        self.logline("#", text, now());
    }

    pub fn logline(&self, dir: &str, text: &str, t: f64) {
        if let Some(f) = lock(&self.log).as_mut() {
            let _ = f.line(&format!("{t:.3} {dir} {text}"));
        }
        let ll = LogLine { t, dir: dir.into(), text: text.into() };
        for l in lock(&self.listeners).iter() {
            l(&ll);
        }
        let es = lock(&self.activity).on_line(dir, text, t);
        self.activity_out(es);
    }

    /// Be told of the hub's further events (activity lines).
    pub fn subscribe_events(&self, f: impl Fn(&HubEvent) + Send + Sync + 'static) {
        lock(&self.events).push(Box::new(f));
    }

    fn event(&self, e: HubEvent) {
        for l in lock(&self.events).iter() {
            l(&e);
        }
    }

    fn activity_out(&self, es: Vec<Entry>) {
        for e in es {
            if let Some((_, f)) = lock(&self.activity_file).as_mut() {
                activity::write_entry(f, &e);
            }
            self.event(HubEvent::Activity(e));
        }
    }

    /// A burst light lit.
    pub fn light(&self, e: LightEvent) {
        self.event(HubEvent::Light(e));
    }

    /// A good frame's received symbol points.
    pub fn constellation(&self, c: Constellation) {
        self.event(HubEvent::Constellation(c));
    }

    /// A burst heard on a link: its frequency offset.
    pub fn offset(&self, o: crate::offset::Sample) {
        self.event(HubEvent::Offset(o));
    }

    /// A data frame heard on a link: its edges without signal.
    pub fn frame_edges(&self, e: FrameEdges) {
        self.event(HubEvent::Edges(e));
    }

    /// A link runner's note for the activity log.
    pub fn link_note(&self, n: &LinkNote) {
        let es = lock(&self.activity).on_note(n, now());
        self.activity_out(es);
        self.event(HubEvent::Note(n.clone()));
    }

    /// The hardware PTT was released after being keyed longer than `max` s (`ptt.max`): a
    /// note in the host log and an activity line.
    pub fn ptt_max_released(&self, max: f64) {
        let t = now();
        let e = Activity::ptt_max(max, t);
        self.logline("#", &e.text, t);
        self.activity_out(vec![e]);
    }

    /// A warning the modem acted on: a note in the host log and an activity line.
    pub fn warn_and_note(&self, text: &str) {
        let t = now();
        self.logline("#", text, t);
        self.activity_out(vec![Entry { t, kind: "warn", text: text.to_string() }]);
    }

    /// A recording's warning (stopped, events dropped): a note in the host log and an
    /// activity line.
    pub fn record_warning(&self, text: &str) {
        self.warn_and_note(text);
    }

    /// The listener machine is at rest again (or a machine ended).
    pub fn machine_at_rest(&self) {
        let es = lock(&self.activity).at_rest(now());
        self.activity_out(es);
    }

    /// The activity log file's path (None: no file).
    pub fn activity_path(&self) -> Option<String> {
        lock(&self.activity_file).as_ref().map(|(p, _)| p.clone())
    }

    /// The activity log's command port (for its lines), its file (path, open file), and its
    /// clock (the repeating warnings).
    pub fn start_activity(self: &Arc<Self>, cmd_port: u16, file: Option<(String, RotatingFile)>) {
        {
            let mut a = lock(&self.activity);
            a.set_cmd_port(cmd_port);
            let on = lock(&self.status).cmd_client;
            a.set_cmd_client(on, now());
        }
        *lock(&self.activity_file) = file;
        let w = Arc::downgrade(self);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(1));
            let Some(h) = w.upgrade() else { return };
            let es = lock(&h.activity).tick(now());
            h.activity_out(es);
        });
    }

    /// Be told of every log line (the status port).
    pub fn subscribe(&self, f: impl Fn(&LogLine) + Send + Sync + 'static) {
        lock(&self.listeners).push(Box::new(f));
    }

    fn track(&self, l: &str) {
        let mut s = lock(&self.status);
        match l {
            "PTT ON" => s.ptt = true,
            "PTT OFF" => s.ptt = false,
            "BUSY ON" => s.busy = true,
            "BUSY OFF" => s.busy = false,
            "MISSING SOUNDCARD" => s.audio_ok = false,
            "DISCONNECTED" => {
                s.state = "idle".into();
                s.peer = None;
            }
            "PENDING" if s.state == "idle" => s.state = "connecting".into(),
            "CANCELPENDING" if s.state == "connecting" => s.state = "idle".into(),
            _ => {
                let w: Vec<&str> = l.split(' ').collect();
                match w[0] {
                    "CONNECTED" if w.len() >= 3 => {
                        s.state = "linked".into();
                        let mine = self.host.try_lock().map(|h| h.mycalls.clone()).unwrap_or_default();
                        s.peer = Some(if mine.iter().any(|c| c == w[1]) { w[2] } else { w[1] }.to_string());
                    }
                    "BITRATE" => {
                        let v = l["BITRATE ".len()..].to_string();
                        if l.ends_with("TX") { s.bitrate_tx = Some(v) } else { s.bitrate_rx = Some(v) }
                    }
                    "SN" => s.snr = w.get(1).and_then(|x| x.parse().ok()),
                    "BUFFER" => s.buffer = w.get(1).and_then(|x| x.parse().ok()),
                    _ => {}
                }
            }
        }
        if matches!(w0(l), "PTT" | "DISCONNECTED" | "PENDING" | "CANCELPENDING" | "CONNECTED" | "BUSY") {
            // the rig's reads: on while keyed until a known release is near, gated in a link; quiet (clients' changes
            // refused) in a link or while keyed, not for a busy channel (the status port adds a tune running)
            let (hold, link) = (s.ptt, s.state != "idle");
            let quiet = link || s.ptt;
            drop(s);
            if let Some(r) = verityrf_audio::hamlib::current() {
                r.set_poll_gates(hold, link);
                r.set_quiet(quiet);
            }
        }
    }

    pub fn status(&self) -> LinkStatus {
        lock(&self.status).clone()
    }

    /// The devices the engine could not open (`crate::fault`).
    pub fn set_faults(&self, faults: Vec<crate::fault::Fault>) {
        lock(&self.status).faults = faults;
    }

    pub fn faults(&self) -> Vec<crate::fault::Fault> {
        lock(&self.status).faults.clone()
    }

    pub fn set_audio_ok(&self, ok: bool) {
        lock(&self.status).audio_ok = ok;
        let es = lock(&self.activity).set_audio_ok(ok, now());
        self.activity_out(es);
    }

    // --- clients ---------------------------------------------------------------------------

    /// The policy for a new client on the command and data ports.
    pub fn set_new_client(&self, p: NewClient) {
        self.reject_new.store(p == NewClient::Reject, Ordering::Relaxed);
    }

    pub fn new_client(&self) -> NewClient {
        if self.reject_new.load(Ordering::Relaxed) { NewClient::Reject } else { NewClient::Replace }
    }

    /// A client event: a `#` note in the host log and an activity line.
    fn client_event(&self, port: ClientPort, n: u16, ev: ClientEvent) {
        let t = now();
        let e = activity::client_line(port, n, &ev, t);
        self.logline("#", &e.text, t);
        self.activity_out(vec![e]);
    }

    /// A new client on a single-client port: taken (the old one shut) under `Replace`, or shut
    /// at once under `Reject` while another is connected. Returns whether it was taken.
    fn join(&self, slot: &Mutex<Option<Client>>, port: ClientPort, new: Client) -> bool {
        let (n, label) = (new.port, new.label());
        let mut c = lock(slot);
        let ev = match c.as_ref() {
            Some(old) if self.new_client() == NewClient::Reject => {
                let ev = ClientEvent::Rejected(label, old.label());
                drop(c);
                new.end(close::REJECTED, "another client holds the modem");
                self.client_event(port, n, ev);
                return false;
            }
            Some(old) => ClientEvent::Replaced(old.label(), label.clone()),
            None => ClientEvent::Connected(label.clone()),
        };
        if let Some(old) = c.take() {
            old.end(close::REPLACED, "replaced by a newer client");
        }
        *c = Some(new);
        {
            let mut st = lock(&self.status);
            match port {
                ClientPort::Command => {
                    st.cmd_client = true;
                    st.cmd_peer = Some(label.clone());
                }
                _ => {
                    st.data_client = true;
                    st.data_peer = Some(label.clone());
                }
            }
        }
        if port == ClientPort::Command {
            lock(&self.activity).set_cmd_client(true, now());
        }
        drop(c);
        self.client_event(port, n, ev);
        true
    }

    /// A new command client (`s`: a clone of its stream, `peer`: its address), under the
    /// `host.new_client` policy. Returns whether it was taken (if not, `s` is shut).
    pub fn join_cmd(&self, s: TcpStream, peer: SocketAddr) -> bool {
        self.join(&self.cmd, ClientPort::Command, Client::tcp(s, peer))
    }

    /// A new command client of any transport, as `join_cmd`.
    pub fn join_cmd_client(&self, c: Client) -> bool {
        self.join(&self.cmd, ClientPort::Command, c)
    }

    /// A new data client of any transport, as `join_data`.
    pub fn join_data_client(&self, c: Client) -> bool {
        self.join(&self.data, ClientPort::Data, c)
    }

    /// A new data client, as `join_cmd`.
    pub fn join_data(&self, s: TcpStream, peer: SocketAddr) -> bool {
        self.join(&self.data, ClientPort::Data, Client::tcp(s, peer))
    }

    /// The command client `peer` left (only if it is still the current one).
    pub fn cmd_gone(&self, peer: SocketAddr) {
        let mut c = lock(&self.cmd);
        if c.as_ref().map(|cl| cl.peer) == Some(peer) {
            let cl = c.take().unwrap();
            drop(c);
            {
                let mut st = lock(&self.status);
                st.cmd_client = false;
                st.cmd_peer = None;
            }
            lock(&self.activity).set_cmd_client(false, now());
            self.cmd_left();
            self.client_event(ClientPort::Command, cl.port, ClientEvent::Disconnected(cl.label()));
        }
    }

    /// The data client `peer` left (only if it is still the current one).
    pub fn data_gone(&self, peer: SocketAddr) {
        let mut c = lock(&self.data);
        if c.as_ref().map(|cl| cl.peer) == Some(peer) {
            let cl = c.take().unwrap();
            drop(c);
            {
                let mut st = lock(&self.status);
                st.data_client = false;
                st.data_peer = None;
            }
            self.client_event(ClientPort::Data, cl.port, ClientEvent::Disconnected(cl.label()));
            let ws = cl.label().starts_with("ws:").then_some(cl.port);
            let es = lock(&self.activity).data_closed(now(), ws);
            self.activity_out(es);
        }
    }

    fn kiss_status(&self, k: &[Client]) {
        let mut st = lock(&self.status);
        st.kiss_clients = k.len();
        st.kiss_peers = k.iter().map(|c| c.label()).collect();
    }

    /// Shut every client's connection (command, data, KISS): the engine stops. Their threads
    /// see the end of the stream and leave as when a client goes.
    pub fn close_clients(&self) {
        for slot in [&self.cmd, &self.data] {
            if let Some(c) = lock(slot).as_ref() {
                c.end(close::STOPPING, "the modem is stopping");
            }
        }
        for c in lock(&self.kiss).iter() {
            c.end(close::STOPPING, "the modem is stopping");
        }
    }

    /// A new KISS client (any number are served).
    pub fn add_kiss(&self, s: TcpStream, peer: SocketAddr) {
        self.add_kiss_client(Client::tcp(s, peer));
    }

    /// A new KISS client of any transport, as `add_kiss`.
    pub fn add_kiss_client(&self, c: Client) {
        let (n, label) = (c.port, c.label());
        let mut k = lock(&self.kiss);
        k.push(c);
        self.kiss_status(&k);
        drop(k);
        self.client_event(ClientPort::Kiss, n, ClientEvent::Connected(label));
    }

    pub fn kiss_gone(&self, peer: SocketAddr) {
        let mut k = lock(&self.kiss);
        let Some(i) = k.iter().position(|c| c.peer == peer) else { return };
        let cl = k.remove(i);
        self.kiss_status(&k);
        drop(k);
        self.client_event(ClientPort::Kiss, cl.port, ClientEvent::Disconnected(cl.label()));
    }

    // --- data ------------------------------------------------------------------------------

    /// Received bytes to the data port `delay` s from now, behind everything queued.
    pub fn deliver_later(&self, data: Vec<u8>, delay: f64) {
        self.deliverer.later(data, delay);
    }

    /// Received link data to `tap` instead of the data port (None: to the data port again).
    pub fn set_tap(&self, tap: Option<Tap>) {
        *lock(&self.tap) = tap;
    }

    fn deliver(&self, data: &[u8]) {
        let hex: String = data.iter().take(64).map(|b| format!("{b:02x}")).collect();
        if let Some(t) = lock(&self.tap).as_ref() {
            self.logline("D<", &format!("{} {hex}", data.len()), now());
            t(data);
            return;
        }
        let mut c = lock(&self.data);
        self.logline("D<", &format!("{} {hex}", data.len()), now());
        if let Some(d) = lock(&self.delivered).as_mut() {
            d.push(data.to_vec());
        }
        if let Some(cl) = c.as_mut() {
            if cl.write(data).is_err() {
                let cl = c.take().unwrap();
                drop(c);
                {
                    let mut st = lock(&self.status);
                    st.data_client = false;
                    st.data_peer = None;
                }
                self.client_event(ClientPort::Data, cl.port, ClientEvent::Disconnected(cl.label()));
            }
        }
    }

    /// A broadcast heard: its KISS frame to every KISS client.
    pub fn kiss_out(&self, content: &[u8]) {
        let f = kiss::frame(content);
        let hex: String = f.iter().map(|b| format!("{b:02x}")).collect();
        self.logline("K<", &format!("{} {hex}", f.len()), now());
        let mut k = lock(&self.kiss);
        let mut gone = Vec::new();
        k.retain_mut(|c| {
            let ok = c.write(&f).is_ok();
            if !ok {
                gone.push((c.port, c.label()));
            }
            ok
        });
        self.kiss_status(&k);
        drop(k);
        for (n, p) in gone {
            self.client_event(ClientPort::Kiss, n, ClientEvent::Disconnected(p));
        }
    }
}

/// `HostOut` onto the hub: lines written at once, timers on their own threads.
pub struct HubOut(pub Arc<Hub>);

impl HostOut for HubOut {
    fn send(&mut self, lines: &[String]) {
        self.0.send(lines);
    }
    fn after(&mut self, delay: f64, t: HostTimer) {
        self.0.timers.after(delay, t);
    }
}

/// A line's first word.
fn w0(l: &str) -> &str {
    l.split(' ').next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kiss_out_logs_the_frame() {
        let hub = Hub::new(Host::new(), None);
        let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let s = seen.clone();
        hub.subscribe(move |l| s.lock().unwrap().push((l.dir.clone(), l.text.clone())));
        hub.kiss_out(&[0x00, 0xC0, 0x41]);
        let v = seen.lock().unwrap();
        assert_eq!(v.as_slice(), &[("K<".to_string(), "6 c000dbdc41c0".to_string())]);
    }

    use std::io::Read;
    use std::net::TcpListener;

    /// A client connected to `l`: (client side, server side, the client's address).
    fn pair(l: &TcpListener) -> (TcpStream, TcpStream, SocketAddr) {
        let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (s, peer) = l.accept().unwrap();
        c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        (c, s, peer)
    }

    /// The client's socket was closed by the server (end of stream).
    fn closed(c: &mut TcpStream) -> bool {
        let mut b = [0u8; 64];
        matches!(c.read(&mut b), Ok(0) | Err(_))
    }

    fn activity_texts(hub: &Hub) -> Arc<Mutex<Vec<(&'static str, String)>>> {
        let seen: Arc<Mutex<Vec<(&'static str, String)>>> = Arc::default();
        let s = seen.clone();
        hub.subscribe_events(move |e| {
            if let HubEvent::Activity(a) = e {
                s.lock().unwrap().push((a.kind, a.text.clone()));
            }
        });
        seen
    }

    #[test]
    fn new_client_replaces() {
        let hub = Hub::new(Host::new(), None);
        let seen = activity_texts(&hub);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (mut c1, s1, p1) = pair(&l);
        assert!(hub.join_cmd(s1, p1));
        let (mut c2, s2, p2) = pair(&l);
        assert!(hub.join_cmd(s2, p2));
        assert!(closed(&mut c1));
        hub.send1("OK");
        let mut b = [0u8; 8];
        let n = c2.read(&mut b).unwrap();
        assert_eq!(&b[..n], b"OK\r");
        let st = hub.status();
        assert!(st.cmd_client);
        assert_eq!(st.cmd_peer, Some(p2.to_string()));
        hub.cmd_gone(p1);
        assert_eq!(hub.status().cmd_peer, Some(p2.to_string()));
        hub.cmd_gone(p2);
        let st = hub.status();
        assert!(!st.cmd_client);
        assert_eq!(st.cmd_peer, None);
        assert_eq!(*seen.lock().unwrap(), vec![
            ("info", format!("Command port {port}: client {p1} connected")),
            ("info", format!("Command port {port}: client {p1} replaced by {p2}")),
            ("info", format!("Command port {port}: client {p2} disconnected")),
        ]);
    }

    #[test]
    fn new_client_rejected() {
        let hub = Hub::new(Host::new(), None);
        hub.set_new_client(NewClient::Reject);
        let seen = activity_texts(&hub);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (mut c1, s1, p1) = pair(&l);
        assert!(hub.join_data(s1, p1));
        let (mut c2, s2, p2) = pair(&l);
        assert!(!hub.join_data(s2, p2));
        assert!(closed(&mut c2));
        assert_eq!(hub.status().data_peer, Some(p1.to_string()));
        hub.deliver(b"abc");
        let mut b = [0u8; 8];
        let n = c1.read(&mut b).unwrap();
        assert_eq!(&b[..n], b"abc");
        hub.data_gone(p2);
        assert!(hub.status().data_client);
        assert_eq!(*seen.lock().unwrap(), vec![
            ("info", format!("Data port {port}: client {p1} connected")),
            ("warn", format!("Data port {port}: client {p2} rejected ({p1} stays connected)")),
        ]);
        // once the first has left, a new one is taken
        hub.data_gone(p1);
        let (_c3, s3, p3) = pair(&l);
        assert!(hub.join_data(s3, p3));
        assert_eq!(hub.status().data_peer, Some(p3.to_string()));
    }

    #[test]
    fn kiss_clients_and_status_json() {
        let hub = Hub::new(Host::new(), None);
        hub.set_new_client(NewClient::Reject);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (_c1, s1, p1) = pair(&l);
        let (_c2, s2, p2) = pair(&l);
        hub.add_kiss(s1, p1);
        hub.add_kiss(s2, p2);
        let (_c3, s3, p3) = pair(&l);
        hub.join_cmd(s3, p3);
        let v = serde_json::to_value(hub.status()).unwrap();
        assert_eq!(v["kiss_clients"], 2);
        assert_eq!(v["kiss_peers"], serde_json::json!([p1.to_string(), p2.to_string()]));
        assert_eq!(v["cmd_client"], true);
        assert_eq!(v["cmd_peer"], p3.to_string());
        assert_eq!(v["data_client"], false);
        assert!(v["data_peer"].is_null());
        hub.kiss_gone(p1);
        let st = hub.status();
        assert_eq!((st.kiss_clients, st.kiss_peers), (1, vec![p2.to_string()]));
    }
}
