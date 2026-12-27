//! A server's long-lived answers: a WebSocket session ([`websocket`]) and an SSE/NDJSON stream
//! ([`events`]), each sending a replay and then a client queue of JSON lines.
//!
//! A client that reads slower than the feed is sent what it can take: the lines waiting are
//! sent in one [`batch`], in which a [`LATEST_ONLY`] line that a newer one of its type follows
//! is left out (events and replies always go). The socket's send buffer is kept small
//! ([`SEND_BUFFER`]), a write not taken whole within [`WRITE_STALL`] ([`Bounded`]) closes the
//! connection, and so does a line still unsent [`MAX_BEHIND`] after it was taken from the
//! queue: a client that stops reading costs a bounded queue and no further work.

use std::io::Write;
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::server::Conn;
use crate::sse::{self, Format};
use crate::ws::{self, Message};

/// A ping goes to a quiet WebSocket this often; an idle stream gets its keep-alive as often.
pub const KEEPALIVE: Duration = Duration::from_secs(15);
/// Line types that only their newest instance matters of (snapshots): an older one waiting
/// behind a newer one is not sent.
pub const LATEST_ONLY: [&str; 2] = ["spectrum", "status"];
/// A write the client has not taken whole after this long ends the connection.
pub const WRITE_STALL: Duration = Duration::from_secs(15);
/// A line still unsent this long after it was taken from the queue ends the connection.
pub const MAX_BEHIND: Duration = Duration::from_secs(30);
/// The send buffer asked of the system for a stream's socket, bytes (Unix; the system may
/// double it).
pub const SEND_BUFFER: usize = 64 * 1024;

/// `first` and the lines waiting behind it in `rx`, in order, less each [`LATEST_ONLY`] line
/// that a later line of the same type follows.
pub fn batch(first: Arc<str>, rx: &Receiver<Arc<str>>) -> Vec<Arc<str>> {
    let mut v = vec![first];
    v.extend(rx.try_iter());
    if v.len() < 2 {
        return v;
    }
    let types: Vec<&str> = v.iter().map(|l| sse::type_of(l)).collect();
    let keep: Vec<bool> = (0..v.len())
        .map(|i| !LATEST_ONLY.contains(&types[i]) || !types[i + 1..].contains(&types[i]))
        .collect();
    v.into_iter().zip(keep).filter(|p| p.1).map(|p| p.0).collect()
}

/// A socket's write side whose every write is taken whole within `limit`, else fails
/// (`TimedOut`; the connection is then of no further use).
pub struct Bounded {
    pub s: TcpStream,
    pub limit: Duration,
}

impl Bounded {
    pub fn new(s: TcpStream) -> Bounded {
        Bounded { s, limit: WRITE_STALL }
    }
}

impl Write for Bounded {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let end = Instant::now() + self.limit;
        let mut rest = b;
        while !rest.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the client takes nothing"));
            }
            self.s.set_write_timeout(Some(left))?;
            match self.s.write(rest) {
                Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                Ok(n) => rest = &rest[n..],
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.s.flush()
    }
}

/// Ask for a [`SEND_BUFFER`]-byte send buffer on `s` (Unix; elsewhere the system's stays).
pub fn small_send_buffer(s: &TcpStream) {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let v = SEND_BUFFER as libc::c_int;
        // SAFETY: `s` holds an open socket; the option value is a c_int of the size passed
        unsafe {
            libc::setsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_SNDBUF, (&v as *const libc::c_int).cast(),
                             std::mem::size_of::<libc::c_int>() as libc::socklen_t);
        }
    }
    #[cfg(not(unix))]
    let _ = s;
}

