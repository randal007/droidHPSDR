//! Two VerityRF engines (the real modem) linked through two simulated (tr)uSDX radios
//! (`verityrf_audio::trusdx::sim`): each engine's audio and PTT go over its radio's serial
//! port as 8-bit samples and CAT, each radio's transmission is the other's receive audio. A
//! client on each side's TCP ports: a 2300 Hz connect, data one way, a disconnect.
//!
//! Real time (about 30 s); run in release:
//! `cargo test --release -p verityrf-host --test trusdx_link -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use verityrf_audio::ptt::Guarded;
use verityrf_audio::trusdx::sim::{Radio, SimConfig};
use verityrf_audio::trusdx::{Options, Trusdx};
use verityrf_audio::{Input, Output};
use verityrf_host::engine::{Engine, EngineConfig};
use verityrf_host::hub::Hub;
use verityrf_host::modem_dsp::{ModemDsp, ModemMonitor};
use verityrf_host::runner::RealLinks;
use verityrf_host::server::{self, Ports};
use verityrf_host::Host;
use verityrf_modem::rx::FrameRx;

struct Station {
    _dev: Option<Trusdx>,
    cmd: TcpStream,
    data: TcpStream,
    lines: String,
}

fn station(radio: &Radio, call: &str) -> Station {
    let input = Arc::new(Input::link());
    let (rd, wr) = radio.wires();
    let dev = Trusdx::with_wires("sim", rd, wr, Options::default(), input.clone()).unwrap();
    let ptt = Guarded::new(Box::new(dev.ptt(0.05, 0.02)), 30.0, None);
    let out = Arc::new(Output::new(dev.shared.clone(), Some(Box::new(ptt))));
    engine_station(input, out, Some(dev), call)
}

fn engine_station(input: Arc<Input>, out: Arc<Output>, dev: Option<Trusdx>, call: &str) -> Station {
    let mut host = Host::new();
    host.mycalls = vec![call.to_string()];
    let hub = Hub::new(host, None);
    let mut frx = FrameRx::new(500, 8, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    frx.monitor = true;
    let cfg = EngineConfig { turnaround: Some(0.115), ..EngineConfig::default() };
    let engine = Engine::new(hub.clone(), input, out, cfg, Box::new(ModemDsp::default()),
                             Box::new(ModemMonitor::new(frx, false, vara_dsp::table_set::TableSet::Pre2027)), Box::new(RealLinks));
    engine.start();
    let ports = Ports { bind: "127.0.0.1".into(), cmd: 0, kiss: None };
    let (ca, da, _) = server::serve(&ports, hub, engine, Default::default()).unwrap();
    let cmd = TcpStream::connect(ca).unwrap();
    cmd.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let data = TcpStream::connect(da).unwrap();
    data.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    Station { _dev: dev, cmd, data, lines: String::new() }
}

impl Station {
    fn send(&mut self, line: &str) {
        self.cmd.write_all(format!("{line}\r").as_bytes()).unwrap();
    }
    fn poll(&mut self) {
        let mut buf = [0u8; 1024];
        if let Ok(n) = self.cmd.read(&mut buf) {
            self.lines.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    }
    fn has(&self, prefix: &str) -> bool {
        self.lines.split('\r').any(|l| l.starts_with(prefix))
    }
}

fn wait(a: &mut Station, b: &mut Station, until: impl Fn(&Station, &Station) -> bool, secs: f64, what: &str) {
    let t = Instant::now();
    while !until(a, b) {
        assert!(t.elapsed().as_secs_f64() < secs, "{what}: A {:?} B {:?}", a.lines, b.lines);
        a.poll();
        b.poll();
    }
}

/// Two stations whose outputs feed each other's inputs directly (48 kHz float, a little noise).
fn direct_pair() -> (Station, Station) {
    use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
    let ia = Arc::new(Input::link());
    let ib = Arc::new(Input::link());
    let mut outs = Vec::new();
    for (to, seed) in [(ib.clone(), 1u64), (ia.clone(), 2u64)] {
        let sh = OutputShared::new(0.04, CHUNK, None);
        let mut s = seed;
        spawn_clock_writer(sh.clone(), Some(Box::new(move |x: &[f32]| {
            let y: Vec<f32> = x.iter().map(|&v| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                v + ((s >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.007
            }).collect();
            to.feed(&y);
        })));
        assert!(sh.wait_started(2.0));
        outs.push(Arc::new(Output::new(sh, None)));
    }
    let ob = outs.pop().unwrap();
    let oa = outs.pop().unwrap();
    (engine_station(ia, oa, None, "N0CALL"), engine_station(ib, ob, None, "N1CALL"))
}

#[test]
#[ignore = "real time, ~30 s; run in release with --ignored"]
fn link_through_two_simulated_radios() {
    let (ra, rb) = Radio::pair(SimConfig { noise: 0.002, rx_ppm: 120.0, ..SimConfig::default() });
    let (mut a, mut b) = (station(&ra, "N0CALL"), station(&rb, "N1CALL"));
    link(&mut a, &mut b);
    // the radios were keyed by CAT and are unkeyed now
    for r in [&ra, &rb] {
        let c = r.commands();
        assert!(c.iter().filter(|x| *x == "TX0").count() >= 2, "{c:?}");
        assert!(!r.keyed());
    }
}

#[test]
#[ignore = "real time, ~30 s; run in release with --ignored"]
fn link_direct_for_comparison() {
    let (mut a, mut b) = direct_pair();
    link(&mut a, &mut b);
}

fn link(a: &mut Station, b: &mut Station) {
    let (a, b) = (a, b);
    // let both radios stream and the receivers settle
    std::thread::sleep(Duration::from_secs(2));
    b.send("MYCALL N1CALL");
    b.send("LISTEN ON");
    a.send("MYCALL N0CALL");
    a.send("BW2300");
    std::thread::sleep(Duration::from_millis(300));
    a.send("CONNECT N0CALL N1CALL");
    let t0 = Instant::now();
    wait(a, b, |a, b| a.has("CONNECTED") && b.has("CONNECTED"), 40.0, "connect");
    let t_conn = t0.elapsed().as_secs_f64();
    let text: Vec<u8> = (0..2000).map(|i| b"the quick brown fox jumps over the lazy dog 0123456789\n"[i % 55]).collect();
    a.data.write_all(&text).unwrap();
    let mut got = Vec::new();
    let t = Instant::now();
    let mut buf = [0u8; 4096];
    while got.len() < text.len() {
        assert!(t.elapsed().as_secs() < 60, "data: {} of {} bytes; A {:?} B {:?}", got.len(), text.len(), a.lines, b.lines);
        if let Ok(n) = b.data.read(&mut buf) {
            got.extend_from_slice(&buf[..n]);
        }
        a.poll();
        b.poll();
    }
    assert_eq!(got, text);
    let t_data = t0.elapsed().as_secs_f64() - t_conn;
    a.send("DISCONNECT");
    wait(a, b, |a, b| a.has("DISCONNECTED") && b.has("DISCONNECTED"), 30.0, "disconnect");
    eprintln!("connected in {t_conn:.1} s, {} bytes in {t_data:.1} s, disconnected after {:.1} s",
              text.len(), t0.elapsed().as_secs_f64() - t_conn - t_data);
    eprintln!("A: {:?}\nB: {:?}", a.lines, b.lines);
}
