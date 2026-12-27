//! The status port's streams to clients slower than the feed: a client that reads slowly gets
//! every event and reply in order and only the newest snapshots (spectra left out); a client
//! that stops reading is cut off once its writes stall, having taken a bounded amount.

use std::io::Read;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use verityrf_host::web::{self, Api, Clients, Feed, WebOptions};
use verityrf_web::{stream, ws};

/// A feed of 4 kB spectra as fast as it can go, a numbered log line every 10 ms, and a reply
/// to each command.
struct Flood {
    clients: Arc<Clients>,
}

impl Feed for Flood {
    fn join(&self) -> (Vec<Arc<str>>, Receiver<Arc<str>>, SyncSender<Arc<str>>) {
        let (rx, own) = self.clients.add();
        (vec![json!({"type": "hello"}).to_string().into()], rx, own)
    }
    fn command(&self, v: &Value, own: &SyncSender<Arc<str>>) {
        web::reply(own, &v["id"], "x", true, "done");
    }
}

struct NoApi;

impl Api for NoApi {
    fn endpoints(&self) -> Vec<&'static str> {
        Vec::new()
    }
    fn call(&self, _: &str, _: &Value) -> Result<Value, String> {
        Err("none".into())
    }
}

fn flood(stop: Arc<AtomicBool>) -> (web::Web, SocketAddr) {
    let clients: Arc<Clients> = Arc::default();
    let opts = WebOptions { what: "test port", bind: "127.0.0.1".into(), port: 0, token: None, require_token: false, routes: Vec::new() };
    let w = web::serve(&opts, Arc::new(Flood { clients: clients.clone() }), Arc::new(NoApi)).unwrap();
    let a = w.server.addr();
    thread::spawn(move || {
        let db = vec![-120.0f32; 600];
        let mut k = 0u64;
        while !stop.load(Ordering::SeqCst) {
            k += 1;
            let mut v: Vec<Arc<str>> = vec![json!({"type": "spectrum", "n": k, "db": db}).to_string().into()];
            if k % 10 == 0 {
                v.push(json!({"type": "log", "n": k / 10}).to_string().into());
            }
            clients.send(&v);
            thread::sleep(Duration::from_millis(1));
        }
    });
    (w, a)
}

#[test]
fn a_slow_reader_gets_every_event_and_the_newest_snapshots() {
    let stop = Arc::new(AtomicBool::new(false));
    let (_w, a) = flood(stop.clone());
    let t = ws::Target::parse(&a.to_string()).unwrap();
    let (mut w, mut r) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    ws::client_send(&mut w, ws::OP_TEXT, br#"{"cmd":"x","id":5}"#).unwrap();
    let (mut logs, mut spectra, mut last_spectrum, mut replied) = (Vec::new(), 0u64, 0u64, false);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(3) {
        let v: Value = serde_json::from_str(&ws::next_text(&mut r).unwrap()).unwrap();
        match v["type"].as_str().unwrap() {
            "log" => logs.push(v["n"].as_u64().unwrap()),
            "spectrum" => {
                let n = v["n"].as_u64().unwrap();
                assert!(n > last_spectrum);
                last_spectrum = n;
                spectra += 1;
            }
            "reply" => replied = v["id"] == 5,
            _ => {}
        }
        // a reader at about 100 lines a second
        thread::sleep(Duration::from_millis(10));
    }
    stop.store(true, Ordering::SeqCst);
    assert!(replied, "no reply");
    assert!(logs.len() > 20, "{} log lines", logs.len());
    assert!(logs.windows(2).all(|p| p[1] == p[0] + 1), "log lines lost or out of order");
    assert!(spectra < last_spectrum / 2, "{spectra} spectra of {last_spectrum} sent: none left out");
}

#[test]
fn a_client_that_stops_reading_is_cut_off() {
    let stop = Arc::new(AtomicBool::new(false));
    let (_w, a) = flood(stop.clone());
    let t = ws::Target::parse(&a.to_string()).unwrap();
    let (mut s, _r) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    thread::sleep(stream::WRITE_STALL + Duration::from_secs(3));
    // what was sent before the stall, then the end of the connection
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut n = 0usize;
    let mut buf = vec![0u8; 65536];
    let ended = loop {
        match s.read(&mut buf) {
            Ok(0) => break true,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break true,
            Err(_) => break false,
        }
        if n > 64 << 20 {
            break false;
        }
    };
    stop.store(true, Ordering::SeqCst);
    assert!(ended, "the connection is still open after {n} bytes");
    assert!(n < 16 << 20, "{n} bytes queued for a client that did not read");
    eprintln!("a client that stopped reading took {n} bytes before it was cut off");
}
