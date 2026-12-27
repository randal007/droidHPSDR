//! The Radio page's commands over the status port's WebSocket, on Hamlib's dummy rig:
//! rig_panel (the controls offered, the values coming in `status.rig.panel`) and rig_control
//! (a change read back; refused while not idle, but the AF gain).

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use verityrf_audio::hamlib::{LineState, Presets, PttBy, RigHandle, RigSettings};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::Hub;
use verityrf_host::status;
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;
use verityrf_web::ws;

struct Ws {
    rd: std::sync::mpsc::Receiver<String>,
    wr: std::net::TcpStream,
    id: u64,
}

impl Ws {
    fn send(&mut self, mut cmd: Value) {
        self.id += 1;
        cmd["id"] = json!(self.id);
        ws::client_send(&mut self.wr, ws::OP_TEXT, cmd.to_string().as_bytes()).unwrap();
    }

    fn call(&mut self, cmd: Value, secs: f64) -> Value {
        self.send(cmd);
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs_f64() < secs, "no reply within {secs} s");
            let Ok(l) = self.rd.recv_timeout(Duration::from_millis(100)) else { continue };
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["type"] == "reply" && v["id"] == self.id {
                return v;
            }
        }
    }

    /// The next status message's `rig.panel` that satisfies `f`.
    fn panel_until(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            assert!(t.elapsed() < Duration::from_secs(10), "no panel with {what}");
            let Ok(l) = self.rd.recv_timeout(Duration::from_millis(100)) else { continue };
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["type"] == "status" && f(&v["rig"]["panel"]) {
                return v["rig"]["panel"].clone();
            }
        }
    }
}

#[test]
fn the_radio_page_over_the_status_port() {
    if !verityrf_audio::hamlib_sys::available() {
        return;
    }
    let s = RigSettings { freq_offset_hz: 0.0,
        model: 1, port: String::new(), baud: 0, civaddr: String::new(), conf: vec![], ptt: PttBy::Cat,
        rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: true, set_mode: true, keys: false,
        presets: Presets::default(), split: Default::default(),
    };
    let rig = RigHandle::open(s, Duration::from_secs(10)).unwrap();
    rig.make_current();
    let hub = Hub::new(Host::new(), None);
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
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let e: Arc<dyn HostEngine> = {
        let engine = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                                 Box::new(StubMonitor::default()), Box::new(StubLinks));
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
    let mut w = Ws { rd, wr, id: 0 };

    let v = w.call(json!({"cmd": "rig_panel"}), 5.0);
    assert_eq!(v["ok"], true, "{v}");
    let d = &v["data"];
    assert_eq!(d["read_only"], false);
    let names: Vec<&str> = d["levels"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    for n in ["AF", "RF", "SQL", "PREAMP", "AGC", "RFPOWER"] {
        assert!(names.contains(&n), "{n}: {names:?}");
    }
    assert!(d["meters"].as_array().unwrap().iter().any(|m| m["name"] == "STRENGTH" && m["kind"] == "s"));
    let p = w.panel_until("the S-meter and AF", |p| p["meters"]["STRENGTH"].is_number() && p["levels"]["AF"].is_number());
    assert!(p["meters_at"].as_f64().unwrap() > 0.0);

    let v = w.call(json!({"cmd": "rig_control", "level": "AF", "value": 0.42}), 5.0);
    assert!(v["ok"] == true && v["text"] == "AF gain 42 %", "{v}");
    w.panel_until("AF 0.42", |p| (p["levels"]["AF"].as_f64().unwrap_or(0.0) - 0.42).abs() < 1e-6);
    let v = w.call(json!({"cmd": "rig_control", "func": "NB", "on": true}), 5.0);
    assert!(v["ok"] == true, "{v}");
    let v = w.call(json!({"cmd": "rig_control", "level": "NOSUCH", "value": 1}), 5.0);
    assert!(v["ok"] == false && v["text"].as_str().unwrap().contains("does not set"), "{v}");
    let v = w.call(json!({"cmd": "rig_control", "nothing": 1}), 5.0);
    assert_eq!(v["ok"], false, "{v}");

    // while a tune runs (no PTT): the RF gain refused, the AF gain allowed
    w.send(json!({"cmd": "tune", "secs": 3, "ptt": false}));
    thread::sleep(Duration::from_millis(300));
    let v = w.call(json!({"cmd": "rig_control", "level": "RF", "value": 0.5}), 5.0);
    assert!(v["ok"] == false && v["text"].as_str().unwrap().contains("only while idle"), "{v}");
    let v = w.call(json!({"cmd": "rig_control", "level": "AF", "value": 0.2}), 5.0);
    assert_eq!(v["ok"], true, "{v}");
    drop(srv);
}
