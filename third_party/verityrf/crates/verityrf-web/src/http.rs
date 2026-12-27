//! HTTP/1.1 requests and responses: one request per connection (`Connection: close`), a head
//! of at most [`MAX_HEAD`] bytes and a body of at most [`MAX_BODY`] (Content-Length only).

use std::io::{BufRead, Write};

/// The largest request head read.
pub const MAX_HEAD: usize = 16 * 1024;
/// The largest request body read.
pub const MAX_BODY: usize = 4 * 1024 * 1024;

/// A request as the server reads it.
#[derive(Debug, Default, PartialEq, Clone)]
pub struct Request {
    pub method: String,
    /// The path, `%XX` decoded, without the query.
    pub path: String,
    pub query: Vec<(String, String)>,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The request head (request line and headers, up to the blank line).
    pub fn parse(head: &str) -> Option<Request> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let method = first.next()?.to_string();
        let target = first.next()?;
        if !first.next()?.starts_with("HTTP/1.") {
            return None;
        }
        let (path, q) = target.split_once('?').unwrap_or((target, ""));
        let headers = lines
            .take_while(|l| !l.is_empty())
            .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())))
            .collect();
        Some(Request { method, path: unescape(path), query: parse_query(q), headers, body: Vec::new() })
    }

    /// Read a request from `r`: the head, then the body its Content-Length gives. Err: the
    /// response to send (400, 413), or None when the connection closed first.
    pub fn read(r: &mut impl BufRead) -> Result<Request, Option<Response>> {
        let mut head = Vec::with_capacity(512);
        loop {
            let n = r.read_until(b'\n', &mut head).map_err(|_| None)?;
            if n == 0 {
                return Err(None);
            }
            if head.ends_with(b"\r\n\r\n") || head == b"\r\n" {
                break;
            }
            if head.len() > MAX_HEAD {
                return Err(Some(Response::text(431, "request head too large\n")));
            }
        }
        let text = String::from_utf8(head).map_err(|_| Some(Response::text(400, "bad request\n")))?;
        let mut req = Request::parse(text.trim_start_matches("\r\n")).ok_or_else(|| Some(Response::text(400, "bad request\n")))?;
        if req.header("transfer-encoding").is_some() {
            return Err(Some(Response::text(411, "a Content-Length is needed\n")));
        }
        let len = match req.header("content-length") {
            Some(v) => v.parse::<usize>().map_err(|_| Some(Response::text(400, "bad Content-Length\n")))?,
            None => 0,
        };
        if len > MAX_BODY {
            return Err(Some(Response::text(413, "request body too large\n")));
        }
        req.body = vec![0; len];
        r.read_exact(&mut req.body).map_err(|_| None)?;
        Ok(req)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// GET or HEAD.
    pub fn is_read(&self) -> bool {
        self.method == "GET" || self.method == "HEAD"
    }
}

/// `a=1&b=2` as pairs, decoded.
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (unescape(k), unescape(v))
        })
        .collect()
}

/// `%XX` and `+` decoded.
pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A response: status, content type, extra headers, body.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub ctype: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// The reason phrase of `status`.
pub fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        426 => "Upgrade Required",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

impl Response {
    pub fn new(status: u16, ctype: &str, body: impl Into<Vec<u8>>) -> Response {
        Response { status, ctype: ctype.into(), headers: Vec::new(), body: body.into() }
    }

    pub fn text(status: u16, body: &str) -> Response {
        Response::new(status, "text/plain; charset=utf-8", body)
    }

    /// A JSON body (`Cache-Control: no-store`).
    pub fn json(status: u16, body: impl Into<Vec<u8>>) -> Response {
        Response::new(status, "application/json", body).with("Cache-Control", "no-store")
    }

    pub fn with(mut self, k: &str, v: impl Into<String>) -> Response {
        self.headers.push((k.into(), v.into()));
        self
    }

    /// The head of this response with a body of `len` bytes (the body itself is not part of
    /// it: a file streamed after the head).
    pub fn head(&self, len: u64) -> String {
        let mut h = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n",
            self.status,
            reason(self.status),
            self.ctype,
            len
        );
        for (k, v) in &self.headers {
            h += &format!("{k}: {v}\r\n");
        }
        h += "\r\n";
        h
    }

    pub fn write(&self, w: &mut impl Write, head_only: bool) -> std::io::Result<()> {
        w.write_all(self.head(self.body.len() as u64).as_bytes())?;
        if !head_only {
            w.write_all(&self.body)?;
        }
        w.flush()
    }
}

/// The content type of a file by its extension.
pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Read a response from `r` (status, lower-case headers, body to its Content-Length or the
/// connection's end), for the clients and tests.
pub fn read_response(r: &mut impl BufRead) -> std::io::Result<(u16, Vec<(String, String)>, Vec<u8>)> {
    let (status, headers) = read_response_head(r)?;
    let mut body = Vec::new();
    match headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse::<usize>().ok()) {
        Some(n) => {
            body.resize(n, 0);
            r.read_exact(&mut body)?;
        }
        None => {
            r.read_to_end(&mut body)?;
        }
    }
    Ok((status, headers, body))
}

/// Read a response head from `r`: the status and the lower-case headers.
pub fn read_response_head(r: &mut impl BufRead) -> std::io::Result<(u16, Vec<(String, String)>)> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not an HTTP response");
    let mut line = String::new();
    r.read_line(&mut line)?;
    let status = line.split(' ').nth(1).and_then(|s| s.parse::<u16>().ok()).ok_or_else(bad)?;
    if !line.starts_with("HTTP/1.") {
        return Err(bad());
    }
    let mut headers = Vec::new();
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 {
            return Err(bad());
        }
        let l = l.trim_end();
        if l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    Ok((status, headers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn parse_and_read() {
        let r = Request::parse("GET /a%20b?x=1&y=two+words&z HTTP/1.1\r\nHost: localhost:8320\r\nX-A:  v \r\n").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/a b"));
        assert_eq!(r.param("y"), Some("two words"));
        assert_eq!(r.param("z"), Some(""));
        assert_eq!(r.header("host"), Some("localhost:8320"));
        assert_eq!(r.header("x-a"), Some("v"));
        assert!(Request::parse("GET / FTP/1.0\r\n").is_none());
        let raw = b"POST /api/x HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 5\r\n\r\nhelloEXTRA";
        let mut rd = BufReader::new(&raw[..]);
        let r = Request::read(&mut rd).unwrap();
        assert_eq!(r.body, b"hello");
        let raw = format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1);
        let e = Request::read(&mut BufReader::new(raw.as_bytes())).unwrap_err().unwrap();
        assert_eq!(e.status, 413);
        assert!(Request::read(&mut BufReader::new(&b"GET / HTTP/1.1\r\nHost"[..])).unwrap_err().is_none());
        assert_eq!(unescape("100%"), "100%");
        assert_eq!(unescape("%4"), "%4");
        assert_eq!(unescape("%41%zz"), "A%zz");
    }

    #[test]
    fn response_round_trip() {
        let mut out = Vec::new();
        Response::json(200, "{\"a\":1}").write(&mut out, false).unwrap();
        let (st, h, body) = read_response(&mut BufReader::new(&out[..])).unwrap();
        assert_eq!(st, 200);
        assert!(h.iter().any(|(k, v)| k == "cache-control" && v == "no-store"));
        assert_eq!(body, b"{\"a\":1}");
    }
}
