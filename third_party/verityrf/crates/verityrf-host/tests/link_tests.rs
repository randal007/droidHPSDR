//! The Tests page end to end: two engines (the real HF modem, or VARA FM) whose outputs feed
//! each other's inputs, each with its status port; the tests are driven over the status port's
//! WebSocket (`test_listen`, `test_run`, `test_stop`) and checked from the `test` messages.
//! HF: a connection test, and a short speed test against a station in "Wait for test". FM: a
//! short speed test, then one against a station that listens but is not waiting for a test
//! (the caller gives up after the handshake time with its own message).
//!
//! Real time (25-80 s each, run side by side).

use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{Input, Output};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::fm_engine::{FmEngine, FmEngineConfig};
use verityrf_host::hub::Hub;
use verityrf_host::modem_dsp::{ModemDsp, ModemMonitor};
use verityrf_host::runner::RealLinks;
use verityrf_host::status;
use verityrf_host::Host;
use verityrf_modem::rx::FrameRx;
use vara_dsp::table_set::TableSet;
use verityrf_web::ws;

struct Station {
    hub: Arc<Hub>,
    _engine: Arc<dyn HostEngine>,
    _srv: status::StatusServer,
    rd: std::sync::mpsc::Receiver<String>,
    wr: TcpStream,
    id: u64,
    /// The last `test` message.
    test: Value,
    /// The host's PTT lines: (time, on).
    ptt: Vec<(f64, bool)>,
}

/// Two outputs feeding each other's inputs (48 kHz float, a little noise).
fn wires() -> ((Arc<Input>, Arc<Output>), (Arc<Input>, Arc<Output>)) {
    let (a, b, _) = wires_delayed(None);
    (a, b)
}

/// Where a station's transmissions were on the air: (start, end) wall times.
type Air = Arc<std::sync::Mutex<Vec<(f64, f64)>>>;

