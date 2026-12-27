//! Settings' radio tests over the status port's WebSocket, on a stand-in IC-9700 (a pty) keyed
//! through Hamlib: rig_check, rig_set_mode / rig_set_freq (before → after), rig_ptt_test with
//! Hamlib's key and release times, rig_split_test, and each refused while not idle.
#![cfg(unix)]

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use verityrf_audio::hamlib::fake::{FakeRig, Kind};
use verityrf_audio::hamlib::{HamlibPtt, LineState, Presets, PttBy, RigHandle, RigSettings};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::ptt::{Guarded, Ptt};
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
    fn send(&mut self, mut cmd: Value) -> u64 {
        self.id += 1;
        cmd["id"] = json!(self.id);
        ws::client_send(&mut self.wr, ws::OP_TEXT, cmd.to_string().as_bytes()).unwrap();
        self.id
    }

    fn reply(&mut self, id: u64, secs: f64) -> Value {
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs_f64() < secs, "no reply within {secs} s");
            let Ok(l) = self.rd.recv_timeout(Duration::from_millis(100)) else { continue };
            let v: Value = serde_json::from_str(&l).unwrap();
            if v["type"] == "reply" && v["id"] == id {
                return v;
            }
        }
    }

    fn call(&mut self, cmd: Value, secs: f64) -> (bool, String) {
        let id = self.send(cmd);
        let v = self.reply(id, secs);
        (v["ok"] == true, v["text"].as_str().unwrap_or("").to_string())
    }
}

#[test]
fn radio_tests_over_the_status_port() {
    if !verityrf_audio::hamlib_sys::available() {
        return;
    }
    let fake = FakeRig::start(Kind::Icom);
    let s = RigSettings { freq_offset_hz: 0.0,
        model: 3081, port: fake.path.clone(), baud: 0, civaddr: String::new(), conf: vec![], ptt: PttBy::Cat,
        rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: true, set_mode: true, keys: true,
        presets: Presets { hf_mode: "PKTUSB".into(), fm_mode: "PKTFM".into(), hf_freq_hz: 14_105_000.0,
                           fm_freq_hz: 145_175_000.0, ..Default::default() },
        split: Default::default(),
    };
    let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
    rig.make_current();
    let mut host = Host::new();
    host.ptt_method = "hamlib".into();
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
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let ptt = Box::new(Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 30.0, None)) as Box<dyn Ptt>;
    let out = Arc::new(Output::new(sh, Some(ptt)));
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

    let (ok, t) = w.call(json!({"cmd": "rig_check"}), 30.0);
    assert!(ok && t.contains("IC-9700") && t.contains("144.174.000 MHz") && t.contains("round trip"), "{t}");
    let (ok, t) = w.call(json!({"cmd": "rig_set_mode", "fm": true}), 15.0);
    assert!(ok && t.contains("FM mode") && t.ends_with("→ PKTFM"), "{t}");
    let r = fake.radio.lock().unwrap().clone();
    assert!(r.mode == 0x05 && r.data, "{r:?}");
    let (ok, t) = w.call(json!({"cmd": "rig_set_freq", "fm": false}), 15.0);
    assert!(ok && t.contains("144.174.000 MHz → 14.105.000 MHz"), "{t}");
    assert_eq!(fake.radio.lock().unwrap().freq, 14_105_000);
    let (ok, t) = w.call(json!({"cmd": "rig_split_test"}), 15.0);
    assert!(!ok && t.contains("split"), "{t}");
    let (ok, t) = w.call(json!({"cmd": "rig_ptt_test", "secs": 0.3}), 15.0);
    assert!(ok && t.contains("Hamlib key") && t.contains("release"), "{t}");
    assert!(!fake.ptt());
    // not while transmitting: a tune holds the transmitter
    let id = w.send(json!({"cmd": "rig_ptt_test", "secs": 1.0, "tone": true}));
    thread::sleep(Duration::from_millis(300));
    assert!(fake.ptt(), "keyed for the tone");
    let (ok, t) = w.call(json!({"cmd": "rig_set_freq"}), 5.0);
    assert!(!ok && t.contains("transmitting or tuning"), "{t}");
    let (ok, t) = w.call(json!({"cmd": "rig_check"}), 5.0);
    assert!(!ok && t.contains("refused"), "{t}");
    let v = w.reply(id, 10.0);
    assert!(v["ok"] == true && v["text"].as_str().unwrap().contains("Hamlib key"), "{v}");
    assert!(!fake.ptt());
    drop(srv);
}
