//! Two FM stations on one simulated air (in-process audio, light noise): a caller connects,
//! data goes both ways, the caller disconnects; every byte arrives in order.

use verityrf_fm::arq::{Compression, Config, HostEvent};
use verityrf_fm::level::Bandwidth;
use verityrf_fm::station::{Report, Station, TxJob};

const BLOCK: usize = 480;

struct Side {
    st: Station,
    /// What this station puts on the air (absolute samples from `air_base`).
    air: Vec<f32>,
    playing: Option<(i64, i64)>,
    /// Where each of this station's transmissions played (start, end of audio).
    sent: Vec<(i64, i64)>,
    got: Vec<u8>,
    events: Vec<HostEvent>,
    trace: Vec<String>,
    /// (station time, `no_tx_before`) after each block it gave one.
    gaps: Vec<(i64, i64)>,
    /// Station times a transmission was taken to play.
    jobs: Vec<i64>,
}

impl Side {
    fn new(call: &str, bw: Bandwidth, comp: Compression) -> Self {
        let mut cfg = Config::new(bw, call);
        cfg.host.compression = comp;
        Self { st: Station::new(cfg), air: Vec::new(), playing: None, sent: Vec::new(), got: Vec::new(), events: Vec::new(), trace: Vec::new(),
               gaps: Vec::new(), jobs: Vec::new() }
    }

    fn step(&mut self, t: i64) {
        if let Some((s, e)) = self.playing {
            if t >= e {
                self.playing = None;
                self.st.tx_done(s, e);
            }
        }
        if self.playing.is_none() {
            if let Some(TxJob { audio, tail, earliest, .. }) = self.st.take_job() {
                self.jobs.push(t);
                let start = earliest.max(t);
                let end = start + (audio.len() + tail) as i64;
                if self.air.len() < end as usize {
                    self.air.resize(end as usize, 0.0);
                }
                self.air[start as usize..start as usize + audio.len()].copy_from_slice(&audio);
                self.playing = Some((start, end));
                self.sent.push((start, start + audio.len() as i64));
            }
        }
        while let Some(r) = self.st.pop() {
            match r {
                Report::Host(HostEvent::Data(d)) => self.got.extend(d),
                Report::Host(h) => self.events.push(h),
                Report::Trace(s) => self.trace.push(s),
                _ => {}
            }
        }
    }
}

