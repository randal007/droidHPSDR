//! The engine end to end on the stand-in DSP and link machines, with a wall-clock output and
//! a fed input: the call retry cycle and its lines, CQFRAME's lines, MISSING SOUNDCARD, and
//! the TCP ports.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, EngineRef};
use verityrf_host::hub::{Hub, HubEvent, HubOut};
use verityrf_host::server::{self, Ports};
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;

struct Rig {
    hub: Arc<Hub>,
    engine: Arc<Engine>,
    feeding: Arc<AtomicBool>,
}

fn rig() -> Rig {
    let hub = Hub::new(Host::new(), None);
    *hub.capture.lock().unwrap() = Some(Vec::new());
    let input = Arc::new(Input::link());
    let feeding = Arc::new(AtomicBool::new(true));
    {
        let (inp, f) = (input.clone(), feeding.clone());
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            for k in 1u64.. {
                sleep_until(t0 + k as f64 * 0.01);
                if f.load(Ordering::SeqCst) {
                    inp.feed(&z);
                }
            }
        });
    }
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let engine = Engine::new(hub.clone(), input, out, EngineConfig::default(),
                             Box::new(StubDsp::default()), Box::new(StubMonitor::default()),
                             Box::new(StubLinks));
    engine.start();
    Rig { hub, engine, feeding }
}

