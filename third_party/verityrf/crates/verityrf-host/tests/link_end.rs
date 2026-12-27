//! A link always ends. The HF listener machine on a simulated clock and a scripted air: a
//! linked listener whose caller has gone and only calls anew (connect requests) times out;
//! ABORT on a link sends the disconnect burst (with its CW ID) and ends the link at once; a
//! listener whose sound card went and came back while it waited answers and links the next call.
//! The engine on stand-in
//! machines: a listener waiting for a call is made anew when CHAT, BW or COMPRESSION change, and
//! is told when its sound card goes and comes back; a
//! link whose machine does not end it is ended by the engine after ABORT, after DISCONNECT with
//! the other station silent, and when the other station is not heard for its link guard; a link
//! machine that fails ends its link and the engine goes on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::commands::CleanDrop;
use verityrf_host::engine::{Engine, EngineConfig, EngineRef, ABORT_GRACE};
use verityrf_host::hub::{Hub, HubOut};
use verityrf_host::iface::*;
use verityrf_host::protocol::LISTENER_TURNAROUND;
use verityrf_host::runner::{Listener, LINK_TIMEOUT};
use verityrf_host::stub::{StubDsp, StubListener, StubMonitor};
use verityrf_host::Host;
use verityrf_modem::frames::session_header;
use verityrf_modem::listen_sm::RxFrame;
use verityrf_modem::rules::Compression;

const RATE: f64 = 48000.0;

struct Clock;

impl StreamClock for Clock {
    fn time_of(&self, n: i64) -> f64 {
        n as f64 / RATE
    }
    fn sample_at(&self, t: f64) -> i64 {
        (t * RATE) as i64
    }
}

fn sm(t: f64) -> i64 {
    (t * RATE) as i64
}

fn params() -> LinkParams {
    LinkParams {
        mycalls: vec!["N1CALL".into()],
        src: "N1CALL".into(),
        dst: String::new(),
        bw: 2300,
        compression: Compression::Text,
        cwid: false,
        two_rounds: false,
        cw_id_any: false,
        chat: false,
        tries: 15,
        request_extra: 0.0,
        turnaround: LISTENER_TURNAROUND,
        steer: None,
    }
}

#[derive(Default)]
struct Log {
    /// (start, end, what) of each transmission.
    tx: Vec<(f64, f64, String)>,
    lines: Vec<(f64, String)>,
    /// When the machine ended and whether it told the host (DISCONNECTED).
    end: Option<(f64, bool)>,
}

/// Run `m` from t = 0 until it ends or `limit`; host events `(time, event)` go in when due.
fn run(mut m: Box<dyn LinkMachine>, air: &mut dyn FnMut(f64, &HearRequest) -> Option<(Heard, f64)>,
       mut host: Vec<(f64, LinkEvent)>, limit: f64) -> Log {
    let mut log = Log::default();
    let mut t = 0.0;
    let mut ev = LinkEvent::Start;
    while t < limit {
        let mut acts = Vec::new();
        while let Some(i) = host.iter().position(|(at, _)| *at <= t) {
            let (_, h) = host.remove(i);
            acts.extend(m.on_event(h, t));
        }
        acts.extend(m.on_event(ev, t));
        let mut next = None;
        for a in acts {
            match a {
                LinkAction::Lines(l) => log.lines.extend(l.into_iter().map(|x| (t, x))),
                LinkAction::Pending { lines, .. } => log.lines.extend(lines.into_iter().map(|x| (t, x))),
                LinkAction::End { tell, .. } => {
                    log.end = Some((t, tell));
                    return log;
                }
                LinkAction::Transmit { burst, after_end, .. } => {
                    let start = after_end.map_or(t, |e| e.max(t)) + 0.05;
                    let (what, len) = match &burst {
                        BurstSpec::Control { name } => (name.clone(), 0.73),
                        BurstSpec::Frame { level, .. } => (format!("frame L{level}"), 3.0),
                        other => (format!("{other:?}"), 1.0),
                    };
                    log.tx.push((start, start + len, what));
                    t = start + len;
                    next = Some(LinkEvent::Sent { start, end: t });
                }
                LinkAction::Listen(req) => {
                    let h_due = host.iter().map(|(at, _)| *at).fold(f64::INFINITY, f64::min);
                    match air(t, &req) {
                        Some((h, at)) if at < h_due => {
                            t = at;
                            next = Some(LinkEvent::Heard(Some(h)));
                        }
                        _ => {
                            t = req.until.max(t + 0.01).min(h_due.max(t + 0.01));
                            next = Some(LinkEvent::Heard(None));
                        }
                    }
                }
                LinkAction::Wait { until } => {
                    t = until.max(t);
                    next = Some(LinkEvent::Waited);
                }
                LinkAction::Ask(q) => {
                    next = Some(LinkEvent::Answer(match q {
                        DspQuery::RequestReading { .. } => DspAnswer::Reading(Some(20.0)),
                        DspQuery::LastLoud { a, .. } => DspAnswer::Sample(a),
                        DspQuery::LoudFrac { .. } => DspAnswer::Frac(0.0),
                        DspQuery::QuietFrom { from } => DspAnswer::Sample(from),
                        DspQuery::NameSpan { .. } => DspAnswer::Named(None),
                    }));
                }
                _ => {}
            }
        }
        ev = next.expect("the machine asked for nothing");
    }
    log
}

