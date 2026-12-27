//! The status port's transmit commands over its WebSocket (`/ws`) on the engine (stand-in DSP, a wall-clock output whose
//! samples are kept, a recording PTT device): tune with and without PTT, the live amplitude,
//! tune_stop, ptt_test per PTT method, device_check, input_gain, FM's fm_busy, the output level fields and the
//! replies.

use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::ptt::{Guarded, Ptt};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::fm_engine::{FmEngine, FmEngineConfig};
use verityrf_host::hub::Hub;
use verityrf_host::status;
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;
use verityrf_web::ws;

type Keys = Arc<Mutex<Vec<(bool, f64)>>>;

struct Rec(Keys);

impl Ptt for Rec {
    fn set(&mut self, on: bool) -> std::io::Result<()> {
        self.0.lock().unwrap().push((on, now()));
        Ok(())
    }
    fn lead(&self) -> f64 {
        0.02
    }
    fn tail(&self) -> f64 {
        0.01
    }
    fn describe(&self) -> String {
        "rec".into()
    }
}

struct Rig {
    hub: Arc<Hub>,
    keys: Keys,
    played: Arc<Mutex<Vec<f32>>>,
    /// The server's text messages, read on a thread of their own.
    rd: std::sync::mpsc::Receiver<String>,
    wr: TcpStream,
    id: u64,
    _srv: status::StatusServer,
}

fn rig(method: &str, device: bool) -> Rig {
    rig_mode(method, device, false)
}

fn rig_mode(method: &str, device: bool, fm: bool) -> Rig {
    let mut host = Host::new();
    host.ptt_method = method.into();
    let hub = Hub::new(host, None);
    let input = Arc::new(Input::link());
    {
        let inp = input.clone();
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            for k in 1u64.. {
                sleep_until(t0 + k as f64 * 0.01);
                inp.feed(&z);
            }
        });
    }
    let played = Arc::new(Mutex::new(Vec::new()));
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    let p2 = played.clone();
    spawn_clock_writer(sh.clone(), Some(Box::new(move |x: &[f32]| p2.lock().unwrap().extend_from_slice(x))));
    assert!(sh.wait_started(2.0));
    let keys: Keys = Arc::default();
    let ptt = device.then(|| Box::new(Guarded::new(Box::new(Rec(keys.clone())), 30.0, None)) as Box<dyn Ptt>);
    let out = Arc::new(Output::new(sh, ptt));
    let e: Arc<dyn HostEngine> = if fm {
        let engine = FmEngine::new(hub.clone(), input, out, FmEngineConfig::default());
        engine.start();
        engine
    } else {
        let engine = Engine::new(hub.clone(), input, out, EngineConfig::default(),
                                 Box::new(StubDsp::default()), Box::new(StubMonitor::default()),
                                 Box::new(StubLinks));
        engine.start();
        engine
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    let srv = status::serve(&opts, hub.clone(), e).unwrap();
    let t = ws::Target::parse(&srv.addr().to_string()).unwrap();
    let (wr, mut msgs) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    let (tx, rd) = std::sync::mpsc::channel();
    thread::spawn(move || while let Ok(m) = ws::next_text(&mut msgs) {
        if tx.send(m).is_err() {
            return;
        }
    });
    Rig { hub, keys, played, rd, wr, id: 0, _srv: srv }
}

impl Rig {
    /// Send `cmd` with a new id; returns the id.
    fn send(&mut self, mut cmd: Value) -> u64 {
        self.id += 1;
        cmd["id"] = json!(self.id);
        ws::client_send(&mut self.wr, ws::OP_TEXT, cmd.to_string().as_bytes()).unwrap();
        self.id
    }

    /// The next message of `kind` (and `id`, for replies) within `secs`.
    fn next(&mut self, kind: &str, id: Option<u64>, secs: f64) -> Value {
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs_f64() < secs, "no {kind} within {secs} s");
            let Ok(l) = self.rd.recv_timeout(Duration::from_millis(100)) else { continue };
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["type"] == kind && id.is_none_or(|i| v["id"] == i) {
                return v;
            }
        }
    }

    fn call(&mut self, cmd: Value, secs: f64) -> Value {
        let id = self.send(cmd);
        self.next("reply", Some(id), secs)
    }

    fn keys(&self) -> Vec<bool> {
        self.keys.lock().unwrap().iter().map(|k| k.0).collect()
    }

    /// The largest sample played since sample `from`.
    fn peak_since(&self, from: usize) -> f32 {
        self.played.lock().unwrap()[from..].iter().fold(0f32, |m, v| m.max(v.abs()))
    }

    fn played_len(&self) -> usize {
        self.played.lock().unwrap().len()
    }
}

