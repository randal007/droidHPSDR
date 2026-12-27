//! WebSocket (RFC 6455), the parts a JSON message channel needs: the server's handshake, a
//! client's handshake, text/binary/close/ping/pong frames, client masking, fragmented messages,
//! and the close handshake. No extensions, no subprotocols.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::codec::{base64, sha1};
use crate::http::{read_response_head, Request, Response};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub const OP_CONT: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
pub const OP_BINARY: u8 = 0x2;
pub const OP_CLOSE: u8 = 0x8;
pub const OP_PING: u8 = 0x9;
pub const OP_PONG: u8 = 0xA;

/// The largest message read (a client's commands are small).
pub const MAX_MESSAGE: usize = 1 << 20;

/// The `Sec-WebSocket-Accept` value for a `Sec-WebSocket-Key`.
pub fn accept_key(key: &str) -> String {
    base64(&sha1(format!("{}{GUID}", key.trim()).as_bytes()))
}

/// Whether the request asks for a WebSocket.
pub fn is_upgrade(req: &Request) -> bool {
    req.header("upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"))
        && req.header("connection").is_some_and(|c| c.to_ascii_lowercase().split(',').any(|t| t.trim() == "upgrade"))
}

/// The server's 101 answer to a WebSocket request; Err: the response refusing it.
pub fn handshake(req: &Request) -> Result<String, Response> {
    if req.method != "GET" {
        return Err(Response::text(405, "a WebSocket starts with GET\n").with("Allow", "GET"));
    }
    if !is_upgrade(req) {
        return Err(Response::text(426, "this is a WebSocket endpoint\n").with("Upgrade", "websocket"));
    }
    if req.header("sec-websocket-version") != Some("13") {
        return Err(Response::text(426, "WebSocket version 13 only\n").with("Sec-WebSocket-Version", "13"));
    }
    let key = req.header("sec-websocket-key").filter(|k| !k.is_empty())
        .ok_or_else(|| Response::text(400, "no Sec-WebSocket-Key\n"))?;
    Ok(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
               accept_key(key)))
}

/// A message read.
#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    /// The peer's close (its code, when it gave one).
    Close(Option<u16>),
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

/// Read one frame: (fin, opcode, payload unmasked). `need_mask`: a server's read (clients must
/// mask); a client's reads must not be masked.
pub fn read_frame(r: &mut impl Read, need_mask: bool, max: usize) -> io::Result<(bool, u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    r.read_exact(&mut h)?;
    let fin = h[0] & 0x80 != 0;
    if h[0] & 0x70 != 0 {
        return Err(bad("reserved bits set"));
    }
    let op = h[0] & 0x0F;
    let masked = h[1] & 0x80 != 0;
    if masked != need_mask {
        return Err(bad(if need_mask { "client frame not masked" } else { "server frame masked" }));
    }
    let mut len = (h[1] & 0x7F) as u64;
    if len == 126 {
        let mut b = [0u8; 2];
        r.read_exact(&mut b)?;
        len = u16::from_be_bytes(b) as u64;
    } else if len == 127 {
        let mut b = [0u8; 8];
        r.read_exact(&mut b)?;
        len = u64::from_be_bytes(b);
    }
    if op >= 0x8 && (len > 125 || !fin) {
        return Err(bad("bad control frame"));
    }
    if len > max as u64 {
        return Err(bad("message too large"));
    }
    let mut key = [0u8; 4];
    if masked {
        r.read_exact(&mut key)?;
    }
    let mut p = vec![0u8; len as usize];
    r.read_exact(&mut p)?;
    if masked {
        for (i, b) in p.iter_mut().enumerate() {
            *b ^= key[i & 3];
        }
    }
    Ok((fin, op, p))
}