/// Run a WebSocket session on `conn` (a GET the guard passed): the handshake, then `replay`
/// and every queued line as a text message (a ping when idle), while each text message the
/// client sends goes to `on_text` with a sender for this connection's own answers. Returns when
/// either side closes, or the client falls behind (see the module notes).
pub fn websocket(mut conn: Conn, replay: Vec<Arc<str>>, rx: Receiver<Arc<str>>,
                 own: std::sync::mpsc::SyncSender<Arc<str>>, mut on_text: impl FnMut(&str, &std::sync::mpsc::SyncSender<Arc<str>>)) {
    let head = match ws::handshake(&conn.req) {
        Ok(h) => h,
        Err(r) => {
            conn.respond(&r);
            return;
        }
    };
    if conn.stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let _ = conn.reader.get_ref().set_read_timeout(None);
    small_send_buffer(&conn.stream);
    let w = Arc::new(Mutex::new(conn.stream.try_clone().ok().map(Bounded::new)));
    let w2 = w.clone();
    let writer = std::thread::Builder::new().name("web-ws-write".into()).spawn(move || {
        let send = |text: &str| -> bool {
            let mut g = w2.lock().unwrap();
            match g.as_mut() {
                Some(s) => ws::send_text(s, text).is_ok(),
                None => false,
            }
        };
        let mut ok = replay.iter().all(|l| send(l));
        'run: while ok {
            match rx.recv_timeout(KEEPALIVE) {
                Ok(l) => {
                    let got = Instant::now();
                    for l in batch(l, &rx) {
                        if got.elapsed() > MAX_BEHIND || !send(&l) {
                            ok = false;
                            continue 'run;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let mut g = w2.lock().unwrap();
                    ok = g.as_mut().is_some_and(|s| s.write_all(&ws::frame_bytes(ws::OP_PING, b"", None)).is_ok());
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Some(mut s) = w2.lock().unwrap().take() {
            // a client that stopped reading gets no close frame (it would wait out WRITE_STALL)
            if ok {
                let _ = ws::send_close(&mut s, 1001, false);
            }
            // the reader's read ends with the socket
            let _ = s.s.shutdown(std::net::Shutdown::Both);
        }
    });
    let mut rd = ws::Reader::server(&mut conn.reader);
    loop {
        match rd.next() {
            Ok(Message::Text(t)) => on_text(&t, &own),
            Ok(Message::Ping(p)) => {
                let mut g = w.lock().unwrap();
                if let Some(s) = g.as_mut() {
                    let _ = s.write_all(&ws::frame_bytes(ws::OP_PONG, &p, None));
                }
            }
            Ok(Message::Close(_)) => {
                if let Some(mut s) = w.lock().unwrap().take() {
                    let _ = ws::send_close(&mut s, 1000, false);
                }
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    drop(own);
    if let Some(s) = w.lock().unwrap().take() {
        let _ = s.s.shutdown(std::net::Shutdown::Both);
    }
    let _ = conn.stream.shutdown(std::net::Shutdown::Both);
    if let Ok(h) = writer {
        // the writer ends at its next write or keep-alive (the socket is shut)
        drop(h);
    }
}

/// Run an SSE (or `?format=ndjson`) stream on `conn`: `replay`, then every queued line.
pub fn events(conn: Conn, replay: Vec<Arc<str>>, rx: Receiver<Arc<str>>) {
    let f = Format::of(&conn.req);
    small_send_buffer(&conn.stream);
    if let Ok(s) = conn.stream.try_clone() {
        let _ = sse::stream(&mut Bounded::new(s), f, replay, rx, KEEPALIVE);
    }
    let _ = conn.stream.shutdown(std::net::Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<Arc<str>> {
        v.iter().map(|&s| Arc::from(s)).collect()
    }

    #[test]
    fn a_batch_keeps_events_and_the_newest_snapshots() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Arc<str>>(16);
        for l in ["{\"db\":[1],\"type\":\"spectrum\"}", "{\"type\":\"log\",\"text\":\"a\"}",
                  "{\"state\":\"idle\",\"type\":\"status\"}", "{\"db\":[2],\"type\":\"spectrum\"}",
                  "{\"id\":1,\"type\":\"reply\"}", "{\"state\":\"linked\",\"type\":\"status\"}"] {
            tx.send(l.into()).unwrap();
        }
        let first = rx.recv().unwrap();
        assert_eq!(batch(first, &rx), lines(&["{\"type\":\"log\",\"text\":\"a\"}", "{\"db\":[2],\"type\":\"spectrum\"}",
                                               "{\"id\":1,\"type\":\"reply\"}", "{\"state\":\"linked\",\"type\":\"status\"}"]));
        // one line alone goes as it is
        tx.send("{\"db\":[3],\"type\":\"spectrum\"}".into()).unwrap();
        let first = rx.recv().unwrap();
        assert_eq!(batch(first, &rx), lines(&["{\"db\":[3],\"type\":\"spectrum\"}"]));
    }
}