#[test]
fn hello_names_the_commands() {
    let mut r = rig("rigctld", true);
    let h = r.next("hello", None, 2.0);
    let f: Vec<&str> = h["features"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect();
    for k in ["tune", "tune_ptt", "ptt_test", "amp", "input_gain", "out_level"] {
        assert!(f.contains(&k), "{k} missing from {f:?}");
    }
    let s = r.next("status", None, 2.0);
    assert_eq!(s["ptt_method"], "rigctld");
    assert_eq!(s["input_gain_db"], 0.0);
    assert!((s["amp"].as_f64().unwrap() - 0.19).abs() < 1e-6);
    assert!(s["out_peak_db"].as_f64().unwrap() < -150.0);
}

#[test]
fn tune_without_and_with_ptt() {
    let mut r = rig("rigctld", true);
    // without PTT: the tone plays at the amplitude, the device is not touched
    let from = r.played_len();
    let id = r.send(json!({"cmd": "tune", "secs": 0.6, "ptt": false}));
    let s = r.next("status", None, 2.0);
    assert_eq!(s["tuning"], true);
    let mut seen = -200.0f64;
    let t = Instant::now();
    let rep = loop {
        let Ok(l) = r.rd.recv_timeout(Duration::from_millis(100)) else {
            assert!(t.elapsed().as_secs() < 5);
            continue;
        };
        let v: Value = serde_json::from_str(&l).unwrap();
        if v["type"] == "status" {
            seen = seen.max(v["out_peak_db"].as_f64().unwrap());
        }
        if v["type"] == "reply" && v["id"] == id {
            break v;
        }
    };
    assert_eq!(rep["ok"], true, "{rep}");
    assert!(rep["text"].as_str().unwrap().contains("without PTT"), "{rep}");
    assert!(r.keys().is_empty());
    let pk = r.peak_since(from);
    assert!((pk - 0.19).abs() < 0.002, "peak {pk}");
    // the status port's output level while it played: 0.19 is -14.4 dBFS
    assert!((seen + 14.4).abs() < 0.5, "out_peak_db {seen}");
    // with PTT: keyed and released
    let rep = r.call(json!({"cmd": "tune", "secs": 0.5}), 5.0);
    assert_eq!(rep["ok"], true, "{rep}");
    assert_eq!(r.keys(), vec![true, false]);
    assert!(r.hub.status().ptt == false);
}

#[test]
fn amp_is_live_and_tune_stops_early() {
    let mut r = rig("vox", false);
    let rep = r.call(json!({"cmd": "amp", "amp": 0.4}), 2.0);
    assert_eq!(rep["ok"], true);
    let from = r.played_len();
    let id = r.send(json!({"cmd": "tune", "secs": 10, "ptt": false}));
    thread::sleep(Duration::from_millis(500));
    let pk = r.peak_since(from);
    assert!((pk - 0.4).abs() < 0.005, "peak {pk}");
    // a level changed while it plays is heard within LIVE_AHEAD
    let mid = r.played_len();
    let _ = r.call(json!({"cmd": "amp", "amp": 0.1}), 2.0);
    thread::sleep(Duration::from_millis(400));
    let late = r.played_len() - 4800;
    let pk2 = r.peak_since(late.max(mid));
    assert!((pk2 - 0.1).abs() < 0.005, "peak after the change {pk2}");
    let t = Instant::now();
    let _ = r.call(json!({"cmd": "tune_stop"}), 2.0);
    let rep = r.next("reply", Some(id), 3.0);
    assert!(t.elapsed().as_secs_f64() < 1.0);
    assert_eq!(rep["ok"], true);
    // out of range: clamped
    let rep = r.call(json!({"cmd": "amp", "amp": 3.0}), 2.0);
    assert_eq!(rep["text"], "amp 1.000");
}

#[test]
fn ptt_test_per_method() {
    // a device: keyed for the time asked and released
    let mut r = rig("serial", true);
    let rep = r.call(json!({"cmd": "ptt_test", "secs": 0.3}), 3.0);
    assert_eq!(rep["ok"], true, "{rep}");
    let k = r.keys.lock().unwrap().clone();
    assert_eq!(k.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false]);
    let held = k[1].1 - k[0].1;
    assert!((0.3..0.45).contains(&held), "held {held}");
    // not while another test holds the transmitter
    let id = r.send(json!({"cmd": "tune", "secs": 1.0}));
    thread::sleep(Duration::from_millis(100));
    let rep = r.call(json!({"cmd": "ptt_test", "secs": 0.3}), 2.0);
    assert_eq!(rep["ok"], false);
    assert!(rep["text"].as_str().unwrap().contains("refused"));
    let _ = r.next("reply", Some(id), 3.0);
    // VOX: refused, nothing keyed
    let mut r = rig("vox", false);
    let rep = r.call(json!({"cmd": "ptt_test"}), 2.0);
    assert_eq!(rep["ok"], false);
    assert!(rep["text"].as_str().unwrap().contains("VOX"));
    // the client keys: refused with no command client
    let mut r = rig("host", false);
    let rep = r.call(json!({"cmd": "ptt_test"}), 2.0);
    assert_eq!(rep["ok"], false);
    assert!(rep["text"].as_str().unwrap().contains("no client"));
}