/// A frame's bytes: `mask` for a client's frames.
pub fn frame_bytes(op: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 14);
    f.push(0x80 | op);
    let m = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        n if n < 126 => f.push(m | n as u8),
        n if n < 65536 => {
            f.push(m | 126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(m | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    match mask {
        Some(k) => {
            f.extend_from_slice(&k);
            f.extend(payload.iter().enumerate().map(|(i, b)| b ^ k[i & 3]));
        }
        None => f.extend_from_slice(payload),
    }
    f
}

/// Reads messages from one side of a connection (fragments joined; control frames passed
/// through as they come).
pub struct Reader<R> {
    r: R,
    server: bool,
    max: usize,
    /// A fragmented message being read: its opcode and the bytes so far.
    partial: Option<(u8, Vec<u8>)>,
}

impl<R: Read> Reader<R> {
    /// A server reading a client (frames must be masked).
    pub fn server(r: R) -> Self {
        Reader { r, server: true, max: MAX_MESSAGE, partial: None }
    }

    /// A client reading a server.
    pub fn client(r: R, max: usize) -> Self {
        Reader { r, server: false, max, partial: None }
    }

    pub fn next(&mut self) -> io::Result<Message> {
        loop {
            let (fin, op, p) = read_frame(&mut self.r, self.server, self.max)?;
            match op {
                OP_PING => return Ok(Message::Ping(p)),
                OP_PONG => return Ok(Message::Pong(p)),
                OP_CLOSE => {
                    let code = (p.len() >= 2).then(|| u16::from_be_bytes([p[0], p[1]]));
                    return Ok(Message::Close(code));
                }
                OP_TEXT | OP_BINARY if self.partial.is_none() => self.partial = Some((op, Vec::new())),
                OP_CONT if self.partial.is_some() => {}
                _ => return Err(bad("unexpected frame")),
            }
            let (op0, buf) = self.partial.as_mut().unwrap();
            if buf.len() + p.len() > self.max {
                return Err(bad("message too large"));
            }
            buf.extend_from_slice(&p);
            if fin {
                let op0 = *op0;
                let buf = self.partial.take().unwrap().1;
                return match op0 {
                    OP_TEXT => String::from_utf8(buf).map(Message::Text).map_err(|_| bad("text not UTF-8")),
                    _ => Ok(Message::Binary(buf)),
                };
            }
        }
    }
}

/// A mask key for a client frame (not secret: it only keeps proxies from caching).
fn mask_key() -> [u8; 4] {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0x9E37_79B9);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    (N.fetch_add(0x6D2B_79F5, Ordering::Relaxed) ^ t).to_le_bytes()
}

/// Write a server's text message.
pub fn send_text(w: &mut impl Write, text: &str) -> io::Result<()> {
    w.write_all(&frame_bytes(OP_TEXT, text.as_bytes(), None))
}

/// Write a server's binary message.
pub fn send_binary(w: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    w.write_all(&frame_bytes(OP_BINARY, payload, None))
}

/// Write a server's close frame with `code` and a reason text (at most 123 bytes are sent).
pub fn send_close_reason(w: &mut impl Write, code: u16, reason: &str) -> io::Result<()> {
    let mut p = code.to_be_bytes().to_vec();
    let mut end = reason.len().min(123);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    p.extend_from_slice(&reason.as_bytes()[..end]);
    w.write_all(&frame_bytes(OP_CLOSE, &p, None))
}

/// Write a client's (masked) frame.
pub fn client_send(w: &mut impl Write, op: u8, payload: &[u8]) -> io::Result<()> {
    w.write_all(&frame_bytes(op, payload, Some(mask_key())))
}

/// Write a close frame with `code` (masked for a client).
pub fn send_close(w: &mut impl Write, code: u16, client: bool) -> io::Result<()> {
    let p = code.to_be_bytes();
    w.write_all(&frame_bytes(OP_CLOSE, &p, client.then(mask_key)))
}

/// Where a client connects: `host:port`, or a URL `http://host:port/...?token=T` (`ws://`,
/// `https://` taken as plain; TLS is not spoken).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub addr: String,
    pub token: Option<String>,
}

