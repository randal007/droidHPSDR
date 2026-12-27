//! Link setup that never completes: the HF link machines driven on a simulated clock with a
//! scripted air. A listener that answers a call the caller never hears returns to waiting for
//! a call in bounded time, whatever its own receiver offers it after each of its transmissions;
//! ABORT and DISCONNECT end the setup at once; an unanswered caller gives up after its retries
//! and ABORT ends its call at once. A repeated request is answered until the handshake, and
//! not after it.

use std::sync::Arc;

use verityrf_host::iface::*;
use verityrf_host::protocol::LISTENER_TURNAROUND;
use verityrf_host::runner::{Caller, Listener};
use verityrf_modem::listen_sm::RxFrame;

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

fn params(tries: u32) -> LinkParams {
    LinkParams {
        mycalls: vec!["N1CALL".into()],
        src: "N0CALL".into(),
        dst: "N1CALL".into(),
        bw: 500,
        compression: Compression::Text,
        cwid: false,
        two_rounds: false,
        cw_id_any: false,
        chat: false,
        tries,
        request_extra: 0.0,
        turnaround: LISTENER_TURNAROUND,
        steer: None,
    }
}

/// What the air gives a listening window: the burst heard and the time it is reported, or
/// None (nothing by the window's end).
type Air<'a> = dyn FnMut(f64, &HearRequest) -> Option<(Heard, f64)> + 'a;

#[derive(Default)]
struct Log {
    /// (start, end, what) of each transmission.
    tx: Vec<(f64, f64, String)>,
    /// (time, line) of each host line.
    lines: Vec<(f64, String)>,
    /// When the machine ended.
    end: Option<f64>,
}

/// Run `m` from t = 0 until it ends or `limit`; host events `(time, event)` go in when due.
fn run(m: Box<dyn LinkMachine>, air: &mut Air, host: Vec<(f64, LinkEvent)>, limit: f64) -> Log {
    run_from(0.0, m, air, host, limit)
}

fn run_from(t0: f64, m: Box<dyn LinkMachine>, air: &mut Air, host: Vec<(f64, LinkEvent)>, limit: f64) -> Log {
    run_with(t0, m, air, host, limit, &mut |burst| match burst {
        BurstSpec::Control { name } => (name.clone(), 0.73),
        BurstSpec::Frame { level, .. } => (format!("frame L{level}"), 3.0),
        other => (format!("{other:?}"), 1.0),
    })
}

/// `run_from`, each transmission named and timed by `len`: (what, length in s).
fn run_with(t0: f64, mut m: Box<dyn LinkMachine>, air: &mut Air, mut host: Vec<(f64, LinkEvent)>, limit: f64,
            len: &mut dyn FnMut(&BurstSpec) -> (String, f64)) -> Log {
    let mut log = Log::default();
    let mut t = t0;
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
                LinkAction::End { .. } => {
                    log.end = Some(t);
                    return log;
                }
                LinkAction::Transmit { burst, after_end, .. } => {
                    let start = after_end.map_or(t, |e| e.max(t)) + 0.05;
                    let (what, len) = len(&burst);
                    log.tx.push((start, start + len, what));
                    t = start + len;
                    next = Some(LinkEvent::Sent { start, end: t });
                }
                LinkAction::Listen(req) => {
                    // a host event due inside the window ends it there with nothing heard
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

/// The caller's requests at `calls` (start times); after each of the listener's transmissions
/// its own receiver offers a burst that fails to decode at the level asked for (a radio's
/// switch back to receive), the frame's length later.
fn deaf_caller<'a>(calls: &'a [f64]) -> impl FnMut(f64, &HearRequest) -> Option<(Heard, f64)> + 'a {
    move |t, req| {
        let since = req.since.unwrap_or(sm(t)) as f64 / RATE;
        if let Some(&c) = calls.iter().find(|&&c| c >= since - 0.01 && c < req.until) {
            return Some(request(c));
        }
        if req.frames {
            if let Some(after) = req.after {
                let b0 = after + sm(0.1);
                let level = req.levels.first().copied().unwrap_or(4);
                let f = RxFrame { level, crc_ok: false, partial: false, payload: vec![], data: vec![], extra: None,
                                  compressed: false };
                let b1 = b0 + sm(4.5);
                return Some((Heard::Frame { frame: Some(f), b0, b1, onset: Some(b0), snr: None, tried: vec![level],
                                            short: None, pair: None },
                             b1 as f64 / RATE + 0.3));
            }
        }
        None
    }
}