impl Rig {
    fn cmd(&self, line: &str) {
        self.hub.logline(">", line, now());
        let mut out = HubOut(self.hub.clone());
        let mut e = EngineRef(self.engine.clone());
        self.hub.host().command(line, &mut e, &mut out);
    }
    fn writes(&self) -> Vec<(f64, Vec<String>)> {
        self.hub.capture.lock().unwrap().clone().unwrap()
    }
    fn clear(&self) {
        *self.hub.capture.lock().unwrap() = Some(Vec::new());
    }
    fn wait_for(&self, line: &str, timeout: f64) -> Option<f64> {
        let end = now() + timeout;
        while now() < end {
            if let Some((t, _)) = self.writes().into_iter().find(|(_, w)| w.iter().any(|l| l == line)) {
                return Some(t);
            }
            thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

fn flat(w: &[(f64, Vec<String>)]) -> Vec<String> {
    w.iter().map(|(_, l)| l.join("|")).collect()
}

#[test]
fn unanswered_call_cycle_and_lines() {
    let r = rig();
    r.cmd("MYCALL Q0CALL");
    r.cmd("RETRIES 3");
    let mut cycles = Vec::new();
    for sess in ["WINLINK SESSION", "P2P SESSION"] {
        r.cmd(sess);
        r.clear();
        r.cmd("CONNECT Q0CALL N2CALL");
        assert!(r.wait_for("DISCONNECTED", 20.0).is_some(), "{sess}: no DISCONNECTED");
        thread::sleep(Duration::from_millis(100));
        let w: Vec<_> = r.writes().into_iter().filter(|(_, l)| !l[0].starts_with("REGISTERED")).collect();
        let f = flat(&w);
        // OK; per attempt PTT ON (BUSY ON after the first) and PTT OFF; DISCONNECTED, BUSY OFF
        assert_eq!(f, vec!["OK", "PTT ON", "BUSY ON", "PTT OFF", "PTT ON", "PTT OFF", "PTT ON",
                           "PTT OFF", "DISCONNECTED", "BUSY OFF"], "{sess}");
        let on: Vec<f64> = w.iter().filter(|(_, l)| l[0] == "PTT ON").map(|(t, _)| *t).collect();
        let off: Vec<f64> = w.iter().filter(|(_, l)| l[0] == "PTT OFF").map(|(t, _)| *t).collect();
        // PTT OFF 0.045 s after the 0.75 s burst; the next PTT ON CALL_WAIT (+P2P) after the
        // burst's end plus the output's latency
        for i in 0..3 {
            let d = off[i] - on[i];
            assert!((d - 0.795).abs() < 0.02, "{sess} PTT span {d}");
        }
        cycles.push(on[1] - on[0]);
    }
    let extra = cycles[1] - cycles[0];
    assert!((extra - (850.0 - 438.0) / 750.0).abs() < 0.03, "P2P extra {extra} ({cycles:?})");
    assert!(cycles[0] > 0.75 + 1.27 && cycles[0] < 0.75 + 1.27 + 0.12, "cycle {cycles:?}");
}

#[test]
fn activity_lines_of_an_unanswered_call() {
    let r = rig();
    let seen: Arc<std::sync::Mutex<Vec<(f64, String)>>> = Arc::default();
    {
        let s = seen.clone();
        r.hub.subscribe_events(move |e| {
            if let HubEvent::Activity(a) = e {
                s.lock().unwrap().push((a.t, a.text.clone()));
            }
        });
    }
    r.cmd("MYCALL Q0CALL");
    r.cmd("RETRIES 3");
    r.cmd("CONNECT Q0CALL N2CALL");
    assert!(r.wait_for("DISCONNECTED", 20.0).is_some());
    thread::sleep(Duration::from_millis(100));
    r.cmd("BW9999");
    let v = seen.lock().unwrap().clone();
    let texts: Vec<&str> = v.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(texts, vec!["Connecting to N2CALL... 1/3", "Connecting to N2CALL... 2/3",
                           "Connecting to N2CALL... 3/3",
                           "Disconnected      TX: 0 Bytes (Max: 0 bps)   RX: 0 Bytes (Max: 0 bps)   Session Time: 00:06",
                           "Wrong command: BW9999"]);
}

#[test]
fn abort_and_listen_off_during_a_call() {
    let r = rig();
    r.cmd("MYCALL Q0CALL");
    r.clear();
    r.cmd("CONNECT Q0CALL N2CALL");
    thread::sleep(Duration::from_millis(1500));
    r.cmd("LISTEN OFF");
    let t = r.wait_for("DISCONNECTED", 3.0).expect("DISCONNECTED after LISTEN OFF");
    let f = flat(&r.writes());
    assert_eq!(&f[f.len() - 2..], &["DISCONNECTED", "BUSY OFF"]);
    let _ = t;
    // ABORT: DISCONNECTED, BUSY OFF 1.34 s later
    thread::sleep(Duration::from_millis(300));
    r.clear();
    r.cmd("CONNECT Q0CALL N2CALL");
    thread::sleep(Duration::from_millis(1500));
    r.cmd("ABORT");
    let td = r.wait_for("DISCONNECTED", 3.0).unwrap();
    let tb = r.wait_for("BUSY OFF", 3.0).unwrap();
    assert!((tb - td - 1.34).abs() < 0.05, "BUSY OFF {:.3} s after", tb - td);
}

#[test]
fn cqframe_lines() {
    let r = rig();
    let lit: Arc<std::sync::Mutex<Vec<(bool, &'static str)>>> = Arc::default();
    {
        let l = lit.clone();
        r.hub.subscribe_events(move |e| {
            if let HubEvent::Light(x) = e {
                l.lock().unwrap().push((x.tx, x.lit.light));
            }
        });
    }
    r.clear();
    r.cmd("CQFRAME N0CALL 500");
    assert!(r.wait_for("BUSY OFF", 5.0).is_some());
    let w = r.writes();
    assert_eq!(flat(&w), vec!["OK|PENDING|PTT ON", "BUSY ON", "PTT OFF", "CANCELPENDING", "BUSY OFF"]);
    let t = |s: &str| w.iter().find(|(_, l)| l.join("|") == s).unwrap().0;
    assert!((t("CANCELPENDING") - t("PTT OFF") - 0.04).abs() < 0.015);
    assert!((t("BUSY OFF") - t("CANCELPENDING") - 0.02).abs() < 0.015);
    // the CQ burst lights DATA as it goes out (ACK first over its lead-in when it has one)
    let l = lit.lock().unwrap().clone();
    assert!(l.contains(&(true, "DATA")), "{l:?}");
    assert!(l.iter().all(|(tx, x)| *tx && ["ACK", "DATA"].contains(x)), "{l:?}");
}

#[test]
fn missing_soundcard() {
    let r = rig();
    r.cmd("MYCALL Q0CALL");
    thread::sleep(Duration::from_millis(600));
    r.clear();
    let t0 = now();
    r.feeding.store(false, Ordering::SeqCst);
    let tm = r.wait_for("MISSING SOUNDCARD", 6.0).expect("MISSING SOUNDCARD");
    assert!(tm - t0 > 3.0 && tm - t0 < 3.6, "after {:.2} s", tm - t0);
    r.clear();
    r.cmd("CONNECT Q0CALL N1CALL");
    assert_eq!(flat(&r.writes()), vec!["OK|DISCONNECTED"]);
    r.clear();
    r.cmd("CQFRAME N0CALL 500");
    assert_eq!(flat(&r.writes()), vec!["OK|DISCONNECTED"]);
    r.feeding.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(1100));
    assert!(!r.engine.view().audio_dead);
}

#[test]
fn tcp_ports() {
    let r = rig();
    let ports = Ports { bind: "127.0.0.1".into(), cmd: 0, kiss: Some(0) };
    let (ca, da, _ka) = server::serve(&ports, r.hub.clone(), r.engine.clone(), Default::default()).unwrap();
    let mut c = TcpStream::connect(ca).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut buf = [0u8; 256];
    let n = c.read(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"BUSY OFF\r");
    c.write_all(b"VERSION\nmycall n0call\r\nBOGUS\r").unwrap();
    let mut got = Vec::new();
    while !got.ends_with(b"WRONG\r") {
        let n = c.read(&mut buf).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    assert_eq!(got, b"VERSION VerityRF HF v4.9.1\rOK\rWRONG\r");
    // the data port: delivered blocks in order
    let mut d = TcpStream::connect(da).unwrap();
    d.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    thread::sleep(Duration::from_millis(100));
    r.hub.deliver_later(b"first ".to_vec(), 0.15);
    r.hub.deliver_later(b"second".to_vec(), 0.0);
    let mut got = Vec::new();
    while got.len() < 12 {
        let n = d.read(&mut buf).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    assert_eq!(got, b"first second");
    // a second command client replaces the first
    let mut c2 = TcpStream::connect(ca).unwrap();
    c2.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let n = c2.read(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"BUSY OFF\r");
    assert_eq!(c.read(&mut buf).unwrap_or(0), 0);
}