fn heard(air: &[f32], t: i64, noise: &mut u64) -> Vec<f64> {
    (0..BLOCK as i64)
        .map(|i| {
            *noise ^= *noise << 13;
            *noise ^= *noise >> 7;
            *noise ^= *noise << 17;
            let n = ((*noise >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.004;
            air.get((t + i) as usize).copied().unwrap_or(0.0) as f64 + n
        })
        .collect()
}

fn session(bw: Bandwidth, comp: Compression, a_bytes: usize, b_bytes: usize) {
    run(bw, comp, a_bytes, b_bytes, Faults::default());
}

/// What the air does to the stations' transmissions.
#[derive(Default)]
struct Faults<'a> {
    /// A's transmissions B does not hear (0: the first connect request).
    lost_a: &'a [usize],
    /// B's transmissions A does not hear (0: the connect reply).
    lost_b: &'a [usize],
    /// Samples missing from the end of each of B's transmissions as A hears them.
    cut_b: i64,
    /// B's receiver adds a full-scale decaying step (a radio's switch back to receive) this
    /// many samples after each of B's transmissions ends.
    thump_b: Option<i64>,
}

/// A step of 0.9 decaying with an 85 ms time constant, from `at` on.
fn thump(x: &mut [f64], t: i64, sent: &[(i64, i64)], after: i64) {
    for &(_, e) in sent {
        let at = e + after;
        for (i, v) in x.iter_mut().enumerate() {
            let k = t + i as i64 - at;
            if (0..48_000).contains(&k) {
                *v += 0.9 * (-(k as f64) / (0.085 * 48_000.0)).exp();
            }
        }
    }
}

fn blank(x: &mut [f64], t: i64, sent: &[(i64, i64)], lost: &[usize], cut: i64) {
    let spans = lost.iter().filter_map(|&k| sent.get(k).copied())
        .chain(sent.iter().filter(|_| cut > 0).map(|&(s, e)| ((e - cut).max(s), e)));
    for (s, e) in spans {
        for (i, v) in x.iter_mut().enumerate() {
            if (s..e).contains(&(t + i as i64)) {
                *v = 0.0;
            }
        }
    }
}

/// A session with `f` on the air; returns its length in seconds.
fn run(bw: Bandwidth, comp: Compression, a_bytes: usize, b_bytes: usize, f: Faults) -> f64 {
    let mut a = Side::new("N0CALL", bw, comp);
    let mut b = Side::new("N1CALL", bw, comp);
    let msg_a: Vec<u8> = (0..a_bytes).map(|i| b"the quick brown fox jumps over the lazy dog\r\n"[i % 45]).collect();
    let msg_b: Vec<u8> = (0..b_bytes).map(|i| (i * 7 % 251) as u8).collect();
    a.st.send(&msg_a);
    assert!(a.st.connect("N0CALL", "N1CALL", &[]));
    let (mut na, mut nb) = (1u64, 2u64);
    let mut t = 0i64;
    let mut b_sent = false;
    let mut disc = false;
    let mut disc_at = i64::MAX;
    let limit = 48_000 * 600;
    while t < limit {
        a.step(t);
        b.step(t);
        let mut xa = heard(&b.air, t, &mut na);
        let mut xb = heard(&a.air, t, &mut nb);
        blank(&mut xa, t, &b.sent, f.lost_b, f.cut_b);
        blank(&mut xb, t, &a.sent, f.lost_a, 0);
        if let Some(after) = f.thump_b {
            thump(&mut xb, t, &b.sent, after);
        }
        a.st.process(&xa);
        b.st.process(&xb);
        t += BLOCK as i64;
        for s in [&mut a, &mut b] {
            if let Some(g) = s.st.no_tx_before() {
                s.gaps.push((t, g));
            }
        }
        if !b_sent && b.events.iter().any(|e| matches!(e, HostEvent::Connected { .. })) {
            b.st.send(&msg_b);
            b_sent = true;
        }
        if !disc && a.got.len() >= msg_b.len() && b.got.len() >= msg_a.len() {
            a.st.disconnect();
            disc = true;
            disc_at = t;
        }
        if disc && a.st.idle() && b.st.idle() {
            break;
        }
    }
    let secs = t as f64 / 48_000.0;
    eprintln!("{bw:?} {comp:?}: {secs:.1} s");
    for (who, side) in [("A", &a), ("B", &b)] {
        let spans: Vec<String> = side.sent.iter().map(|&(s, e)| format!("{:.3}+{:.3}", s as f64 / 48e3, (e - s) as f64 / 48e3)).collect();
        eprintln!("{who} sent {}", spans.join(" "));
    }
    for l in a.trace.iter().take(60) {
        eprintln!("A {l}");
    }
    assert!(t < limit, "session did not end; A {:?} B {:?}", a.events, b.events);
    for (who, side) in [("A", &a), ("B", &b)] {
        check_gaps(who, side, disc_at);
    }
    assert_eq!(b.got, msg_a, "{bw:?} A->B");
    assert_eq!(a.got, msg_b, "{bw:?} B->A");
    assert!(a.events.contains(&HostEvent::Disconnected) && b.events.contains(&HostEvent::Disconnected));
    secs
}

/// No transmission is taken to play before a `no_tx_before` given earlier (the host's own
/// disconnect at `disc_at` and after aside: it goes out at once); returns the share of the
/// time from the first transmission to the last spent in a known gap of 0.2 s or more.
fn check_gaps(who: &str, side: &Side, disc_at: i64) -> f64 {
    for &tj in side.jobs.iter().filter(|&&tj| tj < disc_at) {
        if let Some(&(tg, g)) = side.gaps.iter().rev().find(|&&(tg, _)| tg < tj) {
            assert!(tj >= g, "{who}: transmission at {:.3} s inside the gap to {:.3} s given at {:.3} s",
                    tj as f64 / 48e3, g as f64 / 48e3, tg as f64 / 48e3);
        }
    }
    let span = (side.jobs.first().copied().unwrap_or(0), side.jobs.last().copied().unwrap_or(0));
    let in_gap = side.gaps.iter().filter(|&&(tg, g)| tg >= span.0 && tg < span.1 && g - tg >= 9600).count() as i64;
    (in_gap * BLOCK as i64) as f64 / (span.1 - span.0).max(1) as f64
}

/// A one-way transfer of many frames (as in a speed test): the receiving station knows a gap
/// of 0.2 s or more before its next transmission for a good share of the link (the second
/// frame of each pair), and never transmits inside one.
#[test]
fn gaps_while_receiving_pairs() {
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        let mut a = Side::new("N0CALL", bw, Compression::Off);
        let mut b = Side::new("N1CALL", bw, Compression::Off);
        let msg: Vec<u8> = (0..120_000).map(|i| (i * 31 % 251) as u8).collect();
        a.st.send(&msg);
        assert!(a.st.connect("N0CALL", "N1CALL", &[]));
        let (mut na, mut nb) = (1u64, 2u64);
        let mut t = 0i64;
        while t < 48_000 * 600 && b.got.len() < msg.len() {
            a.step(t);
            b.step(t);
            let xa = heard(&b.air, t, &mut na);
            let xb = heard(&a.air, t, &mut nb);
            a.st.process(&xa);
            b.st.process(&xb);
            t += BLOCK as i64;
            if let Some(g) = b.st.no_tx_before() {
                b.gaps.push((t, g));
            }
        }
        assert_eq!(b.got, msg);
        let share = check_gaps("B", &b, i64::MAX);
        eprintln!("{bw:?}: receiver in a known gap of >= 0.2 s for {:.0} % of the link ({:.1} s)", 100.0 * share,
                  t as f64 / 48e3);
        assert!(share > 0.2, "{bw:?}: {share}");
    }
}

