//! The HF engine on a dead input (no sound device): the idle monitor looks at the input once a
//! second at most and the listener's windows wait without asking the DSP to hear; once the
//! input is alive again both run as before.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::commands::CleanDrop;
use verityrf_host::engine::{Engine, EngineConfig, EngineRef, HostEngine};
use verityrf_host::hub::{Hub, HubOut};
use verityrf_host::iface::*;
use verityrf_host::stub::StubDsp;
use verityrf_host::Host;

/// The stand-in DSP, its `hear` calls counted.
struct CountingDsp {
    inner: StubDsp,
    hears: Arc<AtomicUsize>,
}

impl Dsp for CountingDsp {
    fn set_mode(&mut self, bw: u32) {
        self.inner.set_mode(bw)
    }
    fn link(&mut self, s: &LinkSetup) {
        self.inner.link(s)
    }
    fn render(&mut self, b: &BurstSpec, amp: f32) -> Rendered {
        self.inner.render(b, amp)
    }
    fn hear(&mut self, input: &Input, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        self.hears.fetch_add(1, Ordering::SeqCst);
        self.inner.hear(input, req, abort)
    }
}

/// An idle monitor that counts its looks.
struct CountingMonitor(Arc<AtomicUsize>);

impl IdleMonitor for CountingMonitor {
    fn poll(&mut self, _: &Input, _: bool, _: bool) -> Vec<MonitorEvent> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Vec::new()
    }
}

/// A listener at rest that listens in windows of 0.2 s and never hears a call.
struct WindowListener;

impl LinkMachine for WindowListener {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction> {
        match ev {
            LinkEvent::HostDrop | LinkEvent::HostAbort | LinkEvent::HostChanged { .. } => {
                vec![LinkAction::End { tell: false, busy_after: verityrf_host::iface::BusyAfter::Detector }]
            }
            _ => vec![LinkAction::Listen(HearRequest { until: now + 0.2, ..Default::default() })],
        }
    }
    fn queue(&self) -> QueueView {
        QueueView::default()
    }
    fn clean(&mut self, _: CleanDrop) {}
    fn at_rest(&self) -> bool {
        true
    }
}

struct Links;

impl LinkFactory for Links {
    fn caller(&self, _: &LinkParams, _: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(WindowListener)
    }
    fn listener(&self, _: &LinkParams, _: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(WindowListener)
    }
}

#[test]
fn hf_receive_side_idles_while_the_input_is_dead() {
    let hub = Hub::new(Host::new(), None);
    let input = Arc::new(Input::link());
    input.set_alive(false);
    let stop = Arc::new(AtomicBool::new(false));
    let feeder = {
        let (inp, stop) = (input.clone(), stop.clone());
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            for k in 1u64.. {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                sleep_until(t0 + k as f64 * 0.01);
                inp.feed(&z);
            }
        })
    };
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let (hears, polls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let engine = Engine::new(hub.clone(), input.clone(), out, EngineConfig::default(),
                             Box::new(CountingDsp { inner: StubDsp::default(), hears: hears.clone() }),
                             Box::new(CountingMonitor(polls.clone())), Box::new(Links));
    engine.start();
    {
        let mut out = HubOut(hub.clone());
        let mut e = EngineRef(engine.clone());
        for l in ["MYCALL N0CALL", "LISTEN ON"] {
            hub.host().command(l, &mut e, &mut out);
        }
    }
    thread::sleep(Duration::from_millis(2000));
    let (h, p) = (hears.load(Ordering::SeqCst), polls.load(Ordering::SeqCst));
    assert_eq!(h, 0, "the DSP asked to hear a dead input");
    assert!(p <= 3, "{p} monitor looks at a dead input in 2 s");
    input.set_alive(true);
    thread::sleep(Duration::from_millis(1000));
    let (h2, p2) = (hears.load(Ordering::SeqCst) - h, polls.load(Ordering::SeqCst) - p);
    assert!(h2 >= 2, "{h2} listening windows heard once alive");
    assert!(p2 >= 10, "{p2} monitor looks once alive");
    engine.halt();
    stop.store(true, Ordering::SeqCst);
    feeder.join().unwrap();
}