fn listener(tries: u32) -> Box<dyn LinkMachine> {
    Listener::machine(params(tries), Arc::new(Clock))
}

fn has(log: &Log, line: &str) -> bool {
    log.lines.iter().any(|(_, l)| l == line)
}

#[test]
fn unheard_answer_one_request() {
    let calls = [1.0];
    let log = run(listener(15), &mut deaf_caller(&calls), vec![], 600.0);
    let end = log.end.expect("the listener never gave the setup up");
    assert!(has(&log, "PENDING") && has(&log, "CANCELPENDING"), "{:?}", log.lines);
    assert!(!has(&log, "DISCONNECTED"));
    let last = log.tx.last().unwrap().1;
    assert!(end < 2.85 + 20.0 && last < 2.85 + 20.0, "ended {end:.1} s, last burst {last:.1} s: {:?}", log.tx);
}

#[test]
fn unheard_answers_while_called() {
    // the caller's requests heard now and then, then it stops calling; a listener that gives a
    // setup up is followed by a new one, as the engine does
    let calls = [1.0, 15.0, 29.0, 43.0];
    let mut air = deaf_caller(&calls);
    let (mut t, mut tx, mut cancels) = (0.0, Vec::new(), 0);
    loop {
        let log = run_from(t, listener(15), &mut air, vec![], 600.0);
        tx.extend(log.tx.iter().cloned());
        cancels += log.lines.iter().filter(|(_, l)| l == "CANCELPENDING").count();
        match log.end {
            Some(e) => t = e,
            None => break,
        }
    }
    let last = tx.last().unwrap().1;
    assert!(last < 44.85 + 20.0, "last burst {last:.1} s: {tx:?}");
    // every request heard was answered
    assert_eq!(tx.iter().filter(|(_, _, w)| w == "response").count(), calls.len(), "{tx:?}");
    assert_eq!(cancels, calls.len());
}

#[test]
fn answers_bounded_by_retries() {
    // after the repeat request the caller's polls keep coming: each one is answered, at most
    // `tries` answers after the request
    let calls = [1.0];
    let mut deaf = deaf_caller(&calls);
    let mut polls = 0;
    let mut air = |t: f64, req: &HearRequest| {
        let got = deaf(t, req);
        match got {
            Some((Heard::Frame { .. }, _)) if polls > 0 || t > 5.0 => {
                polls += 1;
                let b0 = req.after.unwrap() + sm(0.3);
                let b1 = b0 + sm(0.73);
                Some((Heard::Control { name: "caller f0 m12".parse().unwrap(), start: b0, end: b1, score: 1.0, blind: false,
                                       reading: None },
                      b1 as f64 / RATE + 0.05))
            }
            other => other,
        }
    };
    let log = run(listener(4), &mut air, vec![], 600.0);
    assert!(log.end.is_some() && has(&log, "CANCELPENDING"), "{:?}", log.tx);
    let after_request = log.tx.iter().filter(|(_, _, w)| w != "response").count();
    assert_eq!(after_request, 4, "{:?}", log.tx);
    assert!(log.tx.iter().filter(|(_, _, w)| w == "listener f0 m2").count() >= 2, "{:?}", log.tx);
}

#[test]
fn abort_during_setup() {
    let calls = [1.0];
    let log = run(listener(15), &mut deaf_caller(&calls), vec![(5.0, LinkEvent::HostAbort)], 600.0);
    let end = log.end.expect("ABORT did not end the setup");
    assert!(end < 5.0 + 6.0, "ended {end:.1} s");
    assert!(log.tx.iter().all(|&(s, _, _)| s < 5.0), "transmitted after ABORT: {:?}", log.tx);
    assert!(has(&log, "CANCELPENDING"));
}

#[test]
fn disconnect_during_setup() {
    let calls = [1.0];
    let log = run(listener(15), &mut deaf_caller(&calls), vec![(5.0, LinkEvent::HostDisconnect)], 600.0);
    let end = log.end.expect("DISCONNECT did not end the setup");
    assert!(end < 5.0 + 6.0, "ended {end:.1} s");
    assert!(log.tx.iter().all(|&(s, _, _)| s < 5.0), "transmitted after DISCONNECT: {:?}", log.tx);
}

