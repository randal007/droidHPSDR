//! The server: accepts on a listener, one thread per connection (at most a set number at
//! once), reads the request and hands it to the handler with the connection. [`Server::stop`]
//! closes the listener and every open connection.

use std::collections::HashMap;
use std::io::BufReader;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::http::{Request, Response};

/// A request and its connection, for a handler.
pub struct Conn {
    pub req: Request,
    /// The connection's read side (past the request).
    pub reader: BufReader<TcpStream>,
    /// The connection's write side.
    pub stream: TcpStream,
    pub peer: SocketAddr,
}

impl Conn {
    /// Send `r` (HEAD: its head only).
    pub fn respond(&mut self, r: &Response) {
        let _ = r.write(&mut self.stream, self.req.method == "HEAD");
    }
}

pub type Handler = Arc<dyn Fn(Conn) + Send + Sync>;

type Open = Arc<Mutex<HashMap<u64, TcpStream>>>;

/// A running server.
pub struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    open: Open,
}

impl Server {
    /// Serve `listener`: each connection's request to `handler`, at most `max` at once (more
    /// are answered 503). `name` names the threads.
    pub fn serve(listener: TcpListener, name: &str, max: usize, handler: Handler) -> std::io::Result<Server> {
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let open: Open = Arc::default();
        let (st, op) = (stop.clone(), open.clone());
        let name = name.to_string();
        let ids = Arc::new(AtomicU64::new(0));
        std::thread::Builder::new().name(format!("{name}-accept")).spawn(move || {
            for s in listener.incoming() {
                if st.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(s) = s else {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                let id = ids.fetch_add(1, Ordering::Relaxed);
                {
                    let mut g = op.lock().unwrap();
                    if g.len() >= max {
                        drop(g);
                        let mut s = s;
                        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
                        let _ = Response::text(503, "too many connections\n").write(&mut s, false);
                        continue;
                    }
                    if let Ok(c) = s.try_clone() {
                        g.insert(id, c);
                    }
                }
                let (h, op2) = (handler.clone(), op.clone());
                let spawned = std::thread::Builder::new().name(format!("{name}-conn")).spawn(move || {
                    connection(s, h);
                    op2.lock().unwrap().remove(&id);
                });
                if spawned.is_err() {
                    op.lock().unwrap().remove(&id);
                }
            }
        })?;
        Ok(Server { addr, stop, open })
    }

    /// Bind `addr` and serve it (see [`Server::serve`]).
    pub fn bind(addr: SocketAddr, name: &str, max: usize, handler: Handler) -> std::io::Result<Server> {
        Server::serve(TcpListener::bind(addr)?, name, max, handler)
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Connections open now.
    pub fn open(&self) -> usize {
        self.open.lock().unwrap().len()
    }

    /// Stop accepting and close every open connection.
    pub fn stop(&self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        for (_, c) in self.open.lock().unwrap().drain() {
            let _ = c.shutdown(std::net::Shutdown::Both);
        }
        // wake the accept loop
        let mut a = self.addr;
        if a.ip().is_unspecified() {
            a.set_ip(if a.is_ipv4() { [127, 0, 0, 1].into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
        }
        let _ = TcpStream::connect_timeout(&a, Duration::from_millis(500));
    }
}

fn connection(s: TcpStream, handler: Handler) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(20)));
    let _ = s.set_nodelay(true);
    let Ok(peer) = s.peer_addr() else { return };
    let Ok(mut w) = s.try_clone() else { return };
    let mut reader = BufReader::new(s);
    match Request::read(&mut reader) {
        Ok(req) => handler(Conn { req, reader, stream: w, peer }),
        Err(Some(r)) => {
            let _ = r.write(&mut w, false);
        }
        Err(None) => {}
    }
}
