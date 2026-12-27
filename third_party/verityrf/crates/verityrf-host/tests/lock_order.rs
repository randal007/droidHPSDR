//! Commands, data and status reads from several threads at once while the engine's threads
//! (the idle monitor, the listener's host events, the busy detector) run: every thread must
//! finish. A lock taken in two orders by two threads stops both for good.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, EngineRef};
use verityrf_host::hub::{Hub, HubOut};
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;

fn engine(hub: &Arc<Hub>) -> Arc<Engine> {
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
    let e = Engine::new(hub.clone(), input, out, EngineConfig::default(),
                        Box::new(StubDsp::default()), Box::new(StubMonitor::default()),
                        Box::new(StubLinks));
    e.start();
    e
}

fn cmd(hub: &Arc<Hub>, e: &Arc<Engine>, line: &str) {
    hub.logline(">", line, now());
    let mut out = HubOut(hub.clone());
    let mut c = EngineRef(e.clone());
    hub.host().command(line, &mut c, &mut out);
}

#[test]
fn command_burst_beside_the_engine_threads() {
    let hub = Hub::new(Host::new(), None);
    let e = engine(&hub);
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicUsize::new(0));
    let mut n_threads = 0;
    // the client's start-up burst, again and again, from four threads
    for k in 0..4 {
        let (hub, e, stop, done) = (hub.clone(), e.clone(), stop.clone(), done.clone());
        n_threads += 1;
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                for l in ["MYCALL N0CALL", "BW2300", "COMPRESSION OFF", "LISTEN ON", "VERSION",
                          "CLEANTXBUFFER", "LISTEN OFF", "CHAT OFF"] {
                    cmd(&hub, &e, l);
                }
                if k == 0 {
                    thread::yield_now();
                }
            }
            done.fetch_add(1, Ordering::SeqCst);
        });
    }
    // the data port and the status port's reads
    {
        let (hub, e, stop, done) = (hub.clone(), e.clone(), stop.clone(), done.clone());
        n_threads += 1;
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                e.write(b"x");
                let _ = e.view();
                let _ = hub.status();
                e.heard_busy(true);
                e.heard_busy(false);
            }
            done.fetch_add(1, Ordering::SeqCst);
        });
    }
    thread::sleep(Duration::from_secs(4));
    stop.store(true, Ordering::SeqCst);
    let end = Instant::now() + Duration::from_secs(10);
    while done.load(Ordering::SeqCst) < n_threads && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(done.load(Ordering::SeqCst), n_threads, "threads stuck: a lock-order deadlock");
    // the engine still answers
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let (hub, e) = (hub.clone(), e.clone());
        thread::spawn(move || {
            cmd(&hub, &e, "VERSION");
            let _ = tx.send(());
        });
    }
    assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "the command port is stuck");
}