#[test]
fn abort_while_waiting_is_not_kept() {
    // an ABORT with no call does not end the link answered after it
    let calls = [10.0];
    let log = run(listener(15), &mut deaf_caller(&calls), vec![(2.0, LinkEvent::HostAbort)], 600.0);
    assert!(has(&log, "PENDING"), "{:?}", log.lines);
    assert!(log.tx.iter().any(|&(s, _, _)| s > 10.0));
}

fn caller(tries: u32) -> Box<dyn LinkMachine> {
    Caller::machine(params(tries), Arc::new(Clock))
}

#[test]
fn unanswered_call_gives_up() {
    let log = run(caller(15), &mut |_, _| None, vec![], 600.0);
    let end = log.end.expect("the call never ended");
    assert_eq!(log.tx.len(), 15, "{:?}", log.tx);
    assert!(end < 60.0, "ended {end:.1} s");
}

#[test]
fn abort_during_call() {
    let log = run(caller(15), &mut |_, _| None, vec![(5.0, LinkEvent::HostAbort)], 600.0);
    let end = log.end.expect("ABORT did not end the call");
    assert!(end < 5.0 + 3.0, "ended {end:.1} s");
    assert!(log.tx.iter().all(|&(s, _, _)| s < 5.0), "transmitted after ABORT: {:?}", log.tx);
}

fn params_off_2300() -> LinkParams {
    LinkParams { bw: 2300, compression: Compression::Off, ..params(15) }
}

/// A listener on a clean channel at 2300 Hz: each answer starts 0.23 s after the caller's
/// burst ends; the connect response (prefix + f1 m18) 1.00 s, the short response 0.68 s, the
/// handshake's ack 0.48 s; each reported 0.1 s after its end. The caller's bursts at their
/// lengths: request 1.749 s, bare request 1.365 s, L4 frame 4.341 s.
fn timed_connect(compression: &str, cwid: bool) -> (Log, Vec<String>) {
    use std::cell::RefCell;
    use std::rc::Rc;
    let sent: Rc<RefCell<Vec<String>>> = Rc::default();
    let p = LinkParams { compression: Compression::parse(compression).unwrap(), cwid, ..params_off_2300() };
    let m = Caller::machine(p, Arc::new(Clock));
    let s2 = sent.clone();
    let mut len = move |b: &BurstSpec| {
        let (what, l) = match b {
            BurstSpec::Control { name } if name == "request" => (name.clone(), 1.749),
            BurstSpec::Control { name } if name == "caller f0 m26" => (name.clone(), 1.365),
            BurstSpec::Control { name } => (name.clone(), 0.683),
            BurstSpec::Frame { level, .. } => (format!("frame L{level}"), 4.341),
            other => (format!("{other:?}"), 1.0),
        };
        s2.borrow_mut().push(what.clone());
        (what, l)
    };
    let s3 = sent.clone();
    let mut answered = 0;
    let mut air = move |t: f64, req: &HearRequest| -> Option<(Heard, f64)> {
        let n = s3.borrow().len();
        if n == answered {
            return None;
        }
        answered = n;
        let last = s3.borrow()[n - 1].clone();
        let (name, l) = match last.as_str() {
            "request" => ("response", 1.00),
            "caller f0 m26" => ("listener f1 m18", 0.68),
            "frame L4" => ("listener f2 m49 s4", 0.48),
            _ => return None,
        };
        let start = t + 0.23;
        if start > req.until {
            return None;
        }
        let (b0, b1) = (sm(start), sm(start + l));
        Some((Heard::Control { name: name.parse().unwrap(), start: b0, end: b1, score: 1.0, blind: false, reading: None },
              start + l + 0.1))
    };
    let log = run_with(0.0, m, &mut air, vec![], 30.0, &mut len);
    let tx = log.tx.iter().map(|x| x.2.clone()).collect();
    (log, tx)
}

fn connected_at(log: &Log) -> Option<f64> {
    log.lines.iter().find(|(_, l)| l.starts_with("CONNECTED")).map(|x| x.0)
}