#[test]
fn narrow_text() {
    session(Bandwidth::Narrow, Compression::Text, 3000, 1200);
}

#[test]
fn wide_files() {
    session(Bandwidth::Wide, Compression::Files, 6000, 20_000);
}

/// The caller's GO after the connect reply is lost (the answerer still switching to receive):
/// the answerer repeats its reply, the caller its GO, and the data goes through.
#[test]
fn caller_first_frame_after_connect_lost() {
    let secs = run(Bandwidth::Narrow, Compression::Text, 29, 0, Faults { lost_a: &[1], ..Default::default() });
    assert!(secs < 30.0, "{secs:.1} s");
}

/// The caller's first GO and its repeat are lost.
#[test]
fn caller_go_lost_twice() {
    let secs = run(Bandwidth::Narrow, Compression::Text, 29, 0, Faults { lost_a: &[1, 2], ..Default::default() });
    assert!(secs < 40.0, "{secs:.1} s");
}

/// The answerer's first data transmission and the caller's first acknowledgement of the
/// caller's own first data are lost: each is asked for again and repeated.
#[test]
fn first_data_frames_lost() {
    let secs = run(Bandwidth::Narrow, Compression::Text, 600, 300, Faults { lost_a: &[4], lost_b: &[1], ..Default::default() });
    assert!(secs < 60.0, "{secs:.1} s");
}

/// B's radio puts a full-scale step into B's input 0.3 s after each of B's transmissions, in
/// the middle of A's reply: the replies are still heard.
#[test]
fn receive_through_a_switching_step() {
    let secs = run(Bandwidth::Narrow, Compression::Text, 600, 300, Faults { thump_b: Some(14_400), ..Default::default() });
    assert!(secs < 60.0, "{secs:.1} s");
}

/// The last 100 ms of every transmission of the answerer is missing (its transmitter
/// released before its audio has played): the link still works.
#[test]
fn answers_cut_short() {
    let secs = run(Bandwidth::Narrow, Compression::Text, 600, 300, Faults { cut_b: 4800, ..Default::default() });
    assert!(secs < 60.0, "{secs:.1} s");
}

#[test]
fn wide_off() {
    session(Bandwidth::Wide, Compression::Off, 40_000, 100);
}

fn mix(a: &[f32], b: &[f32], t: i64, noise: &mut u64) -> Vec<f64> {
    let x = heard(a, t, noise);
    x.iter().enumerate().map(|(i, v)| v + b.get((t + i as i64) as usize).copied().unwrap_or(0.0) as f64).collect()
}