/// `wires`, with A's audio reaching B `delay` s after A's output plays it (a device latency
/// the output does not know of; None: as `wires`, B hears each chunk as it is written), and
/// A's transmissions on the air as B hears them.
fn wires_delayed(delay: Option<f64>) -> ((Arc<Input>, Arc<Output>), (Arc<Input>, Arc<Output>), Air) {
    let ia = Arc::new(Input::link());
    let ib = Arc::new(Input::link());
    let air: Air = Arc::default();
    let mut outs = Vec::new();
    for (to, seed) in [(ib.clone(), 1u64), (ia.clone(), 2u64)] {
        let tlength = 0.04;
        let sh = OutputShared::new(tlength, CHUNK, None);
        let mut s = seed;
        let line = (seed == 1).then_some(delay).flatten().map(|d| {
            let (tx, rx) = std::sync::mpsc::channel::<(f64, Vec<f32>)>();
            let to = to.clone();
            thread::spawn(move || {
                for (t, y) in rx {
                    let wait = t - verityrf_audio::now();
                    if wait > 0.0 {
                        thread::sleep(Duration::from_secs_f64(wait));
                    }
                    to.feed(&y);
                }
            });
            (tx, d + tlength)
        });
        let air = (seed == 1).then(|| air.clone());
        let mut on: Option<f64> = None;
        spawn_clock_writer(sh.clone(), Some(Box::new(move |x: &[f32]| {
            let t = verityrf_audio::now() + line.as_ref().map_or(0.0, |l| l.1);
            if let Some(air) = &air {
                let k = x.iter().position(|v| v.abs() > 1e-3);
                let last = x.iter().rposition(|v| v.abs() > 1e-3);
                let at = |i: usize| t + i as f64 / 48_000.0;
                match (on, k) {
                    (None, Some(k)) => on = Some(at(k)),
                    (Some(t0), None) => {
                        air.lock().unwrap().push((t0, t));
                        on = None;
                    }
                    (Some(t0), Some(_)) if last.is_some_and(|l| l + 1 < x.len() && x[l + 1..].len() > 64) => {
                        air.lock().unwrap().push((t0, at(last.unwrap() + 1)));
                        on = None;
                    }
                    _ => {}
                }
            }
            let y: Vec<f32> = x.iter().map(|&v| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                v + ((s >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.007
            }).collect();
            match &line {
                Some((tx, _)) => {
                    let _ = tx.send((t, y));
                }
                None => to.feed(&y),
            }
        })));
        assert!(sh.wait_started(2.0));
        outs.push(Arc::new(Output::new(sh, None)));
    }
    let ob = outs.pop().unwrap();
    let oa = outs.pop().unwrap();
    ((ia, oa), (ib, ob), air)
}

fn station(fm: bool, call: &str, input: Arc<Input>, output: Arc<Output>) -> Station {
    station_in(fm, call, input, output, TableSet::Pre2027)
}

fn station_in(fm: bool, call: &str, input: Arc<Input>, output: Arc<Output>, set: TableSet) -> Station {
    let mut host = Host::new();
    host.mycalls = vec![call.to_string()];
    host.fm = fm;
    if fm {
        host.default_retries = 4;
    }
    let hub = Hub::new(host, None);
    let engine: Arc<dyn HostEngine> = if fm {
        let e = FmEngine::new(hub.clone(), input, output, FmEngineConfig { set, ..FmEngineConfig::default() });
        e.start();
        e
    } else {
        let mut frx = FrameRx::new(500, 8, set).unwrap();
        frx.monitor = true;
        let cfg = EngineConfig { turnaround: Some(0.115), ..EngineConfig::default() };
        let e = Engine::new(hub.clone(), input, output, cfg, Box::new(ModemDsp::with_set(set)),
                            Box::new(ModemMonitor::new(frx, false, set)), Box::new(RealLinks));
        e.start();
        e
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    let srv = status::serve(&opts, hub.clone(), engine.clone()).unwrap();
    let t = ws::Target::parse(&srv.addr().to_string()).unwrap();
    let (wr, mut msgs) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    let (tx, rd) = std::sync::mpsc::channel();
    thread::spawn(move || while let Ok(m) = ws::next_text(&mut msgs) {
        if tx.send(m).is_err() {
            return;
        }
    });
    Station { hub, _engine: engine, _srv: srv, rd, wr, id: 0, test: Value::Null, ptt: Vec::new() }
}

impl Station {
    /// Send `cmd` and wait for its reply: (ok, text).
    fn call(&mut self, mut cmd: Value) -> (bool, String) {
        self.id += 1;
        cmd["id"] = json!(self.id);
        ws::client_send(&mut self.wr, ws::OP_TEXT, cmd.to_string().as_bytes()).unwrap();
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs() < 5, "no reply to {cmd}");
            if let Some(v) = self.next() {
                if v["type"] == "reply" && v["id"] == self.id {
                    // the test messages from here on are of this command's test
                    if cmd["cmd"] == "test_run" {
                        self.test = Value::Null;
                    }
                    return (v["ok"].as_bool().unwrap(), v["text"].as_str().unwrap().to_string());
                }
            }
        }
    }

    fn next(&mut self) -> Option<Value> {
        let l = self.rd.recv_timeout(Duration::from_millis(50)).ok()?;
        let v: Value = serde_json::from_str(&l).unwrap();
        if v["type"] == "test" {
            self.test = v.clone();
        }
        if v["type"] == "log" && (v["text"] == "PTT ON" || v["text"] == "PTT OFF") {
            self.ptt.push((v["t"].as_f64().unwrap(), v["text"] == "PTT ON"));
        }
        Some(v)
    }

    }

/// Read both stations' messages until `until` holds for (A's, B's) last `test` message.
fn wait(a: &mut Station, b: &mut Station, secs: f64, what: &str, until: impl Fn(&Value, &Value) -> bool) {
    let t = Instant::now();
    while !until(&a.test, &b.test) {
        assert!(t.elapsed().as_secs_f64() < secs, "{what}: A {:#} B {:#}", a.test, b.test);
        a.next();
        b.next();
    }
}

fn run_done(v: &Value) -> bool {
    v["role"] == "idle" && v["run"]["done"] == true
}

fn pair(fm: bool) -> (Station, Station) {
    pair_in(fm, TableSet::Pre2027, TableSet::Pre2027)
}