#[test]
fn caller_connects_in_one_round() {
    // HF 2300, a prefixed connect response heard in time: the handshake frame follows it, with
    // no bare request and short response between (one round: CONNECTED within 9 s; the extra
    // round adds about 3 s)
    for (comp, cwid) in [("OFF", false), ("OFF", true), ("TEXT", false), ("FILES", false)] {
        let (log, tx) = timed_connect(comp, cwid);
        let at = connected_at(&log).unwrap_or_else(|| panic!("{comp}: no CONNECTED: {:?} {:?}", log.tx, log.lines));
        let before: Vec<&String> = log.tx.iter().filter(|x| x.0 < at).map(|x| &x.2).collect();
        assert_eq!(before, ["request", "frame L4"], "{comp} cwid {cwid}: {tx:?}");
        assert!(at < 9.0, "{comp} cwid {cwid}: CONNECTED at {at:.2} s: {:?}", log.tx);
    }
}

/// The caller's bursts as scheduled: (start, what heard, when it is reported); each is offered
/// once, to the first listening window it falls in.
fn scripted(mut ev: Vec<(f64, Heard, f64)>) -> impl FnMut(f64, &HearRequest) -> Option<(Heard, f64)> {
    move |t, req| {
        let since = req.since.unwrap_or(sm(t)) as f64 / RATE;
        let i = ev.iter().position(|e| e.0 >= since - 0.01 && e.0 < req.until)?;
        let (_, h, at) = ev.remove(i);
        Some((h, at))
    }
}

fn ctl_heard(name: &str, at: f64, len: f64) -> (f64, Heard, f64) {
    (at, Heard::Control { name: name.parse().unwrap(), start: sm(at), end: sm(at + len), score: 1.0, blind: false, reading: None },
     at + len + 0.08)
}

#[test]
fn repeated_request_answered_until_the_handshake() {
    // the caller repeats its request 1.3 s after each one ends when the listener's answer has
    // not reached it: the repeat (the bare request) gets the short response and a second
    // PENDING; the handshake then links, and a repeat heard after it is not answered and the
    // setup goes on
    let hs = 6.6;
    let header = RxFrame { level: 4, crc_ok: true, partial: true,
                           payload: verityrf_modem::frames::session_header("N1CALL", false,
                                                                          verityrf_modem::rules::Compression::Text)
                               .unwrap().to_vec(),
                           data: vec![], extra: Some(4), compressed: false };
    let (h, at) = request(1.0);
    let mut ev = vec![(1.0, h, at)];
    ev.push(ctl_heard("caller f0 m26", 1.0 + 1.75 + 1.3, 1.365));
    ev.push((hs, Heard::Frame { frame: Some(header), b0: sm(hs), b1: sm(hs + 4.34), onset: Some(sm(hs)),
                                snr: Some(12.0), tried: vec![4], short: None, pair: None }, hs + 4.44));
    ev.push(ctl_heard("caller f0 m26", 12.0, 1.365));
    ev.push(ctl_heard("caller f1 m54", 13.8, 0.683));
    let log = run(listener(15), &mut scripted(ev), vec![], 20.0);
    let pend: Vec<f64> = log.lines.iter().filter(|(_, l)| l == "PENDING").map(|x| x.0).collect();
    assert_eq!(pend.len(), 2, "{:?} {:?}", log.lines, log.tx);
    let tx: Vec<(f64, &str)> = log.tx.iter().map(|x| (x.0, x.2.as_str())).collect();
    assert!(tx.len() >= 4, "{tx:?}");
    assert_eq!(tx[0].1, "response", "{tx:?}");
    assert!(tx[1].0 > 5.4 && tx[1].0 < 6.0 && tx[1].1 == "listener f1 m18", "{tx:?}");
    assert!(tx[2].0 > hs + 4.34 && tx[2].1.contains(" m49"), "{tx:?}");
    assert!(log.lines.iter().any(|(_, l)| l.starts_with("CONNECTED ")), "{:?}", log.lines);
    // nothing for the repeat after the handshake; the setup burst answered
    assert!(!tx.iter().any(|x| x.0 > 13.0 && x.0 < 13.8), "{tx:?}");
    assert!(tx[3].0 > 14.4 && (tx[3].1.contains(" m49") || tx[3].1.contains(" m50")), "{tx:?}");
    assert!(log.end.is_none(), "{:?}", log.lines);
}
