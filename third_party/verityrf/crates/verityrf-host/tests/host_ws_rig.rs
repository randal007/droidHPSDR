//! The rig channel (0x04) of the status port's `/host` WebSocket: Hamlib's rigctld protocol on
//! the engine's rig (Hamlib's dummy rig here), `RPRT -11` with no rig, changes refused while the
//! engine is not idle but a retune between transmissions in a link, and a key released when the
//! WebSocket closes.

use std::io::BufReader;
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use verityrf_audio::hamlib::{HamlibPtt, LineState, Presets, PttBy, RigHandle, RigSettings};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::ptt::Guarded;
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::Hub;
use verityrf_host::status::{self, StatusServer};
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;
use verityrf_web::ws::{self, Message, Reader};

const RIG: u8 = 0x04;

fn server() -> (StatusServer, Arc<dyn HostEngine>, Arc<Hub>) {
    let hub = Hub::new(Host::new(), None);
    let input = Arc::new(Input::link());
    {
        let inp = input.clone();
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            let mut k = 1u64;
            loop {
                sleep_until(t0 + k as f64 * 0.01);
                inp.feed(&z);
                k += 1;
            }
        });
    }
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let engine: Arc<dyn HostEngine> = {
        let e = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                            Box::new(StubMonitor::default()), Box::new(StubLinks));
        e.start();
        e
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    (status::serve(&opts, hub.clone(), engine.clone()).unwrap(), engine, hub)
}

type Client = (TcpStream, Reader<BufReader<TcpStream>>);

fn connect(srv: &StatusServer) -> Client {
    let t = ws::Target::parse(&srv.addr().to_string()).unwrap();
    ws::connect(&t, "/host", Duration::from_secs(2)).unwrap()
}

/// Send `text` on the rig channel; the rig channel's bytes until `lines` lines came.
fn ask(c: &mut Client, text: &str, lines: usize) -> Vec<String> {
    let mut m = vec![RIG];
    m.extend_from_slice(text.as_bytes());
    ws::client_send(&mut c.0, ws::OP_BINARY, &m).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let mut got = Vec::new();
    while Instant::now() < end {
        match c.1.next() {
            Ok(Message::Binary(b)) if b.first() == Some(&RIG) => {
                got.extend_from_slice(&b[1..]);
                if got.iter().filter(|&&b| b == b'\n').count() >= lines {
                    return String::from_utf8(got).unwrap().lines().map(str::to_string).collect();
                }
            }
            Ok(Message::Close(code)) => panic!("closed ({code:?})"),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => panic!("{e}"),
        }
    }
    panic!("no {lines} lines on the rig channel (got {:?})", String::from_utf8_lossy(&got));
}

#[test]
fn rigctld_over_the_host_websocket() {
    if !verityrf_audio::hamlib_sys::available() {
        return;
    }
    let (srv, _engine, hub) = server();

    // no rig under Hamlib control
    let mut c = connect(&srv);
    assert_eq!(ask(&mut c, "f\n\\dump_state\n", 2), vec!["RPRT -11", "RPRT -11"]);
    drop(c);

    let s = RigSettings { freq_offset_hz: 0.0,
        model: 1, port: String::new(), baud: 0, civaddr: String::new(), conf: vec![], ptt: PttBy::Cat,
        rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: false,
        set_mode: false, keys: true, presets: Presets::default(), split: Default::default(),
    };
    let rig = RigHandle::open(s, Duration::from_secs(10)).unwrap();
    rig.make_current();
    let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 5.0, None);
    verityrf_audio::ptt::set_rig_guard(Some(&g.handle()));

    let mut c = connect(&srv);
    let f: f64 = ask(&mut c, "f\n", 1)[0].parse().unwrap();
    assert!(f > 0.0, "{f}");
    assert_eq!(ask(&mut c, "F 14105000\n", 1), vec!["RPRT 0"]);
    // one command split over two messages, two on one line, the extended answer
    let mut m = vec![RIG];
    m.extend_from_slice(b"+");
    ws::client_send(&mut c.0, ws::OP_BINARY, &m).unwrap();
    assert_eq!(ask(&mut c, "f\nl RFPOWER u NB\n", 5)[..3], ["get_freq:", "Frequency: 14105000", "RPRT 0"]);
    // Hamlib's own \dump_state, one message
    let ds = ask(&mut c, "\\chk_vfo\n\\dump_state\n", 4);
    assert_eq!(ds[..4], ["0", "1", "1", "0"]);
    assert_eq!(ds.last().map(String::as_str), Some("done"), "{ds:?}");

    // the channel busy: changes made
    hub.send1("BUSY ON");
    assert_eq!(ask(&mut c, "F 7074000\nf\nF 14105000\n", 3), vec!["RPRT 0", "7074000", "RPRT 0"]);
    hub.send1("BUSY OFF");
    // in a link, between transmissions: the rig channel retunes; other changes refused
    hub.send1("CONNECTED N0CALL N1CALL 2300");
    assert_eq!(ask(&mut c, "F 7074000\nL RFPOWER 0.2\nG TUNE\nf\n", 4), vec!["RPRT 0", "RPRT -9", "RPRT -9", "7074000"]);
    hub.send1("DISCONNECTED");
    assert_eq!(ask(&mut c, "F 14105000\n", 1), vec!["RPRT 0"]);

    // a key, released when the WebSocket closes
    assert_eq!(ask(&mut c, "T 1\nt\n", 2), vec!["RPRT 0", "1"]);
    assert!(g.keyed());
    drop(c);
    let t = Instant::now();
    while g.keyed() && t.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!g.keyed() && !rig.state().keyed, "released when the WebSocket closed");

    // the guard gone (an engine restart): T answers RPRT -11, the rest is served
    drop(g);
    let mut c = connect(&srv);
    assert_eq!(ask(&mut c, "T 1\nf\nq\n", 3), vec!["RPRT -11", "14105000", "RPRT 0"]);
    // a new session after q
    assert_eq!(ask(&mut c, "f\n", 1), vec!["14105000"]);
}
