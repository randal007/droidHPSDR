//! A stream of JSON objects to a script or page: Server-Sent Events (each object an event
//! named by its `type`, the object its `data:` line) or newline-delimited JSON
//! (`?format=ndjson`). The stream starts with a replay, then follows a queue; a keep-alive
//! (an SSE comment, or an empty line in NDJSON) goes out whenever nothing else has for a
//! while.

use std::io::{BufWriter, Write};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use crate::http::Request;

/// How a stream is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Sse,
    Ndjson,
}

impl Format {
    /// `?format=ndjson` (or `Accept: application/x-ndjson`) asks for NDJSON, else SSE.
    pub fn of(req: &Request) -> Format {
        let nd = req.param("format").is_some_and(|f| f.eq_ignore_ascii_case("ndjson") || f.eq_ignore_ascii_case("jsonl"))
            || req.header("accept").is_some_and(|a| a.contains("ndjson"));
        if nd { Format::Ndjson } else { Format::Sse }
    }
}

/// The `type` of a JSON object line (`{"type":"NAME",...`), else "".
pub fn type_of(line: &str) -> &str {
    if let Some(r) = line.strip_prefix("{\"type\":\"") {
        return r.split_once('"').map_or("", |(t, _)| t);
    }
    // a `type` key elsewhere in the object
    line.find("\"type\":\"").and_then(|i| line[i + 8..].split_once('"')).map_or("", |(t, _)| t)
}

/// One SSE event: `event: NAME` (when named), the data a `data:` line per line, a blank line.
pub fn frame(event: &str, data: &str) -> String {
    let mut s = String::with_capacity(data.len() + event.len() + 16);
    if !event.is_empty() {
        s.push_str("event: ");
        s.extend(event.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-'));
        s.push('\n');
    }
    for line in data.split('\n') {
        s.push_str("data: ");
        s.push_str(line.strip_suffix('\r').unwrap_or(line));
        s.push('\n');
    }
    s.push('\n');
    s
}

/// One object as `format` writes it.
pub fn encode(format: Format, line: &str) -> String {
    match format {
        Format::Sse => frame(type_of(line), line),
        Format::Ndjson => format!("{}\n", line.trim_end_matches(['\r', '\n'])),
    }
}

/// The response head of a stream.
pub fn head(format: Format) -> &'static str {
    match format {
        Format::Sse => "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\nX-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\n\r\nretry: 2000\n\n",
        Format::Ndjson => "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nCache-Control: no-cache\r\nConnection: close\r\nX-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\n\r\n",
    }
}

/// Write the stream: the head, the replay, then each object as it comes (a keep-alive when idle
/// for `keepalive`; the objects waiting sent as one `stream::batch`), until the client goes, it
/// falls `stream::MAX_BEHIND` behind or the queue's sender is dropped.
pub fn stream(w: &mut impl Write, format: Format, replay: Vec<Arc<str>>, rx: Receiver<Arc<str>>, keepalive: Duration) -> std::io::Result<()> {
    let mut w = BufWriter::with_capacity(64 * 1024, w);
    w.write_all(head(format).as_bytes())?;
    for l in replay {
        w.write_all(encode(format, &l).as_bytes())?;
    }
    w.flush()?;
    let idle: &[u8] = match format {
        Format::Sse => b": keep-alive\n\n",
        Format::Ndjson => b"\n",
    };
    loop {
        match rx.recv_timeout(keepalive) {
            Ok(l) => {
                let got = std::time::Instant::now();
                for l in crate::stream::batch(l, &rx) {
                    if got.elapsed() > crate::stream::MAX_BEHIND {
                        return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the client fell behind"));
                    }
                    w.write_all(encode(format, &l).as_bytes())?;
                }
                w.flush()?;
            }
            Err(RecvTimeoutError::Timeout) => {
                w.write_all(idle)?;
                w.flush()?;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

/// Reads an SSE stream: each event's (name, data) to `on`, until it returns false or the stream
/// ends.
pub fn read_events(r: &mut impl std::io::BufRead, mut on: impl FnMut(&str, &str) -> bool) -> std::io::Result<()> {
    let (mut event, mut data) = (String::new(), String::new());
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if !data.is_empty() || !event.is_empty() {
                if !on(if event.is_empty() { "message" } else { &event }, &data) {
                    return Ok(());
                }
            }
            event.clear();
            data.clear();
        } else if let Some(v) = l.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(v.strip_prefix(' ').unwrap_or(v));
        } else if let Some(v) = l.strip_prefix("event:") {
            event = v.trim().to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn frames_and_types() {
        assert_eq!(frame("status", "{\"a\":1}"), "event: status\ndata: {\"a\":1}\n\n");
        assert_eq!(frame("x y", "a\nb"), "event: xy\ndata: a\ndata: b\n\n");
        assert_eq!(type_of("{\"type\":\"log\",\"t\":1}"), "log");
        assert_eq!(type_of("{\"t\":1,\"type\":\"reply\"}"), "reply");
        assert_eq!(type_of("[1]"), "");
        assert_eq!(encode(Format::Ndjson, "{\"type\":\"a\"}\n"), "{\"type\":\"a\"}\n");
    }

    #[test]
    fn stream_then_read_back() {
        let (tx, rx) = std::sync::mpsc::channel::<Arc<str>>();
        tx.send("{\"type\":\"log\",\"text\":\"b\"}".into()).unwrap();
        drop(tx);
        let mut out = Vec::new();
        stream(&mut out, Format::Sse, vec!["{\"type\":\"hello\"}".into()], rx, Duration::from_millis(10)).unwrap();
        let mut rd = BufReader::new(&out[..]);
        crate::http::read_response_head(&mut rd).unwrap();
        let mut got = Vec::new();
        read_events(&mut rd, |e, d| { got.push((e.to_string(), d.to_string())); true }).unwrap();
        assert_eq!(got, vec![("hello".to_string(), "{\"type\":\"hello\"}".to_string()),
                             ("log".to_string(), "{\"type\":\"log\",\"text\":\"b\"}".to_string())]);
        // NDJSON with a keep-alive
        let (tx, rx) = std::sync::mpsc::channel::<Arc<str>>();
        let h = std::thread::spawn(move || {
            let mut out = Vec::new();
            stream(&mut out, Format::Ndjson, vec![], rx, Duration::from_millis(20)).unwrap();
            out
        });
        std::thread::sleep(Duration::from_millis(70));
        tx.send("{\"type\":\"x\"}".into()).unwrap();
        drop(tx);
        let out = String::from_utf8(h.join().unwrap()).unwrap();
        let body = out.split("\r\n\r\n").nth(1).unwrap();
        assert!(body.starts_with('\n') && body.ends_with("{\"type\":\"x\"}\n"), "{body:?}");
    }
}