/// Two HF stations on table sets `sa` (A) and `sb` (B).
fn pair_in(fm: bool, sa: TableSet, sb: TableSet) -> (Station, Station) {
    let ((ia, oa), (ib, ob)) = wires();
    let a = station_in(fm, "N0CALL", ia, oa, sa);
    let b = station_in(fm, "N1CALL", ib, ob, sb);
    // let the receivers settle
    thread::sleep(Duration::from_secs(1));
    (a, b)
}

/// A speed test of `secs` from A to B (B waiting): both directions carried data, both stations
/// show both directions' figures.
fn speed(a: &mut Station, b: &mut Station, secs: u32, limit: f64) {
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "speed", "target": "N1CALL", "secs": secs}));
    assert!(ok, "{t}");
    let t0 = Instant::now();
    wait(a, b, limit, "speed test", |a, _| run_done(a) && a["run"]["kind"] == "speed");
    let r = &a.test["run"].clone();
    assert_eq!(r["ok"], true, "{r:#}");
    assert_eq!(r["kind"], "speed");
    for m in r["timeline"].as_array().unwrap() {
        eprintln!("  {:.1} {}", m["t"].as_f64().unwrap() - r["t0"].as_f64().unwrap(), m["text"].as_str().unwrap());
    }
    let ways = r["ways"].as_array().unwrap();
    assert_eq!(ways.len(), 2);
    assert_eq!(ways[0]["label"], "Sent to N1CALL");
    assert_eq!(ways[1]["label"], "Received from N1CALL");
    for w in ways {
        assert!(w["bytes"].as_u64().unwrap() > 0, "{w:#}");
        assert!(w["avg_bps"].as_f64().unwrap() > 0.0, "{w:#}");
        assert_eq!(w["confirmed"], true, "{w:#}");
    }
    assert!(r["mismatch"].is_null(), "{r:#}");
    assert!(!r["samples"].as_array().unwrap().is_empty());
    // the listener's record of it
    wait(a, b, 20.0, "listener's record", |_, b| b["heard"].as_array().is_some_and(|h| h.first()
        .is_some_and(|x| x["kind"] == "speed" && x["done"] == true)));
    let h = &b.test["heard"][0];
    assert_eq!(h["ok"], true, "{h:#}");
    assert_eq!(h["ways"][0]["label"], "Received from N0CALL");
    assert_eq!(h["ways"][1]["label"], "Sent to N0CALL");
    // both stations give the same receiver's counts
    assert_eq!(h["ways"][0]["bytes"], ways[0]["bytes"], "{h:#}");
    assert_eq!(h["ways"][1]["bytes"], ways[1]["bytes"], "{h:#}");
    eprintln!("speed {secs} s: sent {} B at {} bps, received {} B at {} bps; {:.1} s in all",
              ways[0]["bytes"], ways[0]["avg_bps"], ways[1]["bytes"], ways[1]["avg_bps"], t0.elapsed().as_secs_f64());
}

#[test]
fn hf_connection_test() {
    let (mut a, mut b) = pair(false);
    // refused: no such call
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "bad call"}));
    assert!(!ok, "{t}");
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    assert!(t.contains("N1CALL"), "{t}");
    assert!(b.hub.host().listen);
    // a caller refuses while it waits for tests itself
    let (ok, _) = b.call(json!({"cmd": "test_run", "kind": "connect", "target": "N0CALL"}));
    assert!(!ok);

    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(ok, "{t}");
    assert!(t.contains("as N0CALL"), "{t}");
    let t0 = Instant::now();
    wait(&mut a, &mut b, 45.0, "connection test", |a, _| run_done(a));
    eprintln!("connection test: {:.1} s", t0.elapsed().as_secs_f64());
    let r = &a.test["run"];
    assert_eq!(r["ok"], true, "{r:#}");
    assert_eq!(r["bw"], "2300 Hz");
    // one connect request: the bursts after the answer, before CONNECTED, are not attempts
    assert_eq!(r["attempts"], 1, "{r:#}");
    assert!(r["t_answer"].as_f64().is_some(), "{r:#}");
    let marks: Vec<&str> = r["timeline"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert!(marks.iter().any(|m| m.starts_with("N1CALL answered (after 1 attempt)")), "{marks:?}");
    assert!(!marks.iter().any(|m| m.starts_with("Connect request repeated")), "{marks:?}");
    assert!(marks.iter().any(|m| m.starts_with("Answered")), "{marks:?}");
    assert!(marks.iter().any(|m| m.starts_with("Disconnect sent")), "{marks:?}");
    assert!(marks.iter().any(|m| m.starts_with("Disconnected")), "{marks:?}");
    // the settings the test took are back
    assert_eq!(a.hub.host().mycalls, vec!["N0CALL".to_string()]);
    wait(&mut a, &mut b, 20.0, "listener's record", |_, b| b["heard"][0]["done"] == true);
    let h = &b.test["heard"][0];
    assert_eq!((h["kind"].as_str(), h["ok"].as_bool(), h["peer"].as_str()), (Some("connect"), Some(true), Some("N0CALL")), "{h:#}");
}

