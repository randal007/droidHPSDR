//! BUFFER reporting by the HF caller on a simulated clock and a scripted air: the caller's
//! `BUFFER` falls to 0 with its first transmission after the listener has acknowledged
//! everything written, whatever that transmission is (on a chat link whose listener has data,
//! the channel to it, m14).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use verityrf_host::iface::*;
use verityrf_host::protocol::LISTENER_TURNAROUND;
use verityrf_host::runner::Caller;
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

fn params() -> LinkParams {
    LinkParams {
        mycalls: vec!["N0CALL".into()],
        src: "N0CALL".into(),
        dst: "N1CALL".into(),
        bw: 2300,
        compression: Compression::Files,
        cwid: false,
        two_rounds: false,
        cw_id_any: false,
        chat: true,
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
    /// (time, line) of each host line.
    lines: Vec<(f64, String)>,
}

/// Run the caller from t = 0 until `limit`; host events `(time, event)` go in when due. `air`
/// answers each listening window from what was sent last.
fn run(mut m: Box<dyn LinkMachine>, air: &mut dyn FnMut(f64, &HearRequest, &Log) -> Option<(Heard, f64)>,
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
                LinkAction::End { .. } => return log,
                LinkAction::Transmit { burst, after_end, lines } => {
                    let start = after_end.map_or(t, |e| e.max(t)) + 0.05;
                    log.lines.extend(lines.into_iter().map(|x| (start, x)));
                    let (what, len) = match &burst {
                        BurstSpec::Control { name } if name == "request" => (name.clone(), 1.749),
                        BurstSpec::Control { name } => (name.clone(), 0.5),
                        BurstSpec::Frame { level, .. } => (format!("frame L{level}"), if *level <= 8 { 4.03 } else { 3.72 }),
                        other => (format!("{other:?}"), 1.0),
                    };
                    log.tx.push((start, start + len, what));
                    t = start + len;
                    next = Some(LinkEvent::Sent { start, end: t });
                }
                LinkAction::Listen(req) => {
                    let h_due = host.iter().map(|(at, _)| *at).fold(f64::INFINITY, f64::min);
                    match air(t, &req, &log) {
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

fn control(name: &str, start: f64, len: f64) -> (Heard, f64) {
    (Heard::Control { name: name.parse().unwrap(), start: sm(start), end: sm(start + len), score: 1.0, blind: false, reading: None },
     start + len + 0.1)
}

/// The BUFFER line written with the transmission starting at `t`, if any.
fn buffer_at(log: &Log, t: f64) -> Option<usize> {
    log.lines.iter().find(|(at, l)| *at == t && l.starts_with("BUFFER ")).map(|(_, l)| l[7..].parse().unwrap())
}

/// A listener on a chat link at 2300 Hz (LinkProof's buffer test, FILES): the handshake with
/// m50 (a chat listener), the caller's claim (m49) with the channel (m14, 0.47 s), the caller's
/// frames with rate steps (s1, 0.34 s) until the last one; its host wrote while that frame was
/// out, so the last frame is answered m49 (0.47 s), and the caller's m14 is answered with its
/// frame. Each answer starts 0.3 s after the caller's burst ends.
const LEN: usize = 1600;

#[test]
fn chat_caller_reports_buffer_zero_when_the_last_frame_is_answered_with_a_claim() {
    let answered = Rc::new(RefCell::new(0usize));
    let ours = Rc::new(RefCell::new(false));
    let (a2, o2) = (answered.clone(), ours.clone());
    let mut air = move |t: f64, req: &HearRequest, log: &Log| -> Option<(Heard, f64)> {
        let n = log.tx.len();
        if n == *a2.borrow() {
            return None;
        }
        *a2.borrow_mut() = n;
        let last = &log.tx[n - 1].2;
        let start = t + 0.3;
        Some(match last.as_str() {
            "request" => control("response", start, 1.0),
            "frame L4" if n <= 3 => control("listener f2 m50 s4", start, 0.48),
            x if x.starts_with("frame L") => {
                let k = log.tx.iter().filter(|x| x.2.starts_with("frame L")).count() - 1;
                match k {
                    1 | 2 => control("listener f2 m8 s1", start, 0.34),
                    3 => control("listener f2 m6 s1", start, 0.34),
                    _ => control("listener f2 m49 s4", start, 0.47),
                }
            }
            x if x.contains("m49") => control("listener f2 m14 s4", start, 0.47),
            x if x.contains("m14") && req.frames && !*o2.borrow() => {
                *o2.borrow_mut() = true;
                let d = b"LP/1 K 10 c2l att=1 got=2048 ok=1\n".to_vec();
                let f = RxFrame { level: 6, crc_ok: true, partial: true, payload: d.clone(), data: d, extra: None,
                                  compressed: false };
                let (b0, b1) = (sm(start), sm(start + 4.03));
                (Heard::Frame { frame: Some(f), b0, b1, onset: Some(b0), snr: Some(17.0), tried: vec![6], short: None,
                                pair: None },
                 start + 4.2)
            }
            _ => return None,
        })
    };
    let mut x = 12345u32;
    let data: Vec<u8> = (0..LEN).map(|_| {
        x = x.wrapping_mul(1103515245).wrapping_add(12345);
        (x >> 16) as u8
    }).collect();
    let log = run(Caller::machine(params(), Arc::new(Clock)), &mut air, vec![(20.0, LinkEvent::HostData(data))], 90.0);
    let frames: Vec<usize> = log.tx.iter().enumerate().filter(|(_, x)| x.2.starts_with("frame L") && x.0 > 20.0)
        .map(|(i, _)| i).collect();
    assert!(frames.len() >= 2, "{:?}", log.tx);
    let last = *frames.last().unwrap();
    let after = &log.tx[last + 1];
    assert_eq!(after.2, "caller f2 m14 s4", "{:?}", log.tx);
    assert!(*ours.borrow(), "the listener's frame was never asked for: {:?}", log.tx);
    assert_eq!(buffer_at(&log, after.0), Some(0),
               "no BUFFER 0 with this station's first burst after the last frame's m49: {:?} {:?}", log.tx, log.lines);
}
