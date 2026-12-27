//! The status port's web server on the demo feed: the interface, `/ws`, `/events` (SSE and
//! NDJSON), `/api`, the Host/Origin/token checks and the bind rule.

use std::io::{BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{json, Value};
use verityrf_host::config::Config;
use verityrf_host::demo;
use verityrf_web::{http, sse, ws};

/// Send a raw request; the status, headers and body (the body read to its length, or a little
/// of a stream).
fn request(a: SocketAddr, head: &str, body: &str) -> (u16, Vec<(String, String)>, String) {
    let mut s = TcpStream::connect(a).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(format!("{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
    let mut rd = BufReader::new(s);
    let (st, h) = http::read_response_head(&mut rd).unwrap();
    let n = h.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse::<usize>().ok()).unwrap_or(0);
    let mut b = vec![0u8; n];
    std::io::Read::read_exact(&mut rd, &mut b).unwrap();
    (st, h, String::from_utf8_lossy(&b).into_owned())
}

#[test]
fn page_ws_events_api() {
    let d = demo::serve().unwrap();
    let a = d.addr();
    let host = format!("Host: {a}");
    // the page
    let (st, h, body) = request(a, &format!("GET / HTTP/1.1\r\n{host}"), "");
    assert_eq!(st, 200);
    assert!(body.contains("<html") || body.contains("<!doctype"), "{body}");
    assert!(h.iter().any(|(k, v)| k == "content-security-policy" && v.contains("frame-ancestors 'none'")));
    assert!(h.iter().all(|(k, _)| !k.starts_with("access-control-")), "no CORS headers");
    // the WebSocket: hello (with the interface build id), history, then status
    let t = ws::Target::parse(&a.to_string()).unwrap();
    let (mut w, mut r) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    let hello: Value = serde_json::from_str(&ws::next_text(&mut r).unwrap()).unwrap();
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["ui_build"], verityrf_web::BUILD_ID);
    assert_eq!(hello["app_version"], verityrf_host::build_info::VERSION);
    assert_eq!(hello["app_target"], verityrf_host::build_info::TARGET);
    assert!(hello["version"].as_str().unwrap().starts_with("VERSION VerityRF"));
    assert!(hello["features"].as_array().unwrap().iter().any(|f| f == "web"));
    let mut seen = std::collections::BTreeSet::new();
    let mut replied = false;
    ws::client_send(&mut w, ws::OP_TEXT, br#"{"cmd":"host","line":"LISTEN ON","id":7}"#).unwrap();
    for _ in 0..200 {
        let v: Value = serde_json::from_str(&ws::next_text(&mut r).unwrap()).unwrap();
        let ty = v["type"].as_str().unwrap().to_string();
        if ty == "reply" {
            assert_eq!((v["id"].as_i64(), v["ok"].as_bool()), (Some(7), Some(true)));
            replied = true;
        }
        if ty == "log" && v["text"] == "LISTEN ON" {
            assert_eq!(v["dir"], ">");
        }
        seen.insert(ty);
        if replied && seen.contains("status") && seen.contains("spectrum") {
            break;
        }
    }
    assert!(replied && seen.contains("history") && seen.contains("status") && seen.contains("spectrum"), "{seen:?}");
    // a ping is answered with a pong
    ws::client_send(&mut w, ws::OP_PING, b"x").unwrap();
    loop {
        match r.next().unwrap() {
            ws::Message::Pong(p) => {
                assert_eq!(p, b"x");
                break;
            }
            ws::Message::Text(_) => {}
            m => panic!("{m:?}"),
        }
    }
    ws::send_close(&mut w, 1000, true).unwrap();
    // SSE: the same objects as events
    let mut s = TcpStream::connect(a).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET /events HTTP/1.1\r\n{host}\r\n\r\n").unwrap();
    let mut rd = BufReader::new(s);
    let (st, h) = http::read_response_head(&mut rd).unwrap();
    assert_eq!(st, 200);
    assert!(h.iter().any(|(k, v)| k == "content-type" && v == "text/event-stream"));
    let mut names = Vec::new();
    sse::read_events(&mut rd, |e, d| {
        let v: Value = serde_json::from_str(d).unwrap();
        assert_eq!(v["type"], e);
        names.push(e.to_string());
        names.len() < 3
    }).unwrap();
    assert_eq!(&names[..2], ["hello", "history"]);
    // NDJSON
    let mut s = TcpStream::connect(a).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "GET /events?format=ndjson HTTP/1.1\r\n{host}\r\n\r\n").unwrap();
    let mut rd = BufReader::new(s);
    let (_, h) = http::read_response_head(&mut rd).unwrap();
    assert!(h.iter().any(|(k, v)| k == "content-type" && v == "application/x-ndjson"));
    let mut line = String::new();
    std::io::BufRead::read_line(&mut rd, &mut line).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["type"], "hello");
    // the API
    let (st, _, body) = request(a, &format!("POST /api/ui_hints HTTP/1.1\r\n{host}\r\nContent-Type: application/json"), "{}");
    assert_eq!(st, 200, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((v["platform"].as_str(), v["demo"].as_bool()), (Some("web"), Some(true)));
    assert!(v["endpoints"].as_array().unwrap().iter().any(|e| e == "config_get"));
    let (st, _, body) = request(a, &format!("POST /api/config_parse HTTP/1.1\r\n{host}"), r#"{"text":"[station]\nmycalls = [\"N0CALL\"]\n"}"#);
    assert_eq!(st, 200, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["station"]["mycalls"], json!(["N0CALL"]));
    // a modem setting through the settings API: parsed, checked, written back
    let (st, _, body) = request(a, &format!("POST /api/config_parse HTTP/1.1\r\n{host}"), r#"{"text":"[modem]\nfm_busy = \"high\"\n"}"#);
    assert_eq!(st, 200, "{body}");
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["modem"]["fm_busy"], "high");
    let (st, _, body) = request(a, &format!("POST /api/config_check HTTP/1.1\r\n{host}"), &json!({"config": parsed}).to_string());
    assert_eq!(st, 200, "{body}");
    assert!(serde_json::from_str::<Value>(&body).unwrap().as_str().unwrap().contains("fm_busy = \"high\""), "{body}");
    let mut bad = parsed.clone();
    bad["modem"]["fm_busy"] = json!("loud");
    let (st, _, body) = request(a, &format!("POST /api/config_check HTTP/1.1\r\n{host}"), &json!({"config": bad}).to_string());
    assert_eq!(st, 400, "{body}");
    // a key of a newer interface: left out
    let mut newer = parsed.clone();
    newer["modem"]["newer_key"] = json!(1);
    let (st, _, body) = request(a, &format!("POST /api/config_check HTTP/1.1\r\n{host}"), &json!({"config": newer}).to_string());
    assert_eq!(st, 200, "{body}");
    assert!(!body.contains("newer_key"), "{body}");
    // a section of another version: ignored; a known key of the wrong type: refused
    let (st, _, body) = request(a, &format!("POST /api/config_parse HTTP/1.1\r\n{host}"), r#"{"text":"[nope]\na = 1\n"}"#);
    assert_eq!(st, 200, "{body}");
    let (st, _, body) = request(a, &format!("POST /api/config_parse HTTP/1.1\r\n{host}"), r#"{"text":"[modem]\nbandwidth = \"x\"\n"}"#);
    assert_eq!(st, 400);
    assert!(body.contains("modem.bandwidth"), "{body}");
    assert!(serde_json::from_str::<Value>(&body).unwrap()["error"].is_string());
    let (st, _, _) = request(a, &format!("POST /api/no_such HTTP/1.1\r\n{host}"), "{}");
    assert_eq!(st, 404);
    let (st, _, _) = request(a, &format!("POST /api/ui_hints HTTP/1.1\r\n{host}"), "[1]");
    assert_eq!(st, 400);
    d.stop();
}

#[test]
fn host_and_origin_checks() {
    let d = demo::serve().unwrap();
    let a = d.addr();
    // DNS rebinding: a name in Host is refused on a loopback bind (the page too is only data-free)
    let (st, _, _) = request(a, "POST /api/ui_hints HTTP/1.1\r\nHost: rebind.example:8320", "{}");
    assert_eq!(st, 403);
    let (st, _, _) = request(a, "GET /events HTTP/1.1\r\nHost: rebind.example", "");
    assert_eq!(st, 403);
    // localhost names and IP literals pass
    let (st, _, _) = request(a, &format!("POST /api/ui_hints HTTP/1.1\r\nHost: localhost:{}", a.port()), "{}");
    assert_eq!(st, 200);
    // another site's page: refused on the API and the WebSocket
    let (st, _, _) = request(a, &format!("POST /api/config_put HTTP/1.1\r\nHost: {a}\r\nOrigin: http://evil.example"), "{}");
    assert_eq!(st, 403);
    let ws = format!("GET /ws HTTP/1.1\r\nHost: {a}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==");
    let (st, _, _) = request(a, &format!("{ws}\r\nOrigin: http://evil.example"), "");
    assert_eq!(st, 403);
    // its own page's origin passes
    let mut s = TcpStream::connect(a).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "{ws}\r\nOrigin: http://{a}\r\n\r\n").unwrap();
    let (st, _) = http::read_response_head(&mut BufReader::new(s)).unwrap();
    assert_eq!(st, 101);
    d.stop();
}

#[test]
fn token_and_bind() {
    // beyond loopback without a token: refused
    let e = demo::serve_on("0.0.0.0", 0, None, None).err().unwrap();
    assert!(e.contains("needs a token"), "{e}");
    // a status port beyond this machine without a token gets one generated at start
    let mut c = Config::default();
    assert_eq!(c.host.status_bind, "0.0.0.0");
    c.check().unwrap();
    assert!(c.host.needs_token());
    c.host.status_token = "s3cret".into();
    assert!(!c.host.needs_token());
    c.host.status_token.clear();
    c.host.status_bind = "127.0.0.1".into();
    assert!(!c.host.needs_token());
    c.host.status_bind = "0.0.0.0".into();
    c.host.status_port = 0;
    assert!(!c.host.needs_token());
    c.check().unwrap();
    // with a token: every request but the page needs it, unless it comes from this machine with
    // a local Host (`station.example` stands for another machine's name here)
    let d = demo::serve_on("0.0.0.0", 0, Some("s3cret".into()), None).unwrap();
    let a = SocketAddr::from(([127, 0, 0, 1], d.addr().port()));
    let host = format!("Host: station.example:{}", a.port());
    let (st, _, _) = request(a, &format!("GET / HTTP/1.1\r\n{host}"), "");
    assert_eq!(st, 200);
    let (st, h, _) = request(a, &format!("POST /api/ui_hints HTTP/1.1\r\n{host}"), "{}");
    assert_eq!(st, 401);
    assert!(h.iter().any(|(k, _)| k == "www-authenticate"));
    let (st, _, _) = request(a, &format!("POST /api/ui_hints?token=s3cret HTTP/1.1\r\n{host}"), "{}");
    assert_eq!(st, 200);
    let (st, _, _) = request(a, &format!("POST /api/ui_hints HTTP/1.1\r\n{host}\r\nAuthorization: Bearer s3cret"), "{}");
    assert_eq!(st, 200);
    let (st, _, _) = request(a, "POST /api/ui_hints HTTP/1.1\r\nHost: 127.0.0.1", "{}");
    assert_eq!(st, 200);
    let t = ws::Target::parse(&format!("http://{a}/")).unwrap();
    assert!(ws::connect(&t, "/ws", Duration::from_secs(2)).is_ok());
    let t = ws::Target::parse(&format!("http://{a}/?token=s3cret")).unwrap();
    let (_, mut r) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    assert!(ws::next_text(&mut r).unwrap().contains("\"hello\""));
    d.stop();
    // stopped: the port is free again
    std::thread::sleep(Duration::from_millis(100));
    assert!(std::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], d.addr().port()))).is_ok());
}