fn request(at: f64) -> (Heard, f64) {
    let (b0, b1) = (sm(at), sm(at + 1.75));
    (Heard::Control { name: "request".parse().unwrap(), start: b0, end: b1, score: 1.0, blind: false, reading: None },
     at + 1.85)
}

/// A caller that calls at 1 s, sends its handshake frame after the listener's answer, and is
/// then heard no more; from `again` on it (or another station) calls the listener anew every
/// 3.4 s.
fn gone_caller(again: f64) -> impl FnMut(f64, &HearRequest) -> Option<(Heard, f64)> {
    let mut answered = false;
    let mut handshake = false;
    move |t, req| {
        let since = req.since.unwrap_or(sm(t)) as f64 / RATE;
        let mut calls = vec![1.0];
        let mut c = again;
        while c < 1000.0 {
            calls.push(c);
            c += 3.4;
        }
        let first = !answered;
        if let Some(&c) = calls.iter().find(|&&c| c >= since - 0.01 && c < req.until && (c > 2.0 || first)) {
            answered = true;
            return Some(request(c));
        }
        if answered && !handshake && req.frames {
            if let Some(after) = req.after {
                handshake = true;
                let b0 = after + sm(0.3);
                let b1 = b0 + sm(4.4);
                let f = RxFrame { level: 4, crc_ok: true, partial: true,
                                  payload: session_header("N0CALL", false, Compression::Text).unwrap().to_vec(),
                                  data: vec![], extra: Some(4), compressed: false };
                return Some((Heard::Frame { frame: Some(f), b0, b1, onset: Some(b0), snr: Some(12.0), tried: vec![4],
                                            short: None, pair: None },
                             b1 as f64 / RATE + 0.1));
            }
        }
        None
    }
}

fn linked_at(log: &Log) -> f64 {
    log.lines.iter().find(|(_, l)| l.starts_with("CONNECTED ")).map(|x| x.0)
        .unwrap_or_else(|| panic!("never linked: {:?} {:?}", log.lines, log.tx))
}

#[test]
fn linked_listener_times_out_while_called_anew() {
    let log = run(Listener::machine(params(), Arc::new(Clock)), &mut gone_caller(20.0), vec![], 400.0);
    let t_link = linked_at(&log);
    let (end, tell) = log.end.expect("the link never timed out: new connect requests kept it up");
    assert!(tell, "the link ended without DISCONNECTED");
    assert!(end < t_link + LINK_TIMEOUT + 5.0, "ended {end:.1} s, linked at {t_link:.1} s");
}

#[test]
fn abort_on_a_link_sends_the_disconnect_burst() {
    let log = run(Listener::machine(params(), Arc::new(Clock)), &mut gone_caller(1000.0),
                  vec![(15.0, LinkEvent::HostAbort)], 400.0);
    let t_link = linked_at(&log);
    assert!(t_link < 15.0);
    let (end, tell) = log.end.expect("ABORT did not end the link");
    assert!(tell, "the link ended without DISCONNECTED");
    let after: Vec<_> = log.tx.iter().filter(|x| x.0 >= 15.0).collect();
    assert_eq!(after.len(), 1, "after ABORT: {after:?}");
    // a US-format call ends its link with message 3 and its CW ID in the same transmission
    assert!(after[0].2.starts_with("Concat([Control { name: \"listener f0 m3\" }, CwId"), "{}", after[0].2);
    assert!(after[0].0 < 15.0 + 1.0, "disconnect burst {:.1} s", after[0].0);
    assert!(end <= after[0].1 + 0.1, "ended {end:.1} s, the burst ended {:.1} s", after[0].1);
}