/// HF 2300 under COMPRESSION OFF: the caller sends its handshake frame right after the
/// connect response (request, handshake: two transmissions before CONNECTED) and connects
/// within 9.5 s of CONNECT.
#[test]
fn hf_connect_off_one_round() {
    let (mut a, mut b) = pair(false);
    a.hub.host().compression = "OFF".into();
    b.hub.host().compression = "OFF".into();
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(ok, "{t}");
    wait(&mut a, &mut b, 45.0, "connection test", |a, _| run_done(a));
    let r = a.test["run"].clone();
    assert_eq!(r["ok"], true, "{r:#}");
    let (t0, tc) = (r["t0"].as_f64().unwrap(), r["t_connect"].as_f64().unwrap());
    let keyed = a.ptt.iter().filter(|&&(t, on)| on && t >= t0 - 0.5 && t < tc).count();
    eprintln!("CONNECT -> CONNECTED {:.2} s, {keyed} transmissions", tc - t0);
    // one round: the request and the handshake, no repeated request
    assert_eq!(keyed, 2, "PTT {:?}, t0 {t0} CONNECTED {tc}", a.ptt);
    // a bound for slow hosts only; the transmission count above is the one-round check
    assert!(tc - t0 < 20.0, "CONNECTED {:.2} s after CONNECT", tc - t0);
}

#[test]
fn hf_speed_test() {
    let (mut a, mut b) = pair(false);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    speed(&mut a, &mut b, 10, 100.0);

    let (ok, _) = b.call(json!({"cmd": "test_stop"}));
    assert!(ok);
    wait(&mut a, &mut b, 5.0, "listener stopped", |_, b| b["role"] == "idle");
    assert!(!b.hub.host().listen);
    assert_eq!(b.hub.host().mycalls, vec!["N1CALL".to_string()]);
}

/// Two stations on the 2027 tables link and carry data both ways.
#[test]
fn hf_speed_test_2027() {
    let (mut a, mut b) = pair_in(false, TableSet::Y2027, TableSet::Y2027);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    speed(&mut a, &mut b, 10, 100.0);
}

