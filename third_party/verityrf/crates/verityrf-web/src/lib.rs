//! VerityRF's web layer, shared by the modem's status port and the observer's web server: a
//! small HTTP/1.1 server on `std::net` and threads ([`server`]), WebSocket ([`ws`]),
//! Server-Sent Events and NDJSON streams ([`sse`], [`stream`]), the Host/Origin/token checks
//! ([`guard`]), and the web interface bundle embedded ([`assets`]).

pub mod assets;
pub mod codec;
pub mod guard;
pub mod http;
pub mod server;
pub mod sse;
pub mod stream;
pub mod ws;

pub use assets::BUILD_ID;
pub use guard::Guard;
pub use http::{Request, Response};
pub use server::{Conn, Server};

/// GET `path` from `target` (`host:port` or a URL with `?token=`): the status and body.
pub fn get(target: &str, path: &str, timeout: std::time::Duration) -> std::io::Result<(u16, Vec<u8>)> {
    use std::io::Write;
    let t = ws::Target::parse(target).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let mut s = t.connect(timeout)?;
    s.set_read_timeout(Some(timeout))?;
    write!(s, "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", t.path(path), t.host())?;
    let (st, _, body) = http::read_response(&mut std::io::BufReader::new(s))?;
    Ok((st, body))
}

/// POST `body` (JSON) to `path` on `target`: the status and body.
pub fn post_json(target: &str, path: &str, body: &str, timeout: std::time::Duration) -> std::io::Result<(u16, Vec<u8>)> {
    use std::io::Write;
    let t = ws::Target::parse(target).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let mut s = t.connect(timeout)?;
    s.set_read_timeout(Some(timeout))?;
    write!(s, "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
           t.path(path), t.host(), body.len())?;
    let (st, _, body) = http::read_response(&mut std::io::BufReader::new(s))?;
    Ok((st, body))
}
