//! The engine's log files on the status port: the `logs` endpoint lists the activity and host
//! logs and their rotated copies, `GET /logs/NAME` sends one (as written so far while it is
//! being written), only names from the list are served, and the port's token and Origin rules
//! hold for both.

use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use verityrf_host::logfiles::LogFiles;
use verityrf_host::web::{self, Api, Feed, WebOptions};
use verityrf_host::webapi::EngineApi;
use verityrf_log::{Cap, RotatingFile};
use verityrf_web::http;

const TOKEN: &str = "s3cret";

struct NoFeed;

impl Feed for NoFeed {
    fn join(&self) -> (Vec<Arc<str>>, Receiver<Arc<str>>, SyncSender<Arc<str>>) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        (Vec::new(), rx, tx)
    }
    fn command(&self, _v: &Value, _own: &SyncSender<Arc<str>>) {}
}

/// Send a request; the status, headers and body (read to its length).
fn request(a: SocketAddr, method: &str, path: &str, host: &str, extra: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut s = TcpStream::connect(a).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    let mut rd = BufReader::new(s);
    let (st, h) = http::read_response_head(&mut rd).unwrap();
    let mut b = Vec::new();
    if method != "HEAD" {
        let n = h.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse::<u64>().ok()).unwrap_or(0);
        rd.take(n).read_to_end(&mut b).unwrap();
    }
    (st, h, b)
}

fn header<'a>(h: &'a [(String, String)], k: &str) -> Option<&'a str> {
    h.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("verityrf-logs-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn list_and_download_logs() {
    let d = dir();
    // a host log rotated twice by its cap, and an activity log still being written
    let mut host = RotatingFile::open(&d.join("host.log"), Cap { max_bytes: 64, keep: 2 }).unwrap();
    for i in 0..12 {
        host.line(&format!("2026-01-01 00:00:{i:02} > LINE {i}")).unwrap();
    }
    host.flush().unwrap();
    std::fs::write(d.join("verityrf.log"), "2026-01-01 00:00:00    CONNECTED N0CALL N1CALL\n").unwrap();
    std::fs::write(d.join("secret.txt"), "not a log").unwrap();
    let logs = Arc::new(LogFiles::new(vec![("activity", d.join("verityrf.log")), ("host", d.join("host.log"))], false));
    let api = Arc::new(EngineApi { logs, ..Default::default() });
    let opts = WebOptions { what: "status port", bind: "127.0.0.1".into(), port: 0, token: Some(TOKEN.into()),
                            require_token: true, routes: Vec::new() };
    let w = web::serve(&opts, Arc::new(NoFeed), api).unwrap();
    let a = w.server.addr();
    let local = format!("127.0.0.1:{}", a.port());

    // the list
    let (st, _, b) = request(a, "POST", "/api/logs", &local, "");
    assert_eq!(st, 200, "{}", String::from_utf8_lossy(&b));
    let v: Value = serde_json::from_slice(&b).unwrap();
    let files = v["files"].as_array().unwrap();
    let names: Vec<&str> = files.iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["verityrf.log", "host.log", "host.log.1", "host.log.2"]);
    let kinds: Vec<&str> = files.iter().map(|f| f["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["activity", "host", "host", "host"]);
    assert_eq!(files.iter().map(|f| f["rotation"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 0, 1, 2]);
    assert_eq!(files.iter().map(|f| f["current"].as_bool().unwrap()).collect::<Vec<_>>(), [true, true, false, false]);
    let total: u64 = files.iter().map(|f| f["size"].as_u64().unwrap()).sum();
    assert_eq!(v["total_bytes"].as_u64(), Some(total));
    assert!(files.iter().all(|f| f["modified"].as_f64().unwrap() > 1.0e9));
    assert_eq!(v["logs"].as_array().unwrap().len(), 2);

    // a rotated copy: whole, as an attachment, not marked as being written
    let (st, h, b) = request(a, "GET", "/logs/host.log.1", &local, "");
    assert_eq!(st, 200);
    assert_eq!(b, std::fs::read(d.join("host.log.1")).unwrap());
    assert_eq!(header(&h, "content-type"), Some("text/plain; charset=utf-8"));
    assert_eq!(header(&h, "content-disposition"), Some("attachment; filename=\"host.log.1\""));
    assert_eq!(header(&h, "x-verityrf-writing"), None);
    // the file being written: as written so far, lines added after the list included
    std::fs::OpenOptions::new().append(true).open(d.join("verityrf.log")).unwrap()
        .write_all(b"2026-01-01 00:01:00    DISCONNECTED\n").unwrap();
    let (st, h, b) = request(a, "GET", "/logs/verityrf.log", &local, "");
    assert_eq!(st, 200);
    assert_eq!(b, std::fs::read(d.join("verityrf.log")).unwrap());
    assert!(String::from_utf8_lossy(&b).ends_with("DISCONNECTED\n"));
    assert_eq!(header(&h, "x-verityrf-writing"), Some("1"));
    // HEAD: the head only
    let (st, h, b) = request(a, "HEAD", "/logs/host.log", &local, "");
    assert_eq!(st, 200);
    assert!(b.is_empty());
    assert_eq!(header(&h, "content-length").and_then(|v| v.parse::<u64>().ok()),
               Some(std::fs::metadata(d.join("host.log")).unwrap().len()));

    // names that are not plain file names, and files that are not the engine's logs
    for bad in ["../host.log", "..%2Fhost.log", "a%5Cb", "..", "sub/host.log", "C:host.log", ".host.log"] {
        let (st, _, b) = request(a, "GET", &format!("/logs/{bad}"), &local, "");
        assert_eq!(st, 400, "{bad}: {}", String::from_utf8_lossy(&b));
        let e: Value = serde_json::from_slice(&b).unwrap();
        assert!(e["error"].as_str().unwrap().contains("plain file name"), "{bad}");
    }
    for missing in ["secret.txt", "host.log.3", "host.log.0", "verityrf.log.1"] {
        assert_eq!(request(a, "GET", &format!("/logs/{missing}"), &local, "").0, 404, "{missing}");
    }
    assert_eq!(request(a, "POST", "/logs/host.log", &local, "").0, 405);

    // the token rules: a Host that is not local needs it, for the list and the files alike
    for (m, path) in [("POST", "/api/logs"), ("GET", "/logs/host.log")] {
        assert_eq!(request(a, m, path, "station.example:8320", "").0, 401, "{path}");
        assert_eq!(request(a, m, &format!("{path}?token=wrong"), "station.example:8320", "").0, 401, "{path}");
        assert_eq!(request(a, m, &format!("{path}?token={TOKEN}"), "station.example:8320", "").0, 200, "{path}");
        assert_eq!(request(a, m, path, "station.example:8320", &format!("Authorization: Bearer {TOKEN}\r\n")).0, 200, "{path}");
        // another site's page
        assert_eq!(request(a, m, path, &local, "Origin: http://evil.example\r\n").0, 403, "{path}");
    }

    w.server.stop();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn no_logs() {
    let api = EngineApi::default();
    let v = api.call("logs", &Value::Null).unwrap();
    assert_eq!(v["files"].as_array().map(Vec::len), Some(0));
    assert!(v["note"].is_string());
    assert_eq!(api.log_file("verityrf.log").err().map(|e| e.0), Some(404));
    assert!(api.endpoints().contains(&"logs"));
}