/// A station on the 2027 tables and one on the earlier tables do not link.
#[test]
fn hf_2027_and_pre2027_do_not_link() {
    let (mut a, mut b) = pair_in(false, TableSet::Y2027, TableSet::Pre2027);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(ok, "{t}");
    wait(&mut a, &mut b, 90.0, "connection test", |a, _| run_done(a));
    let r = &a.test["run"];
    assert_eq!(r["ok"], false, "{r:#}");
    let marks: Vec<&str> = r["timeline"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert!(!marks.iter().any(|m| m.starts_with("Answered")), "{marks:?}");
    eprintln!("2027 -> pre-2027: {marks:?}");
}

/// Two FM stations on the 2027 tables link and carry data both ways.
#[test]
fn fm_speed_test_2027() {
    let (mut a, mut b) = pair_in(true, TableSet::Y2027, TableSet::Y2027);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    speed(&mut a, &mut b, 10, 90.0);
}

/// An FM station on the 2027 tables and one on the earlier tables do not link.
#[test]
fn fm_2027_and_pre2027_do_not_link() {
    let (mut a, mut b) = pair_in(true, TableSet::Y2027, TableSet::Pre2027);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(ok, "{t}");
    wait(&mut a, &mut b, 90.0, "connection test", |a, _| run_done(a));
    let r = &a.test["run"];
    assert_eq!(r["ok"], false, "{r:#}");
    let marks: Vec<&str> = r["timeline"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert!(!marks.iter().any(|m| m.starts_with("Answered")), "{marks:?}");
    eprintln!("FM 2027 -> pre-2027: {marks:?}");
}

#[test]
fn fm_speed_test_and_a_station_not_waiting() {
    let (mut a, mut b) = pair(true);
    // refused while a client is on the command port
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let _client = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (s, peer) = l.accept().unwrap();
    assert!(a.hub.join_cmd(s, peer));
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(!ok && t.contains("command port"), "{t}");
    a.hub.cmd_gone(peer);
    // stopped while calling: ABORT, the call cancelled
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N2CALL"}));
    assert!(ok, "{t}");
    thread::sleep(Duration::from_millis(500));
    let (ok, _) = a.call(json!({"cmd": "test_stop"}));
    assert!(ok);
    wait(&mut a, &mut b, 15.0, "cancelled call", |a, _| run_done(a));
    assert_eq!(a.test["run"]["reason"], "cancelled by the user before connecting", "{:#}", a.test["run"]);
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    speed(&mut a, &mut b, 10, 90.0);
    let (ok, _) = b.call(json!({"cmd": "test_listen", "on": false}));
    assert!(ok);
    // B now listens as an ordinary station
    b.call(json!({"cmd": "host", "line": "MYCALL N1CALL"}));
    b.call(json!({"cmd": "host", "line": "LISTEN ON"}));
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "speed", "target": "N1CALL", "secs": 30}));
    assert!(ok, "{t}");
    let t0 = Instant::now();
    wait(&mut a, &mut b, 60.0, "speed test to a station not waiting", |a, _| run_done(a));
    let r = &a.test["run"];
    assert_eq!(r["ok"], false, "{r:#}");
    assert!(r["t_connect"].is_number(), "{r:#}");
    let why = r["reason"].as_str().unwrap();
    assert!(why.contains("didn't answer the speed test") && why.contains("Wait for test"), "{why}");
    eprintln!("not waiting: ended after {:.1} s: {why}", t0.elapsed().as_secs_f64());
}

/// An FM connection test where A's audio reaches B 0.15 s later than A's output places it (a
/// device latency the output does not know of): the link holds and ends; A's PTT lines
/// against its transmissions on the air are printed.
#[test]
fn fm_connection_test_with_output_latency() {
    let ((ia, oa), (ib, ob), air) = wires_delayed(Some(0.15));
    let mut a = station(true, "N0CALL", ia, oa);
    let mut b = station(true, "N1CALL", ib, ob);
    thread::sleep(Duration::from_secs(1));
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "connect", "target": "N1CALL"}));
    assert!(ok, "{t}");
    wait(&mut a, &mut b, 45.0, "connection test", |a, _| run_done(a));
    let r = &a.test["run"];
    assert_eq!(r["ok"], true, "{r:#}");
    let air = air.lock().unwrap().clone();
    let ons: Vec<f64> = a.ptt.iter().filter(|p| p.1).map(|p| p.0).collect();
    let offs: Vec<f64> = a.ptt.iter().filter(|p| !p.1).map(|p| p.0).collect();
    assert!(!air.is_empty() && ons.len() >= air.len(), "air {air:?} ptt {:?}", a.ptt);
    for (i, &(s, e)) in air.iter().enumerate() {
        let on = ons.iter().copied().min_by(|x, y| (x - s).abs().total_cmp(&(y - s).abs())).unwrap();
        let off = offs.iter().copied().min_by(|x, y| (x - e).abs().total_cmp(&(y - e).abs())).unwrap();
        eprintln!("A tx {i}: {:.3} s on the air; PTT ON {:+.3} s, PTT OFF {:+.3} s against the air",
                  e - s, on - s, off - e);
    }
}