/// The sound card goes at 0.2 s and, with `back`, comes back at 0.5 s, while the listener waits;
/// the caller calls at 1 s.
fn call_after_audio_loss(chat: bool, back: bool) -> Log {
    let mut host = vec![(0.2, LinkEvent::AudioGone)];
    if back {
        host.push((0.5, LinkEvent::AudioBack));
    }
    let p = LinkParams { chat, ..params() };
    run(Listener::machine(p, Arc::new(Clock)), &mut gone_caller(1000.0), host, 30.0)
}

#[test]
fn listener_links_after_its_sound_card_came_back() {
    for chat in [false, true] {
        let log = call_after_audio_loss(chat, true);
        let t_link = linked_at(&log);
        assert!(t_link < 10.0, "chat {chat}: linked at {t_link:.1} s");
        assert!(log.end.is_none(), "chat {chat}: the link ended at {:?}: {:?}", log.end, log.lines);
    }
}

#[test]
fn listener_drops_a_call_answered_with_its_sound_card_gone() {
    let log = call_after_audio_loss(false, false);
    assert_eq!(log.tx.len(), 1, "{:?}", log.tx);
    let (end, tell) = log.end.expect("the setup went on with the sound card gone");
    assert!(tell, "ended without DISCONNECTED");
    assert!(end <= log.tx[0].1 + 0.1, "ended {end:.1} s, the answer ended {:.1} s", log.tx[0].1);
    assert!(!log.lines.iter().any(|(_, l)| l.starts_with("CONNECTED ")), "{:?}", log.lines);
}

// --- the engine -------------------------------------------------------------------------------

/// What a stand-in listener machine does once made.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Waits for a call, as `StubListener`.
    Rest,
    /// Links at once and never ends the link itself.
    Hold,
    /// Links at once and fails at its next event.
    Fail,
    /// Waits for a call and keeps the host events it is given.
    Watch,
}

struct HeldLink {
    kind: Kind,
    started: bool,
}

impl LinkMachine for HeldLink {
    fn on_event(&mut self, _: LinkEvent, now: f64) -> Vec<LinkAction> {
        if !self.started {
            self.started = true;
            return vec![LinkAction::Linked, LinkAction::Lines(vec!["CONNECTED N0CALL Q0CALL 2300".into()]),
                        LinkAction::Wait { until: now + 0.3 }];
        }
        if self.kind == Kind::Fail {
            panic!("a link machine fails");
        }
        vec![LinkAction::Wait { until: now + 0.3 }]
    }
    fn queue(&self) -> QueueView {
        QueueView { listener_link: true, ..Default::default() }
    }
    fn clean(&mut self, _: CleanDrop) {}
    fn at_rest(&self) -> bool {
        false
    }
}

/// A listener waiting for a call that keeps the host events it is given.
struct Watcher {
    events: Arc<Mutex<Vec<LinkEvent>>>,
}

impl LinkMachine for Watcher {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction> {
        if !matches!(ev, LinkEvent::Start | LinkEvent::Waited) {
            self.events.lock().unwrap().push(ev);
        }
        vec![LinkAction::Wait { until: now + 0.3 }]
    }
    fn queue(&self) -> QueueView {
        QueueView::default()
    }
    fn clean(&mut self, _: CleanDrop) {}
    fn at_rest(&self) -> bool {
        true
    }
}

/// Listener machines of the kinds given in turn (then resting ones), their parameters kept.
struct Links {
    made: Arc<Mutex<Vec<LinkParams>>>,
    kinds: Mutex<Vec<Kind>>,
    events: Arc<Mutex<Vec<LinkEvent>>>,
}