#[test]
fn via_digipeater() {
    let bw = Bandwidth::Narrow;
    let mut a = Side::new("N0CALL", bw, Compression::Text);
    let mut b = Side::new("N1CALL", bw, Compression::Text);
    let mut d = Side::new("N2CALL", bw, Compression::Text);
    d.st.set_digipeater("N2CALL");
    let msg_a: Vec<u8> = (0..1500).map(|i| b"digipeated text over two hops\r\n"[i % 31]).collect();
    let msg_b: Vec<u8> = (0..700).map(|i| (i * 11 % 251) as u8).collect();
    a.st.send(&msg_a);
    assert!(a.st.connect("N0CALL", "N1CALL", &["N2CALL".to_string()]));
    let (mut na, mut nb, mut nd) = (1u64, 2u64, 3u64);
    let mut t = 0i64;
    let (mut b_sent, mut disc) = (false, false);
    let limit = 48_000 * 600;
    while t < limit {
        a.step(t);
        b.step(t);
        d.step(t);
        let xa = heard(&d.air, t, &mut na);
        let xb = heard(&d.air, t, &mut nb);
        let xd = mix(&a.air, &b.air, t, &mut nd);
        a.st.process(&xa);
        b.st.process(&xb);
        d.st.process(&xd);
        t += BLOCK as i64;
        if !b_sent && b.events.iter().any(|e| matches!(e, HostEvent::Connected { .. })) {
            b.st.send(&msg_b);
            b_sent = true;
        }
        if !disc && a.got.len() >= msg_b.len() && b.got.len() >= msg_a.len() {
            a.st.disconnect();
            disc = true;
        }
        if disc && a.st.idle() && b.st.idle() && d.st.idle() {
            break;
        }
    }
    eprintln!("via digipeater: {:.1} s", t as f64 / 48_000.0);
    for l in a.trace.iter().take(30) {
        eprintln!("A {l}");
    }
    assert!(t < limit, "session did not end; A {:?} B {:?}", a.events, b.events);
    assert_eq!(b.got, msg_a);
    assert_eq!(a.got, msg_b);
    assert!(a.events.iter().any(|e| matches!(e, HostEvent::Connected { vias, .. } if vias == &["N2CALL"])));
}

/// A calls B; none of B's transmissions reach A. Returns B's side, A's, and the time (s) both
/// were idle; `abort_b`: B's host sends ABORT this long (s) after B's CONNECTED.
fn unheard_answerer(abort_b: Option<f64>) -> (Side, Side, f64) {
    let bw = Bandwidth::Narrow;
    let mut a = Side::new("N0CALL", bw, Compression::Text);
    let mut b = Side::new("N1CALL", bw, Compression::Text);
    assert!(a.st.connect("N0CALL", "N1CALL", &[]));
    let (mut na, mut nb) = (1u64, 2u64);
    let mut t = 0i64;
    let mut b_connected: Option<i64> = None;
    let mut aborted = false;
    let limit = 48_000 * 300;
    while t < limit {
        a.step(t);
        b.step(t);
        let xa = heard(&[], t, &mut na);
        // after its ABORT B hears no more of A's requests (a new call would be answered anew)
        let xb = heard(if aborted { &[] } else { &a.air }, t, &mut nb);
        a.st.process(&xa);
        b.st.process(&xb);
        t += BLOCK as i64;
        if b_connected.is_none() && b.events.iter().any(|e| matches!(e, HostEvent::Connected { .. })) {
            b_connected = Some(t);
        }
        if let (Some(c), Some(after), false) = (b_connected, abort_b, aborted) {
            if t >= c + (after * 48_000.0) as i64 {
                b.st.abort();
                aborted = true;
            }
        }
        if b_connected.is_some() && a.st.idle() && b.st.idle() {
            break;
        }
    }
    assert!(t < limit, "B never gave the link up; B sent {:?}", b.sent);
    a.step(t);
    b.step(t);
    (b, a, t as f64 / 48_000.0)
}