impl Target {
    pub fn parse(s: &str) -> Result<Target, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err("no address".into());
        }
        let rest = s.split_once("://").map_or(s, |(_, r)| r);
        let (auth, tail) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let token = tail.split_once('?').and_then(|(_, q)| {
            crate::http::parse_query(q).into_iter().find(|(k, _)| k == "token").map(|(_, v)| v)
        }).filter(|t| !t.is_empty());
        let auth = auth.trim_end_matches('/');
        if auth.is_empty() {
            return Err(format!("{s}: no host"));
        }
        let addr = if auth.rsplit_once(':').is_some_and(|(_, p)| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty())
            && (!auth.contains('[') || auth.contains("]:"))
        {
            auth.to_string()
        } else {
            format!("{auth}:80")
        };
        Ok(Target { addr, token })
    }

    /// The Host header for this target.
    pub fn host(&self) -> &str {
        &self.addr
    }

    /// `path` with the token as a query parameter.
    pub fn path(&self, path: &str) -> String {
        match &self.token {
            Some(t) => format!("{path}{}token={}", if path.contains('?') { '&' } else { '?' }, escape(t)),
            None => path.to_string(),
        }
    }

    /// A TCP connection to the target within `timeout`.
    pub fn connect(&self, timeout: Duration) -> io::Result<TcpStream> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, format!("{}: no address", self.addr));
        for a in self.addr.to_socket_addrs()? {
            match TcpStream::connect_timeout(&a, timeout) {
                Ok(s) => {
                    let _ = s.set_nodelay(true);
                    return Ok(s);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

/// `%XX` for everything but unreserved characters.
pub fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Why a client connection failed.
#[derive(Debug)]
pub enum ConnectError {
    /// Nothing answered (refused, unreachable, timed out).
    Io(io::Error),
    /// Something answered, but not with a WebSocket: its status and body.
    Http(u16, String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Io(e) => write!(f, "{e}"),
            ConnectError::Http(s, b) => write!(f, "HTTP {s}: {}", b.trim()),
        }
    }
}

/// A client's WebSocket on `target` at `path`: the write side and a reader of the server's
/// messages.
pub fn connect(target: &Target, path: &str, timeout: Duration) -> Result<(TcpStream, Reader<BufReader<TcpStream>>), ConnectError> {
    let s = target.connect(timeout).map_err(ConnectError::Io)?;
    let _ = s.set_read_timeout(Some(timeout.max(Duration::from_secs(2))));
    let key = base64(&[mask_key(), mask_key(), mask_key(), mask_key()].concat());
    let req = format!("GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n",
                      target.path(path), target.host());
    let mut w = s.try_clone().map_err(ConnectError::Io)?;
    w.write_all(req.as_bytes()).map_err(ConnectError::Io)?;
    let mut rd = BufReader::new(s);
    let (status, headers) = read_response_head(&mut rd).map_err(ConnectError::Io)?;
    if status != 101 {
        let n = headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse::<usize>().ok()).unwrap_or(0).min(4096);
        let mut body = vec![0u8; n];
        let _ = rd.read_exact(&mut body);
        return Err(ConnectError::Http(status, String::from_utf8_lossy(&body).into_owned()));
    }
    let ok = headers.iter().any(|(k, v)| k == "sec-websocket-accept" && *v == accept_key(&key));
    if !ok {
        return Err(ConnectError::Http(status, "bad Sec-WebSocket-Accept".into()));
    }
    let _ = rd.get_ref().set_read_timeout(None);
    Ok((w, Reader::client(rd, 64 << 20)))
}

/// Read the rest of a line-oriented stream (for tests): the server's next text message.
pub fn next_text<R: BufRead>(r: &mut Reader<R>) -> io::Result<String> {
    loop {
        match r.next()? {
            Message::Text(t) => return Ok(t),
            Message::Close(_) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed")),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_key_rfc() {
        // RFC 6455 section 1.3
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn frames_round_trip() {
        for n in [0usize, 5, 125, 126, 65535, 65536, 200_000] {
            let p: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
            let f = frame_bytes(OP_BINARY, &p, Some([1, 2, 3, 4]));
            let (fin, op, q) = read_frame(&mut &f[..], true, 1 << 20).unwrap();
            assert!(fin && op == OP_BINARY && q == p, "{n}");
            let f = frame_bytes(OP_TEXT, &p, None);
            assert!(read_frame(&mut &f[..], true, 1 << 20).is_err(), "unmasked to a server");
            assert_eq!(read_frame(&mut &f[..], false, 1 << 20).unwrap().2, p);
        }
        // fragments, with a ping between them
        let mut s = Vec::new();
        let mut a = frame_bytes(OP_TEXT, b"hel", Some([9, 9, 9, 9]));
        a[0] &= 0x7F;
        s.extend(a);
        s.extend(frame_bytes(OP_PING, b"p", Some([1, 1, 1, 1])));
        s.extend(frame_bytes(OP_CONT, b"lo", Some([5, 6, 7, 8])));
        s.extend(frame_bytes(OP_CLOSE, &1000u16.to_be_bytes(), Some([0, 0, 0, 1])));
        let mut r = Reader::server(&s[..]);
        assert_eq!(r.next().unwrap(), Message::Ping(b"p".to_vec()));
        assert_eq!(r.next().unwrap(), Message::Text("hello".into()));
        assert_eq!(r.next().unwrap(), Message::Close(Some(1000)));
        // too large, reserved bits
        let big = frame_bytes(OP_TEXT, &vec![b'a'; MAX_MESSAGE + 1], Some([0; 4]));
        assert!(Reader::server(&big[..]).next().is_err());
        let mut rs = frame_bytes(OP_TEXT, b"x", Some([0; 4]));
        rs[0] |= 0x40;
        assert!(Reader::server(&rs[..]).next().is_err());
    }

    #[test]
    fn handshake_checks() {
        let mut r = Request::parse("GET /ws HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n").unwrap();
        assert!(handshake(&r).unwrap().contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
        r.headers.retain(|(k, _)| k != "upgrade");
        assert_eq!(handshake(&r).unwrap_err().status, 426);
    }

    #[test]
    fn targets() {
        let t = Target::parse("127.0.0.1:8320").unwrap();
        assert_eq!((t.addr.as_str(), t.token), ("127.0.0.1:8320", None));
        let t = Target::parse("http://station.lan:8320/?token=a%20b").unwrap();
        assert_eq!((t.addr.as_str(), t.token.as_deref()), ("station.lan:8320", Some("a b")));
        assert_eq!(t.path("/ws"), "/ws?token=a%20b");
        assert_eq!(Target::parse("ws://[::1]:8320/ws").unwrap().addr, "[::1]:8320");
        assert_eq!(Target::parse("station.lan").unwrap().addr, "station.lan:80");
        assert!(Target::parse(" ").is_err());
    }
}