impl LinkFactory for Links {
    fn caller(&self, p: &LinkParams, c: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        verityrf_host::stub::StubLinks.caller(p, c)
    }
    fn listener(&self, p: &LinkParams, _: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        self.made.lock().unwrap().push(p.clone());
        let mut k = self.kinds.lock().unwrap();
        let kind = if k.is_empty() { Kind::Rest } else { k.remove(0) };
        match kind {
            Kind::Rest => Box::new(StubListener),
            Kind::Watch => Box::new(Watcher { events: self.events.clone() }),
            _ => Box::new(HeldLink { kind, started: false }),
        }
    }
}

struct Rig {
    hub: Arc<Hub>,
    engine: Arc<Engine>,
    made: Arc<Mutex<Vec<LinkParams>>>,
    events: Arc<Mutex<Vec<LinkEvent>>>,
    /// The input is fed (else it stalls, as a lost sound card's does).
    feeding: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        verityrf_host::engine::HostEngine::halt(&*self.engine);
    }
}

fn rig(kinds: Vec<Kind>, cfg: EngineConfig) -> Rig {
    let hub = Hub::new(Host::new(), None);
    *hub.capture.lock().unwrap() = Some(Vec::new());
    let input = Arc::new(Input::link());
    let feeding = Arc::new(AtomicBool::new(true));
    let running = Arc::new(AtomicBool::new(true));
    {
        let (inp, f, run) = (input.clone(), feeding.clone(), running.clone());
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            for k in 1u64.. {
                sleep_until(t0 + k as f64 * 0.01);
                if !run.load(Ordering::SeqCst) {
                    break;
                }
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
    let made = Arc::new(Mutex::new(Vec::new()));
    let events = Arc::new(Mutex::new(Vec::new()));
    let links = Links { made: made.clone(), kinds: Mutex::new(kinds), events: events.clone() };
    let engine = Engine::new(hub.clone(), input, out, cfg, Box::new(StubDsp::default()),
                             Box::new(StubMonitor::default()), Box::new(links));
    engine.start();
    Rig { hub, engine, made, events, feeding, running }
}

impl Rig {
    fn cmd(&self, line: &str) -> Vec<String> {
        let before = self.writes().len();
        let mut out = HubOut(self.hub.clone());
        let mut e = EngineRef(self.engine.clone());
        self.hub.host().command(line, &mut e, &mut out);
        self.writes()[before..].iter().flatten().cloned().collect()
    }
    fn writes(&self) -> Vec<Vec<String>> {
        self.hub.capture.lock().unwrap().clone().unwrap().into_iter().map(|w| w.1).collect()
    }
    fn wait_for(&self, line: &str, timeout: f64) -> Option<f64> {
        let t0 = now();
        while now() - t0 < timeout {
            if self.writes().iter().flatten().any(|l| l == line) {
                return Some(now() - t0);
            }
            thread::sleep(Duration::from_millis(20));
        }
        None
    }
    fn made(&self) -> Vec<LinkParams> {
        self.made.lock().unwrap().clone()
    }
    fn wait_made(&self, timeout: f64, f: impl Fn(&LinkParams) -> bool) -> bool {
        let t0 = now();
        while now() - t0 < timeout {
            if self.made().last().is_some_and(&f) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }
    fn linked(&self) -> bool {
        self.engine.view().linked
    }
}

#[test]
fn waiting_listener_takes_new_settings() {
    let r = rig(vec![], EngineConfig::default());
    r.cmd("MYCALL Q0CALL");
    r.cmd("LISTEN ON");
    assert!(r.wait_made(3.0, |p| !p.chat), "no listener");
    // as a client sets up a chat link right after a DISCONNECTED: the listener already waits
    assert_eq!(r.cmd("CHAT ON"), vec!["OK"]);
    assert!(r.wait_made(2.0, |p| p.chat), "the waiting listener kept CHAT OFF");
    assert_eq!(r.cmd("BW500"), vec!["OK"]);
    assert!(r.wait_made(2.0, |p| p.bw == 500 && p.chat), "the waiting listener kept its bandwidth");
    assert_eq!(r.cmd("COMPRESSION OFF"), vec!["OK"]);
    assert!(r.wait_made(2.0, |p| p.compression == Compression::Off), "the waiting listener kept its compression");
    // nothing changed: no new listener
    thread::sleep(Duration::from_millis(500));
    let n = r.made().len();
    thread::sleep(Duration::from_millis(1000));
    assert_eq!(r.made().len(), n);
}

#[test]
fn abort_ends_a_link_its_machine_holds() {
    let r = rig(vec![Kind::Hold], EngineConfig::default());
    r.cmd("MYCALL Q0CALL");
    r.cmd("LISTEN ON");
    r.wait_for("CONNECTED N0CALL Q0CALL 2300", 3.0).expect("no link");
    assert!(r.linked());
    // a CHAT OFF on a link is refused
    assert_eq!(r.cmd("CHAT OFF"), vec!["WRONG"]);
    assert_eq!(r.cmd("ABORT"), vec!["OK"]);
    let t = r.wait_for("DISCONNECTED", ABORT_GRACE + 3.0).expect("ABORT never ended the link");
    assert!(t > ABORT_GRACE - 1.0, "ended {t:.1} s after ABORT");
    thread::sleep(Duration::from_millis(300));
    assert!(!r.linked());
    // the engine waits for calls again
    assert!(r.wait_made(3.0, |_| true) && r.made().len() >= 2, "no listener after the link");
    assert_eq!(r.cmd("CHAT OFF"), vec!["OK"]);
}

#[test]
fn disconnect_ends_a_link_with_the_other_station_silent() {
    let cfg = EngineConfig { link_guard: 1000.0, ..EngineConfig::default() };
    let r = rig(vec![Kind::Hold], cfg);
    r.cmd("MYCALL Q0CALL");
    r.cmd("LISTEN ON");
    r.wait_for("CONNECTED N0CALL Q0CALL 2300", 3.0).expect("no link");
    assert_eq!(r.cmd("DISCONNECT"), vec!["OK"]);
    let t = r.wait_for("DISCONNECTED", 40.0).expect("DISCONNECT never ended the link");
    assert!(t > 25.0, "ended {t:.1} s after DISCONNECT");
    thread::sleep(Duration::from_millis(300));
    assert!(!r.linked());
}

#[test]
fn engine_link_guard_ends_a_silent_link() {
    let cfg = EngineConfig { link_guard: 3.0, ..EngineConfig::default() };
    let r = rig(vec![Kind::Hold], cfg);
    r.cmd("MYCALL Q0CALL");
    r.cmd("LISTEN ON");
    r.wait_for("CONNECTED N0CALL Q0CALL 2300", 3.0).expect("no link");
    let t = r.wait_for("DISCONNECTED", 8.0).expect("the silent link was never ended");
    assert!(t > 2.0, "ended {t:.1} s after the link");
    thread::sleep(Duration::from_millis(300));
    assert!(!r.linked());
}

#[test]
fn failed_link_machine_ends_its_link() {
    let r = rig(vec![Kind::Fail], EngineConfig::default());
    r.cmd("MYCALL Q0CALL");
    r.cmd("LISTEN ON");
    r.wait_for("CONNECTED N0CALL Q0CALL 2300", 3.0).expect("no link");
    r.wait_for("DISCONNECTED", 3.0).expect("the failed machine's link never ended");
    thread::sleep(Duration::from_millis(300));
    assert!(!r.linked());
    // the engine goes on: a new listener, and the host's commands act again
    assert!(r.wait_made(3.0, |_| true) && r.made().len() >= 2, "no listener after the failure");
    assert_eq!(r.cmd("CHAT ON"), vec!["OK"]);
    assert!(r.wait_made(2.0, |p| p.chat));
}

#[test]
fn waiting_listener_told_when_its_sound_card_comes_back() {
    let r = rig(vec![Kind::Watch], EngineConfig::default());
    r.cmd("MYCALL N1CALL");
    r.cmd("LISTEN ON");
    assert!(r.wait_made(3.0, |_| true), "no listener");
    r.feeding.store(false, Ordering::SeqCst);
    r.wait_for("MISSING SOUNDCARD", 6.0).expect("MISSING SOUNDCARD");
    r.feeding.store(true, Ordering::SeqCst);
    let t0 = now();
    while now() - t0 < 3.0 && !r.events.lock().unwrap().contains(&LinkEvent::AudioBack) {
        thread::sleep(Duration::from_millis(20));
    }
    let ev = r.events.lock().unwrap().clone();
    assert_eq!(ev, vec![LinkEvent::AudioGone, LinkEvent::AudioBack]);
    // the same listener waits on: not made anew
    assert_eq!(r.made().len(), 1);
    assert!(!r.engine.view().audio_dead);
}