#[test]
fn unheard_answerer_gives_up() {
    let (b, a, secs) = unheard_answerer(None);
    eprintln!("idle at {secs:.1} s; A sent {}, B sent {}", a.sent.len(), b.sent.len());
    let a_last = a.sent.last().unwrap().1 as f64 / 48e3;
    let b_last = b.sent.last().unwrap().1 as f64 / 48e3;
    assert!(b_last < a_last + 20.0, "B kept transmitting: A's last {a_last:.1} s, B's last {b_last:.1} s");
    assert!(b.events.contains(&HostEvent::Disconnected));
}

#[test]
fn abort_while_answer_unheard() {
    let (b, _, _) = unheard_answerer(Some(1.0));
    let c = b.events.iter().position(|e| matches!(e, HostEvent::Connected { .. })).unwrap();
    assert!(b.events[c..].contains(&HostEvent::Disconnected));
    // the connect reply, then at most its first repeat and the QRTs
    assert!(b.sent.len() <= 4, "B sent {} after ABORT: {:?}", b.sent.len(), b.sent);
    let first = b.sent[0].0 as f64 / 48e3;
    let last = b.sent.last().unwrap().1 as f64 / 48e3;
    assert!(last - first < 8.0, "B transmitted for {:.1} s after its reply", last - first);
}

/// A link mid-session whose other station goes silent: after `cut` bytes have reached B, A no
/// longer hears B (`b_deaf`: and B no longer hears A); both receivers hear a thump after each of
/// their own transmissions. Returns when each side went idle (s after the cut).
fn silent_peer(b_deaf: bool) -> (f64, f64) {
    let bw = Bandwidth::Narrow;
    let mut a = Side::new("N0CALL", bw, Compression::Text);
    let mut b = Side::new("N1CALL", bw, Compression::Text);
    let msg: Vec<u8> = (0..20_000).map(|i| (i * 13 % 251) as u8).collect();
    a.st.send(&msg);
    assert!(a.st.connect("N0CALL", "N1CALL", &[]));
    let (mut na, mut nb) = (1u64, 2u64);
    let mut t = 0i64;
    let mut cut: Option<i64> = None;
    let (mut a_idle, mut b_idle) = (None, None);
    let limit = 48_000 * 600;
    while t < limit {
        a.step(t);
        b.step(t);
        let mut xa = if cut.is_some() { heard(&[], t, &mut na) } else { heard(&b.air, t, &mut na) };
        let mut xb = if cut.is_some() && b_deaf { heard(&[], t, &mut nb) } else { heard(&a.air, t, &mut nb) };
        if cut.is_some() {
            thump(&mut xa, t, &a.sent, 2400);
            thump(&mut xb, t, &b.sent, 2400);
        }
        a.st.process(&xa);
        b.st.process(&xb);
        t += BLOCK as i64;
        if cut.is_none() && b.got.len() >= 2000 {
            cut = Some(t);
        }
        if let Some(c) = cut {
            let s = (t - c) as f64 / 48e3;
            if a_idle.is_none() && a.st.idle() {
                a_idle = Some(s);
            }
            if b_idle.is_none() && b.st.idle() {
                b_idle = Some(s);
            }
            if a_idle.is_some() && b_idle.is_some() {
                break;
            }
        }
    }
    a.step(t);
    b.step(t);
    assert!(cut.is_some(), "the data never got through");
    eprintln!("silent peer (B deaf {b_deaf}): A idle {a_idle:?} s, B idle {b_idle:?} s after the cut");
    let (ai, bi) = (a_idle.expect("A never went idle"), b_idle.expect("B never went idle"));
    assert!(a.events.contains(&HostEvent::Disconnected) && b.events.contains(&HostEvent::Disconnected));
    (ai, bi)
}

#[test]
fn silent_peer_mid_session() {
    // both ways cut: each side's watchdog (16.4 s after the last burst of the other's it heard)
    let (a, b) = silent_peer(true);
    assert!(a < 25.0 && b < 25.0, "A {a:.1} s, B {b:.1} s");
    // only B -> A cut: B still hears A until A gives up, then its own watchdog
    let (a, b) = silent_peer(false);
    assert!(a < 25.0 && b < a + 25.0, "A {a:.1} s, B {b:.1} s");
}