#[test]
fn input_gain_is_live() {
    let mut r = rig("host", false);
    let rep = r.call(json!({"cmd": "input_gain", "db": -6}), 2.0);
    assert_eq!(rep["ok"], true);
    assert_eq!(rep["text"], "input gain -6.0 dB");
    let t = Instant::now();
    loop {
        let s = r.next("status", None, 2.0);
        if s["input_gain_db"] == -6.0 {
            break;
        }
        assert!(t.elapsed().as_secs() < 2);
    }
    let rep = r.call(json!({"cmd": "input_gain"}), 2.0);
    assert_eq!(rep["ok"], false);
}

#[test]
fn fm_busy_is_live() {
    let mut r = rig_mode("host", false, true);
    let s = r.next("status", None, 2.0);
    assert_eq!(s["fm_busy"], "normal");
    assert_eq!(s["sense"]["busy"], false);
    assert!(s["sense"]["level_db"].is_null(), "digital silence: {s}");
    let rep = r.call(json!({"cmd": "fm_busy", "level": "high"}), 2.0);
    assert_eq!(rep["ok"], true);
    assert_eq!(rep["text"], "FM busy detection high");
    let t = Instant::now();
    while r.next("status", None, 2.0)["fm_busy"] != "high" {
        assert!(t.elapsed().as_secs() < 2);
    }
    assert_eq!(r.call(json!({"cmd": "fm_busy", "level": "loud"}), 2.0)["ok"], false);
    // HF has no such setting
    let mut h = rig("host", false);
    assert_eq!(h.next("status", None, 2.0)["fm_busy"], Value::Null);
    assert_eq!(h.call(json!({"cmd": "fm_busy", "level": "low"}), 2.0)["ok"], false);
}

#[test]
fn drive_is_live_without_a_registered_call() {
    let mut r = rig_mode("host", false, true);
    let rep = r.call(json!({"cmd": "drive", "db": -18}), 2.0);
    assert_eq!(rep["ok"], true, "{rep}");
    let t = Instant::now();
    while r.next("status", None, 2.0)["drive"] != -18 {
        assert!(t.elapsed().as_secs() < 2);
    }
    assert_eq!(r.call(json!({"cmd": "drive", "db": -50}), 2.0)["text"], "drive level -30 dB");
    assert_eq!(r.call(json!({"cmd": "drive"}), 2.0)["ok"], false);
    // HF has no drive level
    let mut h = rig("host", false);
    assert_eq!(h.call(json!({"cmd": "drive", "db": -5}), 2.0)["ok"], false);
}

#[test]
fn device_check_asks_the_open_device() {
    // the engine's PTT device answers (here: its description), nothing is keyed
    let mut r = rig("cm108", true);
    let rep = r.call(json!({"cmd": "device_check"}), 3.0);
    assert_eq!((rep["ok"].as_bool(), rep["text"].as_str()), (Some(true), Some("rec")), "{rep}");
    assert!(r.keys.lock().unwrap().is_empty());
    // no device held
    let mut r = rig("host", false);
    let rep = r.call(json!({"cmd": "device_check"}), 3.0);
    assert_eq!(rep["ok"], false);
    assert!(rep["text"].as_str().unwrap().contains("no PTT device"), "{rep}");
}

#[test]
fn system_message_has_sane_values() {
    for fm in [false, true] {
        let mut r = rig_mode("rigctld", true, fm);
        let h = r.next("hello", None, 2.0);
        assert!(h["features"].as_array().unwrap().iter().any(|f| f == "system"));
        // the first right away (replayed or sent), then one every 2 s with the CPU over it
        let _ = r.next("system", None, 3.0);
        let s = r.next("system", None, 3.0);
        assert_eq!(s["every"], 2.0);
        assert_eq!(s["os"], std::env::consts::OS);
        assert!(s["cpus"].as_u64().unwrap() >= 1);
        let cpu = s["cpu_pct"].as_f64().unwrap();
        assert!((0.0..=100.0 * s["cpus"].as_f64().unwrap() + 50.0).contains(&cpu), "{cpu}");
        if cfg!(target_os = "linux") {
            let sys = s["cpu_sys_pct"].as_f64().unwrap();
            assert!((0.0..=100.0).contains(&sys), "{sys}");
            let (used, total) = (s["mem_used_mb"].as_f64().unwrap(), s["mem_total_mb"].as_f64().unwrap());
            assert!(total > 64.0 && used > 0.0 && used <= total, "{used} of {total}");
            assert!(s["rss_mb"].as_f64().unwrap() > 1.0);
        }
        // the receiver keeps up with the zeros fed (a stand-in DSP on HF; the FM receive loop)
        let lag = s["rx_lag_s"].as_f64().unwrap();
        assert!((0.0..0.5).contains(&lag), "fm {fm}: lag {lag}");
        assert!(s["rx_lag_max_s"].as_f64().unwrap() >= lag);
        // the wall-clock writer counts underruns; nothing was late or lost
        assert!(s["underruns"].as_u64().is_some(), "{s}");
        assert_eq!(s["late"], 0);
        assert_eq!(s["in_lost"], 0);
        assert_eq!(s["out_lost"], 0);
        assert!(s["cb_max_ms"].as_f64().unwrap() >= 0.0);
        assert!(s["unavailable"].is_object());
    }
}
