//! The radio's gates follow the engine with no client watching the status feed: a link and the
//! transmitter keyed make the rig quiet (clients' changes refused), idle again makes it not; a
//! busy channel does not.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use verityrf_audio::hamlib::{LineState, Presets, PttBy, RigHandle, RigSettings};
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::Hub;
use verityrf_host::status;
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(3), "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_rig_is_quiet_while_the_engine_is_busy_with_no_feed_client() {
    if !verityrf_audio::hamlib_sys::available() {
        return;
    }
    let s = RigSettings { freq_offset_hz: 0.0,
        model: 1, port: String::new(), baud: 0, civaddr: String::new(), conf: vec![], ptt: PttBy::Cat,
        rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: true, set_mode: true,
        keys: false, presets: Presets::default(), split: Default::default(),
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
    let engine: Arc<dyn HostEngine> = {
        let e = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                            Box::new(StubMonitor::default()), Box::new(StubLinks));
        e.start();
        e
    };
    // the status port runs, but nobody subscribes to its feed
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    let _srv = status::serve(&opts, hub.clone(), engine).unwrap();
    until("idle at start", || !rig.is_quiet());
    hub.send1("CONNECTED N0CALL N1CALL 2300");
    until("quiet in a link", || rig.is_quiet() && rig.in_link());
    hub.send1("DISCONNECTED");
    until("idle after the link", || !rig.is_quiet());
    hub.send1("BUSY ON");
    thread::sleep(Duration::from_millis(200));
    assert!(!rig.is_quiet(), "a busy channel leaves the radio free to change");
    hub.send1("BUSY OFF");
    hub.send1("PTT ON");
    until("quiet while keyed", || rig.is_quiet());
    hub.send1("PTT OFF");
    until("idle after the key", || !rig.is_quiet());
}
