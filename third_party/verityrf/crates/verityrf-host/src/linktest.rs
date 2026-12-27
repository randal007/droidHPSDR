//! The Tests page's driver: a connection test and a speed test between two stations, run by the
//! engine itself as an internal client (host commands through `Host::command`, link data
//! through `HostEngine::write` and the hub's data tap), reported to the status port as `test`
//! messages.
//!
//! * **Connection test** (caller): `CONNECT`, a short hold on the link, `DISCONNECT`. Works
//!   against any VARA-compatible station listening for the call.
//! * **Speed test** (both ends VerityRF, the far one in "Wait for test"): one link, the caller's
//!   data to the listener for the first half of the time, the listener's to the caller for the
//!   second. In-band, at the start of the link data:
//!   caller `VRFTEST/1 SPEED <secs> <mode> meas=1 reg=0|1\n`; listener `VRFTEST/1 READY <mode>
//!   meas=1\n`; caller payload, then `MARK END <bytes>\n`; listener `VRFTEST/1 GOT <bytes>
//!   <secs>\n` (what it received), its payload, `MARK END <bytes>\n`; caller `VRFTEST/1 GOT
//!   <bytes> <secs>\n`, then `DISCONNECT`. `meas=N` announces that a station reads format N of
//!   the measurement words (`crate::linkmeter`): to a station that announced it, each `GOT`
//!   line carries after its two numbers the receiver's figures of that way and its own, and
//!   each `END` line the sender's own and `q=<bytes still queued when its time ended>`; to one
//!   that did not the lines are as above. Words are `key=value`, unknown
//!   keys ignored; such lines may be up to [`LINE_MAX`] bytes. The figures give each way's
//!   insight and both stations' suggestions (`crate::linkinsight`).
//!   `MARK` is [`MARK`]; payloads are pseudo-random bytes (incompressible), kept queued ahead of
//!   what the link carries at its level ([`queue_target`]); on FM what is queued beyond the
//!   link's next [`DRAIN_SECS`] when the sending time ends is dropped (and what is still
//!   queued [`DRAIN_LATE`] s later); on HF the sender queues no more than the link carries
//!   until [`DRAIN_SECS`] after its sending time ([`end_queue`]); `END` counts the bytes left
//!   when it is written. On both, a first way whose drain took long shortens the second
//!   ([`second_way_secs`]). A caller that hears
//!   no `READY` within [`handshake_secs`] disconnects: the far side is not a VerityRF waiting
//!   for a test.
//! * **Listener** ("Wait for test"): listening on for this station's call(s) (the calls set)
//!   until stopped, the settings changed for it restored afterwards;
//!   each link heard is shown with its results; data that is not a test is discarded.
//!
//! Every test refuses to start unless the link state is idle, no command-port client is
//! connected and no tune or PTT test is on; a command client that connects ends a test.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use verityrf_audio::now;

use crate::engine::HostEngine;
use crate::hub::{Hub, HubEvent, HubOut};
use crate::linkinsight::{self, WayFacts, WayView};
use crate::linkmeter::{self, Meter, Own, RxStats};
use crate::protocol::{bps, valid_call};
use crate::status::{Reply, Tuning};
use crate::steer::{Bracket, End, Limits};

/// The measurement words' format this station sends (`meas=` in `SPEED` and `READY`;
/// `crate::linkmeter`). A station that announced none gets the lines without them.
pub const MEAS: u32 = 1;
/// The longest handshake line once the test runs (with the measurement words), bytes.
const LINE_MAX: usize = 4096;
/// The most S/N samples a `GOT` line carries.
const SNT_MAX: usize = 16;

/// The marker in front of a payload's `END` line.
pub const MARK: &[u8] = b"\x00\xffVRFTEST/1 ";
/// The first word of every handshake line.
pub const HELLO: &str = "VRFTEST/1";
/// A connection test's time on the link before `DISCONNECT`, s.
pub const HOLD_SECS: f64 = 6.0;
/// Speed test lengths accepted, s.
pub const SECS_MIN: u32 = 10;
pub const SECS_MAX: u32 = 300;
/// The window of the peak and live rates, s.
pub const RATE_WINDOW: f64 = 10.0;
/// How long a refusal stays on the page, s.
const ERROR_SHOWN: f64 = 20.0;
/// Served tests kept for the page.
pub const HEARD_KEEP: usize = 20;
/// Seconds from CONNECTED until a speed test caller gives up on `READY`: request and reply
/// take the link's first turns (FM: ~10 s at its first level, HF: ~17 s), and a lost turn
/// costs a repeat.
pub fn handshake_secs(fm: bool) -> f64 {
    if fm { 30.0 } else { 45.0 }
}
/// HF: a speed test keeps queued at least this many frames, and this many seconds, of the
/// level above the one it sends at: the turn on the air and a full next one even after a step
/// up (short frames go two to a turn), little enough to drain within a few turns on a link
/// that stays at its level. FM: the frames of one transmission.
pub const AHEAD_FRAMES: u64 = 2;
pub const AHEAD_SECS: f64 = 8.0;
/// The least a speed test keeps queued, bytes.
const QUEUE_MIN: u64 = 256;
/// The transmit levels of the last this many seconds count for the queue (the level reported
/// for a turn's control frames is not the data level).
const LEVEL_SPAN: f64 = 8.0;
/// FM: when the sending time ends, the bytes queued beyond the frames in flight are kept as
/// far as the link carries them in this many seconds at its rate of the last `DRAIN_SPAN` s
/// (at least [`AHEAD_FRAMES`] frames of the level); the rest is dropped (not counted as sent).
pub const DRAIN_SECS: f64 = 10.0;
const DRAIN_SPAN: f64 = 12.0;
/// FM: the payload still queued this long after the sending time is dropped (and at the
/// latest `END_RESERVE` s before the test's cap, as the listener counts it from the
/// request): what is in flight then, and the END line, still go.
pub const DRAIN_LATE: f64 = 15.0;
const END_RESERVE: f64 = 18.0;
/// The listener's sending time ends at the latest this long before the test's cap (as it
/// counts it), and lasts at least `SEND_MIN` s.
const SEND_RESERVE: f64 = 25.0;
const SEND_MIN: f64 = 4.0;

/// HF: the most a sender keeps queued `left` s before its sending time ends, at its link rate
/// of the last `DRAIN_SPAN` s, `bps`: within the last `DRAIN_SPAN` s, what the link carries by
/// then and in [`DRAIN_SECS`] after it (at least `QUEUE_MIN`), so the drain after the sending
/// time lasts about `DRAIN_SECS`; earlier no limit (None).
pub fn end_queue(bps: f64, left: f64) -> Option<u64> {
    (left < DRAIN_SPAN).then(|| ((bps.max(0.0) / 8.0 * (left.max(0.0) + DRAIN_SECS)) as u64).max(QUEUE_MIN))
}

/// The listener's sending time for the second way of a test of `secs` s, at `t`, the first
/// way having started at `t0` (as the listener counts it): half the test, ending at the
/// latest `SEND_RESERVE` s before the test's cap, and at least `SEND_MIN` s.
pub fn second_way_secs(secs: u32, t0: Option<f64>, t: f64) -> f64 {
    let half = secs as f64 / 2.0;
    match t0 {
        Some(t0) => half.min(t0 + secs as f64 + CAP_EXTRA - SEND_RESERVE - t).max(SEND_MIN),
        None => half,
    }
}

/// Bytes a speed test keeps queued when sending at level `level` (None: not yet known).
///
/// FM: two frames of the level (one transmission) and, beyond them, two frames of three
/// levels up and one of the next: the queue hint the receiver reads after a transmission
/// is then its highest (7) and does not hold back a climb the S/N allows; at the top level
/// three frames of it (the hint says "stay"). HF: [`AHEAD_FRAMES`] frames and at least
/// [`AHEAD_SECS`] of the level above.
pub fn queue_target(fm: bool, bw: &str, level: Option<u32>) -> u64 {
    let l = level.unwrap_or(1).max(1) as usize;
    if fm {
        let b = verityrf_fm::level::Bandwidth::parse(bw).unwrap_or(verityrf_fm::level::Bandwidth::Narrow);
        let n = b.levels();
        let f = |i: usize| b.params(verityrf_fm::level::Record::data(i.min(n))).frame_bytes() as u64;
        let q = if l >= n { 3 * f(n) } else { 2 * f(l) + 2 * f(l + 3) + f(l + 1) };
        return q.clamp(QUEUE_MIN, 131072);
    }
    let hz: u32 = bw.trim_end_matches(" Hz").parse().unwrap_or(2300);
    let up = if verityrf_modem::levels::level(hz, l as i32 + 1).is_some() && bps(hz, l as u32 + 1) > bps(hz, l as u32) { l + 1 } else { l };
    let (frame, rate) = (verityrf_modem::levels::level(hz, up as i32).map_or(0, |r| r.size), bps(hz, up as u32) as f64);
    (AHEAD_FRAMES * frame as u64).max((AHEAD_SECS * rate / 8.0) as u64).clamp(QUEUE_MIN, 131072)
}

/// FM: the bytes of a data frame at level `level` (None: level 1).
fn fm_frame(bw: &str, level: Option<u32>) -> usize {
    let b = verityrf_fm::level::Bandwidth::parse(bw).unwrap_or(verityrf_fm::level::Bandwidth::Narrow);
    let l = (level.unwrap_or(1).max(1) as usize).min(b.levels());
    b.params(verityrf_fm::level::Record::data(l)).frame_bytes()
}

/// Max speed test: the receiver predicts its level from the S/N readings of the way's first
/// frames (FM: the median of two, HF: the first; HF reports a reading per answered frame), or
/// once `jump_wait` s passed without them, from the last readings of the link.
fn jump_sn(fm: bool) -> usize {
    if fm { 2 } else { 1 }
}
/// HF: the link's readings before the way are mostly its setup's (the handshake frame reads a
/// lower S/N than data frames on the same link), so it waits longer for the way's own.
fn jump_wait(fm: bool) -> f64 {
    if fm { 6.0 } else { 15.0 }
}

/// Max speed test: a search may run this long past its way's sending time (the sender's
/// drain lasts while the search steers it; what is left of `CAP_EXTRA` after `SEND_RESERVE`),
/// s.
const JUMP_OVER: f64 = CAP_EXTRA - SEND_RESERVE;

/// Max speed test: the longest a search runs from its way's start in a test of `secs` s
/// (0.75 of the test, at most its way's half and `JUMP_OVER`, at least 20 s), s.
pub fn jump_secs(secs: f64) -> f64 {
    (secs * 0.75).min(secs / 2.0 + JUMP_OVER).max(20.0)
}

/// Max speed test: the search's time limits, from the way's start `start`, in a test of `secs`
/// s whose cap (as this station counts it) is `cap` (HF answers a frame or a pair every
/// ~5.5-11 s, FM a transmission every few s). The whole search ends within its way's half of
/// the test and `JUMP_OVER`, and at the latest `SEND_RESERVE` s before the cap, so that the
/// drain after it ends within the test's time.
fn jump_limits(fm: bool, secs: f64, start: f64, cap: Option<f64>) -> Limits {
    let mut total = jump_secs(secs);
    if let Some(cap) = cap {
        total = total.min(cap - SEND_RESERVE - start);
    }
    if fm {
        Limits { level_secs: 20.0, silent_secs: 20.0, total_secs: total }
    } else {
        Limits { level_secs: 40.0, silent_secs: 35.0, total_secs: total }
    }
}

/// Waits for the far side's next step (its `GOT` after this station's payload, its `END` after
/// its own time), s.
const STEP_GRACE: f64 = 60.0;
/// From the report written to `DISCONNECT` at the latest, s.
const REPORT_WAIT: f64 = 20.0;
/// From `DISCONNECT` to `ABORT` (when stopped by the user: `STOP_WAIT`), and from `ABORT` to
/// giving up, s.
const DISC_WAIT: f64 = 20.0;
const STOP_WAIT: f64 = 8.0;
/// A speed test ends at the latest this long beyond its time after `READY` (before it: after
/// CONNECTED), s.
const CAP_EXTRA: f64 = 45.0;
/// The user's stop, as the verdict says it.
const STOPPED: &str = "stopped early by the user";
const ABORT_WAIT: f64 = 10.0;
/// From `CONNECT` until a call that never ends is aborted, s.
const CALL_MAX: f64 = 240.0;

/// What the driver thread is told.
enum Ev {
    Line(f64, String, String),
    Data(f64, Vec<u8>),
    Light { tx: bool, data: bool, red: bool, light: &'static str, name: String },
    /// A good frame's constellation: (t, level, points, ideal points).
    Frame(f64, u32, Vec<[f32; 2]>, Vec<[f32; 2]>),
    /// A frame heard on the link: (t, head, tail) s without signal.
    Edges(f64, f64, f64),
    /// A burst heard on the link: its frequency offset.
    Offset(crate::offset::Sample),
    /// A connect request goes out: (t, attempt n).
    Calling(f64, u32),
    Cmd(Value, Reply),
}

/// The driver: its thread, and the last `test` message for clients that join.
pub struct LinkTest {
    tx: Mutex<Sender<Ev>>,
    snap: Arc<Mutex<Option<Arc<str>>>>,
}

impl LinkTest {
    /// Start the driver on `hub`/`engine`; `publish` sends a `test` message to every status
    /// client. The thread ends when `stop` is set.
    pub fn start(hub: Arc<Hub>, engine: Arc<dyn HostEngine>, tuning: Arc<Tuning>,
                 publish: Box<dyn Fn(Arc<str>) + Send>, stop: Arc<AtomicBool>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel::<Ev>();
        // the hub's callbacks run under its locks: they only pass the events on
        {
            let t = Mutex::new(tx.clone());
            hub.subscribe(move |l| {
                if l.dir == "<" || l.dir == ">" {
                    let _ = t.lock().unwrap().send(Ev::Line(l.t, l.dir.clone(), l.text.clone()));
                }
            });
        }
        {
            let t = Mutex::new(tx.clone());
            hub.subscribe_events(move |e| match e {
                HubEvent::Light(l) => {
                    let _ = t.lock().unwrap().send(Ev::Light { tx: l.tx, data: l.lit.light == "DATA", red: l.lit.red,
                                                               light: l.lit.light, name: l.name.clone() });
                }
                HubEvent::Edges(e) => {
                    let _ = t.lock().unwrap().send(Ev::Edges(now(), e.head, e.tail));
                }
                HubEvent::Offset(o) => {
                    let _ = t.lock().unwrap().send(Ev::Offset(*o));
                }
                HubEvent::Note(crate::activity::LinkNote::Calling { n, .. }) => {
                    let _ = t.lock().unwrap().send(Ev::Calling(now(), *n));
                }
                HubEvent::Constellation(c) if c.family != "FSK" => {
                    let _ = t.lock().unwrap().send(Ev::Frame(now(), c.level as u32, c.points.clone(), c.ideal.clone()));
                }
                _ => {}
            });
        }
        let snap: Arc<Mutex<Option<Arc<str>>>> = Arc::default();
        let me = Arc::new(LinkTest { tx: Mutex::new(tx.clone()), snap: snap.clone() });
        let d = Driver::new(hub, engine, tuning, publish, snap, tx);
        thread::Builder::new().name("verityrf-tests".into()).spawn(move || d.run(rx, stop))
            .expect("tests thread");
        me
    }

    /// A status-port command: `test_listen`, `test_run`, `test_stop`.
    pub fn command(&self, v: &Value, reply: Reply) {
        let _ = self.tx.lock().unwrap().send(Ev::Cmd(v.clone(), reply));
    }

    /// The last `test` message (None: no test yet).
    pub fn snapshot(&self) -> Option<Arc<str>> {
        self.snap.lock().unwrap().clone()
    }
}

// ---- payload and stream parsing ----------------------------------------------------------------

/// Pseudo-random payload bytes (xorshift64*).
struct Noise(u64);

impl Noise {
    fn fill(&mut self, n: usize) -> Vec<u8> {
        let mut v = Vec::with_capacity(n + 8);
        while v.len() < n {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            v.extend_from_slice(&self.0.wrapping_mul(0x2545_f491_4f6c_dd1d).to_le_bytes());
        }
        v.truncate(n);
        v
    }
}

/// Received link data waiting to be read as lines or payload.
#[derive(Default)]
struct Inbox {
    buf: Vec<u8>,
}

impl Inbox {
    fn push(&mut self, d: &[u8]) {
        self.buf.extend_from_slice(d);
    }

    /// The next line (without `\n`); `Err` when 200 bytes came with no line end (not a test).
    fn line(&mut self) -> Result<Option<String>, ()> {
        self.line_max(200)
    }

    /// The next line; `Err` when `max` bytes came with no line end.
    fn line_max(&mut self, max: usize) -> Result<Option<String>, ()> {
        match self.buf.iter().position(|&b| b == b'\n') {
            Some(i) => {
                let l = String::from_utf8_lossy(&self.buf[..i]).trim_end_matches('\r').to_string();
                self.buf.drain(..=i);
                Ok(Some(l))
            }
            None if self.buf.len() > max => Err(()),
            None => Ok(None),
        }
    }

    /// Payload up to the marker: (payload bytes taken, the marker was reached). Bytes that
    /// might be the start of a marker stay.
    fn payload(&mut self) -> (u64, bool) {
        if let Some(i) = self.buf.windows(MARK.len()).position(|w| w == MARK) {
            self.buf.drain(..i + MARK.len());
            return (i as u64, true);
        }
        let keep = (MARK.len() - 1).min(self.buf.len());
        let n = self.buf.len() - keep;
        self.buf.drain(..n);
        (n as u64, false)
    }
}

// ---- statistics ------------------------------------------------------------------------------------

/// One direction of a speed test as this station sees it.
#[derive(Default, Clone)]
struct Way {
    label: String,
    /// This station sends this way (else it receives).
    send: bool,
    t_start: Option<f64>,
    t_first: Option<f64>,
    t_last: Option<f64>,
    /// Sender: bytes the other side acknowledged (written less BUFFER); receiver: received.
    bytes: u64,
    /// The receiver's own figures from the other station (bytes, s) when this station sends.
    peer: Option<(u64, f64)>,
    levels: BTreeMap<u32, f64>,
    cur: Option<(u32, f64)>,
    /// The first level, and each change: (t, from, to).
    first: Option<u32>,
    changes: Vec<(f64, u32, u32)>,
    frames: u32,
    bad: u32,
    /// When frames failed (or were repeated).
    fails: Vec<f64>,
    /// (t, bytes so far) once a second.
    series: Vec<(f64, u64)>,
    /// When the way ended (its levels closed).
    t_end: Option<f64>,
    /// The receiver's figures (this station's when it received, the other station's when it
    /// sent).
    rx: Option<RxStats>,
    /// Sender: time with nothing queued while sending, s, and since when it is empty now.
    empty_secs: f64,
    empty_since: Option<f64>,
    /// When the sender's time ended (receiver: when the bytes queued then began to arrive).
    t_send_end: Option<f64>,
    /// Sender: the receiver's answers heard, and those that were not a whole ACK.
    acks: u32,
    nacks: u32,
    /// Receiver: the sender's count of them (from its `END`).
    peer_acks: Option<(u32, u32)>,
    /// Max speed test, receiver: the search for the highest level (while it runs).
    bracket: Option<Bracket>,
    /// Max speed test: its result (this station's when it received, the other station's when it
    /// sent).
    jump: Option<Jump>,
    /// Sender: the receiver's answers by the level of the data frame they answered: (good, all).
    sent: BTreeMap<u32, (u32, u32)>,
    /// Sender: the level of the last data frame sent.
    tx_level: Option<u32>,
    /// Max speed test, receiver: the time of the last S/N reading the search took.
    sn_seen: f64,
}

impl Way {
    fn new(label: String, send: bool) -> Self {
        Way { label, send, ..Default::default() }
    }

    fn start(&mut self, t: f64) {
        if self.t_start.is_none() {
            self.t_start = Some(t);
            self.series.push((t, 0));
        }
    }

    fn active(&self) -> bool {
        self.t_start.is_some()
    }

    fn add(&mut self, t: f64, n: u64) {
        if n == 0 {
            return;
        }
        self.bytes += n;
        self.t_first.get_or_insert(t);
        self.t_last = Some(t);
    }

    fn level(&mut self, t: f64, l: u32) {
        if let Some((old, since)) = self.cur {
            *self.levels.entry(old).or_default() += t - since;
            if old != l {
                self.changes.push((t, old, l));
            }
        } else if self.t_end.is_none() {
            self.first.get_or_insert(l);
        }
        if self.t_end.is_none() {
            self.cur = Some((l, t));
        }
    }

    fn close_level(&mut self, t: f64) {
        if let Some(mut b) = self.bracket.take() {
            b.conclude(t, End::WayEnded);
            self.jump = Some(Jump::of(&b, self.t_start.map(|t0| round2(t - t0))));
        }
        if let Some((old, since)) = self.cur.take() {
            *self.levels.entry(old).or_default() += t - since;
        }
        self.t_end.get_or_insert(t);
        if let Some(e) = self.empty_since.take() {
            self.empty_secs += (t - e).max(0.0);
        }
    }

    /// Sender: the queue is empty (or not) from `t`.
    fn queue(&mut self, t: f64, empty: bool) {
        match (empty, self.empty_since) {
            (true, None) => self.empty_since = Some(t),
            (false, Some(e)) => {
                self.empty_secs += (t - e).max(0.0);
                self.empty_since = None;
            }
            _ => {}
        }
    }

    /// (transmissions answered, answers that were not a whole ACK) when known (the sender's
    /// count), else (data frames heard, failed).
    fn answered(&self) -> (u32, u32) {
        if self.send && self.acks > 0 {
            (self.acks, self.nacks)
        } else if let Some(p) = self.peer_acks.filter(|p| p.0 > 0) {
            p
        } else {
            (self.frames, self.bad)
        }
    }

    /// Receiver: the sender's END said `q` bytes were queued when its time ended: from when
    /// the bytes before them had arrived the queue was draining.
    fn drained_from(&mut self, q: u64) {
        let total = self.bytes;
        let want = total.saturating_sub(q);
        self.t_send_end = self.series.iter().find(|p| p.1 >= want).map(|p| p.0);
    }

    /// The way's facts for the insights (`t`: now, for a way still running).
    fn facts(&self, t: f64, fm: bool, bw: &str, local_snr: &[(f64, f64)], unregistered: bool) -> WayFacts {
        let end = self.t_end.unwrap_or(t);
        let start = self.t_start.unwrap_or(end);
        let mut lv = self.levels.clone();
        if let Some((l, since)) = self.cur {
            *lv.entry(l).or_default() += t - since;
        }
        let snr: Vec<(f64, f64)> = if self.send {
            let t1 = self.t_first.unwrap_or(start);
            // HF: the receiver's readings on the channel's scale when it sent them
            self.rx.as_ref().map(|r| if r.snc.is_empty() { &r.snt } else { &r.snc })
                .map(|s| s.iter().map(|&(dt, v)| (t1 + dt, v)).collect()).unwrap_or_default()
        } else {
            local_snr.iter().copied().filter(|p| p.0 >= start && p.0 <= end).collect()
        };
        let empty = self.empty_secs + self.empty_since.map_or(0.0, |e| (end - e).max(0.0));
        WayFacts {
            fm, bw: bw.to_string(), t_start: start, t_end: end, t_cut: self.t_send_end, levels: lv.into_iter().collect(),
            changes: self.changes.clone(), first: self.first, fails: self.fails.clone(),
            frames: self.answered().0,
            bad: self.answered().1,
            sn: self.rx.as_ref().and_then(|r| r.sn), snr,
            avg_bps: { let (b, s, _) = self.counted(); if s > 0.0 { b as f64 * 8.0 / s } else { 0.0 } },
            queue_empty_pct: (self.send && end > start).then(|| empty * 100.0 / (end - start)),
            unregistered,
        }
    }

    /// The way's max speed result (the receiver's hold rate up to `t` while it runs). A way
    /// this station sent without the receiver's result: the receiver's answers to its frames by
    /// level, unconfirmed.
    fn jump_view(&self, t: f64) -> Option<Jump> {
        let t0 = self.t_start?;
        let mut j = match (&self.bracket, &self.jump) {
            (Some(b), _) => Jump::of(b, None),
            (None, Some(j)) => j.clone(),
            _ if self.send && !self.sent.is_empty() => Jump::of_answers(&self.sent, self.t_end.map(|e| round2(e - t0))),
            _ => return None,
        };
        if !self.send {
            if let Some(f) = j.found {
                let from = t0 + f;
                let end = self.t_end.unwrap_or(t);
                let b0 = self.series.iter().find(|p| p.0 >= from).map_or(self.bytes, |p| p.1);
                j.hold_bps = (end - from > 1.0).then(|| self.bytes.saturating_sub(b0) as f64 * 8.0 / (end - from));
            }
        }
        Some(j)
    }

    fn sample(&mut self, t: f64) {
        if self.active() {
            self.series.push((t, self.bytes));
        }
    }

    /// Bytes and seconds as the receiver counted them (this station's when it receives or no
    /// figures came; then whether they are the receiver's).
    fn counted(&self) -> (u64, f64, bool) {
        if let Some((b, s)) = self.peer {
            return (b, s, true);
        }
        let s = match (self.t_start, self.t_last) {
            (Some(a), Some(b)) => (b - a).max(0.0),
            _ => 0.0,
        };
        (self.bytes, s, !self.send)
    }

    /// The rate over the last `span` s (from the way's start when shorter), bps.
    fn recent_bps(&self, t: f64, span: f64) -> f64 {
        let Some(t0) = self.t_start else { return 0.0 };
        let (ta, ba) = self.series.iter().rev().find(|p| t - p.0 >= span).copied().unwrap_or((t0, 0));
        if t - ta > 0.0 { self.bytes.saturating_sub(ba) as f64 * 8.0 / (t - ta) } else { 0.0 }
    }

    /// The highest rate over `RATE_WINDOW` (the whole time when shorter; never below the
    /// average), bps.
    fn peak(&self) -> f64 {
        let s = &self.series;
        let mut best: f64 = 0.0;
        for (i, &(t, b)) in s.iter().enumerate() {
            if let Some(&(t0, b0)) = s[..i].iter().rev().find(|(t0, _)| t - t0 >= RATE_WINDOW) {
                best = best.max((b - b0) as f64 * 8.0 / (t - t0));
            }
        }
        let (b, secs, _) = self.counted();
        if secs > 0.0 {
            best = best.max(b as f64 * 8.0 / secs);
        }
        best
    }

    fn json(&self, t: f64, top: u32) -> Value {
        let (b, secs, confirmed) = self.counted();
        let avg = if secs > 0.0 { b as f64 * 8.0 / secs } else { 0.0 };
        let mut lv = self.levels.clone();
        if let Some((l, since)) = self.cur {
            *lv.entry(l).or_default() += t - since;
        }
        let (fr, bd) = self.answered();
        let bad_pct = if fr > 0 { json!((bd as f64 * 1000.0 / fr as f64).round() / 10.0) } else { Value::Null };
        json!({
            "label": self.label, "send": self.send, "bytes": b, "secs": round2(secs),
            "avg_bps": avg.round(), "peak_bps": self.peak().round(),
            "ttfb": match (self.t_start, self.t_first) { (Some(a), Some(f)) => json!(round2(f - a)), _ => Value::Null },
            "frames": self.answered().0, "bad": self.answered().1,
            "bad_pct": bad_pct,
            "levels": lv.iter().map(|(l, s)| json!([l, round2(*s)])).collect::<Vec<_>>(),
            "top_level": lv.keys().max(),
            "eff_pct": if top > 0 { json!((avg * 1000.0 / top as f64).round() / 10.0) } else { Value::Null },
            "confirmed": confirmed, "local_bytes": self.bytes,
        })
    }
}

/// Max speed test: one way's search for its highest level, as the receiver found it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Jump {
    /// The level the receiver's S/N predicted, and that S/N (dB).
    predicted: u32,
    snr: f64,
    /// The highest level that carried frames (None: none did).
    best: Option<u32>,
    /// When the search ended, s after the way's start (None: still searching).
    found: Option<f64>,
    /// Each level tried: (level, frames good, frames heard).
    tried: Vec<(u32, u32, u32)>,
    /// The receiver's rate from the end of the search to the end of the way, bps.
    hold_bps: Option<f64>,
    /// How the search ended.
    end: Option<End>,
    /// The receiver's own result (false: the sender's count of the receiver's answers).
    confirmed: bool,
}

/// Levels apart from the prediction at which the note says S/N is not what limits the way.
const JUMP_NOTE_LEVELS: u32 = 2;

impl Jump {
    fn of(b: &Bracket, found: Option<f64>) -> Self {
        Jump { predicted: b.predicted, snr: b.snr, best: b.best, found: found.filter(|_| b.done()), tried: b.tried(),
               hold_bps: None, end: b.end, confirmed: true }
    }

    /// The sender's view: the receiver's answers by level (no prediction; the highest level
    /// whose answers carry), unconfirmed.
    fn of_answers(sent: &BTreeMap<u32, (u32, u32)>, found: Option<f64>) -> Self {
        Jump { predicted: 0, snr: f64::NAN, best: sent.iter().filter(|&(_, &(g, n))| crate::steer::carries(g, n)).map(|(&l, _)| l).max(),
               found, tried: sent.iter().map(|(&l, &(g, n))| (l, g, n)).collect(), hold_bps: None,
               end: found.map(|_| End::WayEnded), confirmed: false }
    }

    /// `jump=P/SNR/BEST/FOUND/HOLD/L:g:n,.../END` (`-`: none).
    fn word(&self) -> String {
        let o = |v: Option<String>| v.unwrap_or_else(|| "-".into());
        format!("jump={}/{:.1}/{}/{}/{}/{}/{}", self.predicted, self.snr, o(self.best.map(|b| b.to_string())),
                o(self.found.map(|f| format!("{f:.1}"))), o(self.hold_bps.map(|h| format!("{h:.0}"))),
                self.tried.iter().map(|(l, g, n)| format!("{l}:{g}:{n}")).collect::<Vec<_>>().join(","),
                o(self.end.map(|e| e.code().to_string())))
    }

    fn parse(v: &str) -> Option<Self> {
        let f: Vec<&str> = v.split('/').collect();
        if f.len() < 6 {
            return None;
        }
        let tried = f[5].split(',').filter(|x| !x.is_empty()).filter_map(|x| {
            let n: Vec<u32> = x.split(':').filter_map(|y| y.parse().ok()).collect();
            (n.len() == 3).then(|| (n[0], n[1], n[2]))
        }).collect();
        Some(Jump { predicted: f[0].parse().ok()?, snr: f[1].parse().ok()?, best: f[2].parse().ok(), found: f[3].parse().ok(),
                    hold_bps: f[4].parse().ok(), tried, end: f.get(6).and_then(|e| End::parse(e)), confirmed: true })
    }

    /// The note when the level that worked and the predicted one are `JUMP_NOTE_LEVELS` apart.
    fn note(&self) -> Option<String> {
        let b = self.best?;
        if self.predicted == 0 || !self.snr.is_finite() {
            return None;
        }
        if b + JUMP_NOTE_LEVELS <= self.predicted {
            Some(format!("the S/N ({:.1} dB) predicts L{} but L{b} was the highest that carried frames: something other than S/N limits it",
                         self.snr, self.predicted))
        } else if self.predicted + JUMP_NOTE_LEVELS <= b {
            Some(format!("L{b} carried frames, above the L{} the S/N ({:.1} dB) predicts: the S/N reads low for this link",
                         self.predicted, self.snr))
        } else {
            None
        }
    }

    fn json(&self, fm: bool, bw: &str) -> Value {
        json!({
            "predicted": (self.predicted > 0).then_some(self.predicted), "snr": self.snr.is_finite().then_some(self.snr),
            "best": self.best, "found_secs": self.found,
            "done": self.found.is_some(), "end": self.end.map(End::code), "confirmed": self.confirmed,
            "best_bps": self.best.map(|b| linkinsight::level_bps(fm, bw, b)),
            "hold_bps": self.hold_bps.map(f64::round),
            "tried": self.tried.iter().map(|&(l, g, n)| json!({"level": l, "good": g, "frames": n})).collect::<Vec<_>>(),
            "note": self.note(),
        })
    }
}

/// Max speed test: the levels the receiver may steer to (the mode's, up to the link's top).
fn jump_chain(fm: bool, bw: &str, unregistered: bool) -> Vec<u32> {
    let mut c = linkinsight::chain(fm, bw);
    if !fm {
        let hz: u32 = bw.trim_end_matches(" Hz").parse().unwrap_or(2300);
        let top = verityrf_modem::listen_sm::top_level(hz);
        let skip = verityrf_modem::listen_sm::not_taken(hz);
        c.retain(|&l| l as i32 <= top && !skip.contains(&(l as i32)));
    }
    if unregistered {
        let top = if fm { verityrf_fm::arq::adapt::UNREGISTERED_TOP as u32 } else { verityrf_modem::listen_sm::UNREGISTERED_TOP as u32 };
        c.retain(|&l| l <= top);
    }
    c
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// `BITRATE (L)  N bps TX|RX` -> (level, tx).
fn parse_bitrate(l: &str) -> Option<(u32, bool)> {
    let a = l.find('(')? + 1;
    let b = l[a..].find(')')? + a;
    Some((l[a..b].parse().ok()?, l.ends_with("TX")))
}

/// The fastest data rate of a link's bandwidth (HF Hz, or FM `narrow` / `wide`), bps.
pub fn top_bps(fm: bool, bw: &str) -> u32 {
    if fm {
        let b = verityrf_fm::level::Bandwidth::parse(bw).unwrap_or(verityrf_fm::level::Bandwidth::Narrow);
        (1..=b.levels())
            .map(|l| b.params(verityrf_fm::level::Record::data(l)).net_bps().round_ties_even() as u32)
            .max()
            .unwrap_or(0)
    } else {
        let hz: u32 = bw.trim_end_matches(" Hz").parse().unwrap_or(2300);
        (1..=17).map(|l| bps(hz, l)).max().unwrap_or(0)
    }
}

// ---- the test in progress ----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Connect,
    Speed,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Connect => "connect",
            Kind::Speed => "speed",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Caller: CONNECT sent, no link yet.
    Calling,
    /// Connection test: on the link until the hold ends.
    Hold,
    /// Caller: SPEED sent, waiting for READY. Listener: waiting for the first line.
    Handshake,
    /// Caller sends / listener receives.
    Upload,
    /// Caller: END written, waiting for the listener's GOT.
    UploadDrain,
    /// Listener sends / caller receives.
    Download,
    /// Listener: END written, waiting for the caller's GOT. Caller: GOT written, waiting for
    /// it to be acknowledged.
    Report,
    /// DISCONNECT (or ABORT) sent.
    Disconnecting,
    /// Listener: the link's data is not a test.
    Other,
    Done,
}

impl Phase {
    fn text(self, caller: bool) -> &'static str {
        match self {
            Phase::Calling => "Calling",
            Phase::Hold => "Connected: holding the link",
            Phase::Handshake if caller => "Connected: asking for the speed test",
            Phase::Handshake => "Connected: waiting for the test request",
            Phase::Upload if caller => "Sending (first half)",
            Phase::Upload => "Receiving (first half)",
            Phase::UploadDrain => "Sending the last data",
            Phase::Download if caller => "Receiving (second half)",
            Phase::Download => "Sending (second half)",
            Phase::Report => "Exchanging results",
            Phase::Disconnecting => "Disconnecting",
            Phase::Other => "Connected (not a test: data discarded)",
            Phase::Done => "Finished",
        }
    }
}

/// One link of a test (the caller's run, or one link a listener serves).
struct Run {
    caller: bool,
    kind: Option<Kind>,
    phase: Phase,
    mycall: String,
    /// The other station.
    peer: String,
    secs: u32,
    fm: bool,
    /// The link's bandwidth (`2300 Hz`, `narrow`), from CONNECTED (until then the setting).
    bw: String,
    /// This station's mode and bandwidth setting (`HF 2300 Hz`, `FM narrow`).
    own: String,
    /// The other station's, from the speed test handshake.
    peer_mode: Option<String>,
    t0: f64,
    t_connect: Option<f64>,
    t_disc: Option<f64>,
    t_abort: Option<f64>,
    t_end: Option<f64>,
    /// When the current phase's wait runs out.
    deadline: Option<f64>,
    /// Connect requests sent: from the runner's notes when it gives them (`calls_noted`),
    /// else one per keying while calling.
    attempts: u32,
    calls_noted: bool,
    /// HF: when the answer was heard (the link's opening frame sent), before CONNECTED.
    t_answer: Option<f64>,
    /// The reported S/N (`SN` lines).
    snr: Vec<(f64, f64)>,
    /// HF: each good frame's reading on the channel's scale ([`linkinsight::channel_snr`]):
    /// (t, dB, a lower bound).
    snc: Vec<(f64, f64, bool)>,
    /// The `SN` lines' smoothing undone, and the last reading not yet given its frame's level.
    unsmooth: linkinsight::Unsmooth,
    sn_read: Option<(f64, f64)>,
    timeline: Vec<(f64, String, &'static str)>,
    /// The end's verdict: (ok, reason), decided before the link is closed.
    verdict: Option<(bool, String)>,
    inbox: Inbox,
    noise: Noise,
    written: u64,
    /// Bytes written when the current way began.
    written0: u64,
    buffer: u64,
    /// Bytes of this station's payload written in the current way.
    sent_payload: u64,
    /// This station stops writing payload at this time.
    send_until: f64,
    /// The bytes of the END line written at the end of the sending time.
    end_len: u64,
    /// FM: when the payload still queued after the sending time is dropped.
    cut_at: Option<f64>,
    ways: [Way; 2],
    samples: Vec<Value>,
    lvl: (Option<u32>, Option<u32>),
    /// This station's transmit levels of the last `LEVEL_SPAN` s: (t, level).
    tx_recent: Vec<(f64, u32)>,
    /// Caller: when the listener's `READY` came.
    t_ready: Option<f64>,
    last_sample: f64,
    /// Not-test data a listener discarded, bytes.
    discarded: u64,
    /// Caller: when everything it sent (its END line too) was acknowledged.
    t_drained: Option<f64>,
    /// The input, transmissions and frames over the test.
    meter: Meter,
    /// The other station sends its measurements (it announced `meas=1`).
    peer_meas: bool,
    /// This station's own figures (as last sent), and the other station's.
    figures: Option<Own>,
    peer_own: Option<Own>,
    /// The receiver's largest lag over the test, s.
    lag_max: Option<f64>,
    /// The CPU while the receiver ran behind.
    lag_cpu: crate::system::LagCpu,
    /// This station's call is registered; the caller's call is (None: not known).
    registered: bool,
    caller_registered: Option<bool>,
    /// Max speed test: asked for (caller), and agreed by both stations.
    jump_asked: bool,
    jump: bool,
}

impl Run {
    /// The S/N readings the max speed test predicts from, (t, dB): HF each good frame's
    /// reading on the channel's scale (the reported `SN` reads low until the link's readings
    /// climb, and each level's reading stops at its own ceiling), FM the reported S/N.
    fn readings(&self) -> Vec<(f64, f64)> {
        if self.fm {
            self.snr.clone()
        } else {
            self.snc.iter().map(|p| (p.0, p.1)).collect()
        }
    }

    fn new(caller: bool, kind: Option<Kind>, mycall: &str, peer: &str, secs: u32, fm: bool, bw: String) -> Self {
        let t = now();
        let (a, b) = if caller {
            (format!("Sent to {peer}"), format!("Received from {peer}"))
        } else {
            (format!("Received from {peer}"), format!("Sent to {peer}"))
        };
        Run {
            caller, kind, phase: if caller { Phase::Calling } else { Phase::Handshake },
            own: label(fm, &bw), peer_mode: None,
            mycall: mycall.into(), peer: peer.into(), secs, fm, bw, t0: t, t_connect: None, t_disc: None,
            t_abort: None, t_end: None, deadline: None, attempts: 0, calls_noted: false, t_answer: None, snr: Vec::new(), snc: Vec::new(),
            unsmooth: Default::default(), sn_read: None, timeline: Vec::new(),
            verdict: None, inbox: Inbox::default(), noise: Noise(t.to_bits() | 1), written: 0, written0: 0,
            buffer: 0, sent_payload: 0, send_until: 0.0, end_len: 0, cut_at: None,
            ways: [Way::new(a, caller), Way::new(b, !caller)], samples: Vec::new(), lvl: (None, None),
            tx_recent: Vec::new(), t_ready: None,
            last_sample: 0.0, discarded: 0, t_drained: None,
            meter: Meter::default(), peer_meas: false, figures: None, peer_own: None, lag_max: None, lag_cpu: Default::default(),
            registered: true, caller_registered: None, jump_asked: false, jump: false,
        }
    }

    fn mark(&mut self, t: f64, text: impl Into<String>, kind: &'static str) {
        self.timeline.push((t, text.into(), kind));
    }

    /// The way data goes now (0: caller to listener, 1: back), if any.
    fn way_now(&self) -> Option<usize> {
        match self.phase {
            Phase::Upload | Phase::UploadDrain => Some(0),
            Phase::Download | Phase::Report => Some(1),
            _ => None,
        }
    }

    /// A speed test's latest end as this station counts it: `CAP_EXTRA` s beyond its time
    /// after `READY` (the caller: received, else CONNECTED; the listener: sent).
    fn cap(&self) -> Option<f64> {
        let from = if self.caller { self.t_ready.or(self.t_connect) } else { self.ways[0].t_start };
        from.map(|c| c + self.secs as f64 + CAP_EXTRA)
    }

    fn sending(&self) -> Option<usize> {
        self.way_now().filter(|&w| self.ways[w].send)
    }

    fn top(&self) -> u32 {
        top_bps(self.fm, &self.bw)
    }

    /// Each way's insight (the ways that have started).
    fn insights(&self, t: f64) -> Vec<(WayFacts, linkinsight::WayInsight)> {
        let unreg = self.caller_registered == Some(false);
        self.ways.iter().filter(|w| w.active()).map(|w| {
            let f = w.facts(t, self.fm, &self.bw, &self.readings(), unreg);
            let i = linkinsight::way(&f);
            (f, i)
        }).collect()
    }

    /// The suggestions from both stations' figures.
    fn suggestions(&self, ins: &[(WayFacts, linkinsight::WayInsight)]) -> Vec<linkinsight::Suggestion> {
        let act: Vec<&Way> = self.ways.iter().filter(|w| w.active()).collect();
        let views: Vec<WayView> = act.iter().zip(ins).filter(|(w, _)| w.t_end.is_some())
            .map(|(w, (_, i))| WayView { ours: w.send, rx: w.rx.as_ref(), insight: i, label: &w.label, answered: w.answered() }).collect();
        linkinsight::suggest(self.fm, &self.bw, self.figures.as_ref(), self.peer_own.as_ref(), &views)
    }

    fn json(&self, t: f64) -> Value {
        let top = self.top();
        let sn: Vec<f64> = self.snr.iter().map(|p| p.1).collect();
        let snr = if sn.is_empty() {
            Value::Null
        } else {
            json!({"avg": (sn.iter().sum::<f64>() / sn.len() as f64 * 10.0).round() / 10.0,
                   "min": sn.iter().cloned().fold(f64::INFINITY, f64::min),
                   "max": sn.iter().cloned().fold(f64::NEG_INFINITY, f64::max), "n": sn.len()})
        };
        let speed = self.kind == Some(Kind::Speed);
        let ins = if speed { self.insights(t) } else { Vec::new() };
        let mut ways: Vec<Value> = Vec::new();
        if speed {
            let mut k = 0;
            for w in &self.ways {
                let mut j = w.json(t, top);
                if w.active() {
                    let (f, i) = &ins[k];
                    k += 1;
                    if let (Some(o), Value::Object(m)) = (j.as_object_mut(), i.json(self.fm, &self.bw)) {
                        o.extend(m);
                        o.insert("rx".into(), w.rx.as_ref().map(rx_json).unwrap_or(Value::Null));
                        o.insert("rx_by".into(), json!(if w.send { "other" } else { "this" }));
                        let mut lv: Vec<Value> = f.first.map(|l| vec![json!([round2(f.t_start), l])]).unwrap_or_default();
                        lv.extend(f.changes.iter().map(|c| json!([round2(c.0), c.2])));
                        o.insert("chart".into(), json!({"t0": round2(f.t_start), "t1": round2(f.t_end), "lv": lv,
                            "sn": f.snr.iter().map(|p| json!([round2(p.0), p.1])).collect::<Vec<_>>()}));
                        o.insert("queue_empty_pct".into(), json!(f.queue_empty_pct.map(|v| (v * 10.0).round() / 10.0)));
                        o.insert("jump".into(), w.jump_view(t).filter(|_| self.jump).map_or(Value::Null, |j| j.json(self.fm, &self.bw)));
                    }
                }
                ways.push(j);
            }
        }
        let done = self.phase == Phase::Done || self.ways.iter().all(|w| w.t_end.is_some());
        let suggestions: Vec<Value> = if speed && done { self.suggestions(&ins).iter().map(|s| s.json()).collect() } else { Vec::new() };
        json!({
            "caller": self.caller, "kind": self.kind.map(Kind::name), "phase": self.phase.text(self.caller),
            "done": self.phase == Phase::Done, "mycall": self.mycall, "peer": self.peer, "secs": self.secs,
            "mode": if self.fm { "fm" } else { "hf" }, "bw": self.bw, "top_bps": top, "t0": self.t0,
            "own_mode": self.own, "peer_mode": self.peer_mode,
            "mismatch": self.peer_mode.as_ref().filter(|p| **p != self.own)
                .map(|p| format!("the other station is on {p}, this one on {}", self.own)),
            "t_connect": self.t_connect, "t_disc": self.t_disc, "t_end": self.t_end,
            "connect_secs": self.t_connect.map(|c| round2(c - self.t0)),
            "attempts": self.attempts, "t_answer": self.t_answer, "snr": snr,
            "timeline": self.timeline.iter().map(|(t, x, k)| json!({"t": t, "text": x, "kind": k})).collect::<Vec<_>>(),
            "samples": if speed { json!(self.samples) } else { json!([]) },
            "ways": if speed { ways } else { Vec::new() },
            "suggestions": suggestions,
            "level_need_db": linkinsight::chain(self.fm, &self.bw).iter().map(|&l| linkinsight::need_db(self.fm, &self.bw, l)).collect::<Vec<_>>(),
            "level_bps": linkinsight::chain(self.fm, &self.bw).iter().map(|&l| linkinsight::level_bps(self.fm, &self.bw, l)).collect::<Vec<_>>(),
            "own": self.figures.as_ref().map(own_json), "peer_own": self.peer_own.as_ref().map(own_json),
            "meas": self.peer_meas, "jump": self.jump, "jump_asked": self.jump_asked,
            "ok": self.verdict.as_ref().map(|v| v.0), "reason": self.verdict.as_ref().map(|v| v.1.clone()),
            "discarded": self.discarded,
        })
    }
}

/// Settings changed for a test, restored when it ends.
struct Saved {
    mycalls: Vec<String>,
    listen: bool,
    set_mycalls: Vec<String>,
    set_listen: bool,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Role {
    Idle,
    Caller,
    Listener,
}

struct Driver {
    hub: Arc<Hub>,
    engine: Arc<dyn HostEngine>,
    tuning: Arc<Tuning>,
    publish: Box<dyn Fn(Arc<str>) + Send>,
    snap: Arc<Mutex<Option<Arc<str>>>>,
    tx: Sender<Ev>,
    role: Role,
    run: Option<Run>,
    /// The last caller run (kept for the page after it ends).
    last: Option<Value>,
    saved: Option<Saved>,
    heard: Vec<Value>,
    armed_at: Option<f64>,
    listen_call: String,
    error: String,
    /// When `error` was set (it is shown for `ERROR_SHOWN` s).
    error_at: f64,
    dirty: bool,
    last_pub: f64,
    /// The last control bursts' frequency offsets heard (a link's setup before its test).
    ctl_offsets: std::collections::VecDeque<crate::offset::Sample>,
    /// The last `SN` heard with no run (a listener's link setup), for the run that follows.
    pre_sn: Option<f64>,
}

impl Driver {
    fn new(hub: Arc<Hub>, engine: Arc<dyn HostEngine>, tuning: Arc<Tuning>, publish: Box<dyn Fn(Arc<str>) + Send>,
           snap: Arc<Mutex<Option<Arc<str>>>>, tx: Sender<Ev>) -> Self {
        Driver { hub, engine, tuning, publish, snap, tx, role: Role::Idle, run: None, last: None, saved: None,
                 heard: Vec::new(), armed_at: None, listen_call: String::new(), error: String::new(),
                 error_at: 0.0, dirty: true, last_pub: 0.0, ctl_offsets: Default::default(), pre_sn: None }
    }

    fn run(mut self, rx: Receiver<Ev>, stop: Arc<AtomicBool>) {
        while !stop.load(Ordering::Relaxed) {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(ev) => self.on(ev),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.tick(now());
            self.publish_now(false);
        }
        self.end_all("the status port stopped");
    }

    fn fm(&self) -> bool {
        self.hub.host().fm
    }

    /// The call a test uses: the first call set.
    fn our_call(&self) -> Option<String> {
        self.hub.host().mycalls.first().cloned()
    }

    /// Run a host command as an internal client (shown in the log as from the client).
    fn host(&self, line: &str) {
        self.hub.logline(">", line, now());
        let mut out = HubOut(self.hub.clone());
        let mut eng = self.engine.control();
        self.hub.host().command(line, eng.as_mut(), &mut out);
    }

    fn write(&self, run: &mut Run, d: &[u8]) {
        let hex: String = d.iter().take(64).map(|b| format!("{b:02x}")).collect();
        self.hub.logline("D>", &format!("{} {hex}", d.len()), now());
        self.engine.write(d);
        run.written += d.len() as u64;
    }

    /// Why a test cannot start now (None: it can).
    fn refusal(&self) -> Option<String> {
        let st = self.hub.status();
        if st.cmd_client {
            return Some(format!("a client is connected to the command port ({}): close it first (VarAC, PAT or the like); the test drives the modem itself",
                                st.cmd_peer.unwrap_or_default()));
        }
        if st.state != "idle" {
            return Some("the modem has a call or a link in progress: wait until it is idle".into());
        }
        if self.tuning.busy() {
            return Some("a tune or PTT test is on".into());
        }
        if self.our_call().is_none() {
            return Some("no call to test with: set a call (Settings → Station, Calls at start)".into());
        }
        None
    }

    /// Set the calls (when none are set: this station's call) and listening for a test.
    fn take_settings(&mut self, call: &str, listen: Option<bool>) {
        let mut h = self.hub.host();
        let before = (h.mycalls.clone(), h.listen);
        if h.mycalls.is_empty() {
            h.mycalls = vec![call.to_string()];
        }
        if let Some(l) = listen {
            h.listen = l;
        }
        self.saved = Some(Saved { mycalls: before.0, listen: before.1, set_mycalls: h.mycalls.clone(),
                                  set_listen: h.listen });
        drop(h);
        self.engine.control().wake();
    }

    fn restore(&mut self) {
        let Some(s) = self.saved.take() else { return };
        let mut h = self.hub.host();
        if h.mycalls == s.set_mycalls {
            h.mycalls = s.mycalls;
        }
        if h.listen == s.set_listen {
            h.listen = s.listen;
        }
        drop(h);
        self.engine.control().wake();
    }

    fn on(&mut self, ev: Ev) {
        match ev {
            Ev::Cmd(v, reply) => self.command(&v, reply),
            Ev::Line(t, dir, text) if dir == "<" => self.line(t, &text),
            Ev::Line(..) => {}
            Ev::Data(t, d) => self.data(t, &d),
            Ev::Light { tx, data, red, light, name } => {
                if let Some(r) = self.run.as_mut() {
                    if let Some(w) = r.way_now() {
                        let ltx = r.lvl.0;
                        let way = &mut r.ways[w];
                        // the receiver's answers to this station's data: an ACK, a partial one, or
                        // a NACK
                        if way.send && !tx && matches!(light, "ACK" | "NACK") && (r.phase == Phase::Upload || r.phase == Phase::Download
                                                                                    || r.phase == Phase::UploadDrain) {
                            way.acks += 1;
                            let bad = red || name.contains("(1st)") || name.contains("(2nd)");
                            if bad {
                                way.nacks += 1;
                                way.fails.push(now());
                            }
                            if let Some(l) = way.tx_level.take() {
                                let e = way.sent.entry(l).or_default();
                                e.1 += 1;
                                e.0 += !bad as u32;
                            }
                            self.dirty = true;
                        }
                        if data && tx && way.send {
                            way.tx_level = ltx.or(way.tx_level);
                        }
                        if data && way.send == tx {
                            way.frames += 1;
                            way.bad += red as u32;
                            if red && !way.send {
                                way.fails.push(now());
                            }
                            self.dirty = true;
                        }
                    }
                }
            }
            Ev::Edges(t, head, tail) => {
                if let Some(r) = self.run.as_mut() {
                    if r.t_connect.is_some() {
                        r.meter.edge(t, head, tail);
                    }
                }
            }
            Ev::Frame(t, level, p, i) => {
                if let Some(r) = self.run.as_mut() {
                    if r.t_connect.is_some() {
                        r.meter.frame(t, level, &p, &i);
                    }
                }
            }
            Ev::Calling(t, n) => {
                if let Some(r) = self.run.as_mut().filter(|r| r.caller && r.phase == Phase::Calling) {
                    r.calls_noted = true;
                    if n > r.attempts {
                        r.attempts = n;
                        if n > 1 {
                            r.mark(t, format!("Connect request repeated (attempt {n})"), "info");
                        }
                        self.dirty = true;
                    }
                }
            }
            Ev::Offset(o) => {
                if o.kind == crate::offset::Kind::Control {
                    self.ctl_offsets.push_back(o);
                    if self.ctl_offsets.len() > crate::offset::KEEP_N {
                        self.ctl_offsets.pop_front();
                    }
                }
                if let Some(r) = self.run.as_mut() {
                    if r.t_connect.is_some() {
                        r.meter.offsets.push(o);
                    }
                }
            }
        }
    }

    fn command(&mut self, v: &Value, reply: Reply) {
        match v["cmd"].as_str().unwrap_or("") {
            "test_listen" if v["on"].as_bool().unwrap_or(true) => {
                if self.role == Role::Listener {
                    reply.send(true, &format!("waiting for tests to {}", self.listen_call));
                    return;
                }
                if self.role == Role::Caller {
                    return self.refuse(reply, "a test is running");
                }
                if let Some(why) = self.refusal() {
                    return self.refuse(reply, &why);
                }
                let call = self.our_call().unwrap_or_default();
                self.take_settings(&call, Some(true));
                self.listen_call = self.hub.host().mycalls.join(" ");
                self.role = Role::Listener;
                self.armed_at = Some(now());
                self.error.clear();
                self.tap(true);
                self.hub.note(&format!("tests: waiting for tests to {}", self.listen_call));
                self.dirty = true;
                reply.send(true, &format!("waiting for tests to {}", self.listen_call));
            }
            "test_listen" | "test_stop" => {
                let t = match self.role {
                    Role::Listener => {
                        self.disarm("stopped");
                        "stopped waiting for tests"
                    }
                    Role::Caller => {
                        self.stop_caller(now(), STOPPED);
                        "stopping the test"
                    }
                    Role::Idle => "no test running",
                };
                reply.send(true, t);
            }
            "test_run" => {
                if self.role != Role::Idle {
                    return self.refuse(reply, if self.role == Role::Listener {
                        "waiting for tests: stop that first"
                    } else {
                        "a test is running"
                    });
                }
                let kind = match v["kind"].as_str() {
                    Some("connect") => Kind::Connect,
                    Some("speed") => Kind::Speed,
                    _ => return self.refuse(reply, "kind: connect or speed"),
                };
                let target = v["target"].as_str().unwrap_or("").trim().to_uppercase();
                if !valid_call(&target) {
                    return self.refuse(reply, &format!("{target:?} is not a valid call"));
                }
                if let Some(why) = self.refusal() {
                    return self.refuse(reply, &why);
                }
                let call = self.our_call().unwrap_or_default();
                if call == target {
                    return self.refuse(reply, "the other station's call is this station's own");
                }
                let secs = (v["secs"].as_f64().unwrap_or(60.0).round() as u32).clamp(SECS_MIN, SECS_MAX);
                let (fm, bw) = {
                    let h = self.hub.host();
                    (h.fm, if h.fm { h.fm_bw.clone() } else { format!("{} Hz", h.bw) })
                };
                self.take_settings(&call, None);
                let mut r = Run::new(true, Some(kind), &call, &target, secs, fm, bw);
                r.jump_asked = kind == Kind::Speed && v["jump"].as_bool().unwrap_or(false);
                r.mark(r.t0, format!("Connect request to {target} sent (as {call})"), "info");
                r.deadline = Some(r.t0 + CALL_MAX);
                self.run = Some(r);
                self.last = None;
                self.role = Role::Caller;
                self.error.clear();
                if kind == Kind::Speed {
                    self.tap(true);
                }
                self.host(&format!("CONNECT {call} {target}"));
                self.dirty = true;
                let what = match kind {
                    Kind::Speed if self.run.as_ref().is_some_and(|r| r.jump_asked) => "max speed",
                    Kind::Speed => "speed",
                    Kind::Connect => "connection",
                };
                reply.send(true, &format!("{what} test to {target} as {call}"));
            }
            _ => {}
        }
    }

    fn refuse(&mut self, reply: Reply, why: &str) {
        let t = format!("test refused: {why}");
        self.hub.note(&t);
        self.error = why.to_string();
        self.error_at = now();
        self.dirty = true;
        reply.send(false, &t);
    }

    /// Received link data to the driver (on) or the data port (off).
    fn tap(&self, on: bool) {
        if on {
            let t = Mutex::new(self.tx.clone());
            self.hub.set_tap(Some(Box::new(move |d: &[u8]| {
                let _ = t.lock().unwrap().send(Ev::Data(now(), d.to_vec()));
            })));
        } else {
            self.hub.set_tap(None);
        }
    }

    fn disarm(&mut self, why: &str) {
        if let Some(mut r) = self.run.take() {
            if r.phase != Phase::Done {
                r.verdict.get_or_insert((false, format!("waiting for tests {why}")));
                self.host("DISCONNECT");
                self.finish_served(now(), r);
            }
        }
        self.tap(false);
        self.restore();
        self.role = Role::Idle;
        self.armed_at = None;
        self.hub.note(&format!("tests: waiting for tests {why}"));
        self.dirty = true;
    }

    fn end_all(&mut self, why: &str) {
        match self.role {
            Role::Listener => self.disarm(why),
            Role::Caller => {
                if let Some(r) = self.run.as_ref() {
                    if r.phase != Phase::Done {
                        self.host(if r.t_connect.is_some() { "DISCONNECT" } else { "ABORT" });
                    }
                }
                self.tap(false);
                self.restore();
            }
            Role::Idle => {}
        }
    }

    /// The caller ends its test: `DISCONNECT` (or `ABORT` while calling), the verdict kept.
    fn stop_caller(&mut self, t: f64, why: &str) {
        let Some(r) = self.run.as_mut() else { return };
        if matches!(r.phase, Phase::Done | Phase::Disconnecting) {
            if r.phase == Phase::Disconnecting && why == STOPPED && r.t_abort.is_none() {
                r.t_abort = Some(t);
                r.mark(t, "Stopped again: ABORT sent", "fail");
                r.deadline = Some(t + ABORT_WAIT);
                self.host("ABORT");
            }
            return;
        }
        let why = if why == STOPPED && r.t_connect.is_none() { "cancelled by the user before connecting" } else { why };
        r.verdict.get_or_insert((false, why.to_string()));
        if why != STOPPED || r.t_connect.is_some() {
            r.mark(t, format!("Stopping: {why}"), "fail");
        }
        if r.phase == Phase::Calling {
            r.mark(t, "Call cancelled (ABORT)", "fail");
            r.phase = Phase::Disconnecting;
            r.t_abort = Some(t);
            r.deadline = Some(t + ABORT_WAIT);
            self.host("ABORT");
        } else {
            self.disconnect(t);
            if why == STOPPED {
                if let Some(r) = self.run.as_mut() {
                    r.deadline = Some(t + STOP_WAIT);
                }
            }
        }
        self.dirty = true;
    }

    fn disconnect(&mut self, t: f64) {
        let Some(r) = self.run.as_mut() else { return };
        r.mark(t, "Disconnect sent", "info");
        r.phase = Phase::Disconnecting;
        r.t_disc = Some(t);
        r.deadline = Some(t + DISC_WAIT);
        self.host("DISCONNECT");
        self.dirty = true;
    }

    fn line(&mut self, t: f64, text: &str) {
        let w: Vec<&str> = text.split(' ').collect();
        if self.role == Role::Listener && self.run.is_none() && w[0] == "CONNECTED" && w.len() >= 3 {
            // a link to this station's call: a test (or not) to serve
            let peer = w[1].to_string();
            let fm = self.fm();
            let bw = bw_of(fm, w.last().copied().unwrap_or(""));
            let mut r = Run::new(false, None, w[2], &peer, 0, fm, bw.clone());
            r.t_connect = Some(t);
            if let Some(v) = self.pre_sn.take() {
                r.unsmooth.reading(v);
            }
            self.begin_meter(&mut r);
            r.mark(t, format!("Connected: {peer} called {} ({})", w[2], label(fm, &bw)), "ok");
            self.run = Some(r);
            self.dirty = true;
            return;
        }
        if self.run.is_none() && w[0] == "SN" {
            self.pre_sn = w.get(1).and_then(|x| x.parse::<f64>().ok());
        }
        let Some(r) = self.run.as_mut() else { return };
        self.dirty = true;
        if w[0] == "PTT" && r.t_connect.is_some() {
            r.meter.ptt(t, w.get(1) == Some(&"ON"));
        }
        match w[0] {
            "PTT" if w.get(1) == Some(&"ON") && r.phase == Phase::Calling && !r.calls_noted && r.t_answer.is_none() => {
                r.attempts += 1;
                if r.attempts > 1 {
                    r.mark(t, format!("Connect request repeated (attempt {})", r.attempts), "info");
                }
            }
            // HF: the caller's first burst after hearing the answer opens the link
            "UNENCRYPTED" | "ENCRYPTED" if !r.fm && r.caller && r.phase == Phase::Calling && r.t_answer.is_none() => {
                r.t_answer = Some(t);
                let att = r.attempts.max(1);
                r.mark(t, format!("{} answered (after {} attempt{}): opening the link", r.peer, att,
                                  if att == 1 { "" } else { "s" }), "info");
            }
            "CONNECTED" if r.caller && r.phase == Phase::Calling && w.len() >= 3 => {
                r.t_connect = Some(t);
                let mut m = Meter::default();
                m.begin(&self.engine);
                r.meter = m;
                if let Some(l) = self.engine.rx_lag() {
                    l.take_peak();
                }
                r.registered = true;
                r.caller_registered = Some(true);
                r.bw = bw_of(r.fm, w.last().copied().unwrap_or(""));
                let att = r.attempts.max(1);
                r.attempts = att;
                r.mark(t, format!("Answered: connected to {} after {:.1} s, {} attempt{} ({})", r.peer, t - r.t0, att,
                                  if att == 1 { "" } else { "s" }, label(r.fm, &r.bw)), "ok");
                match r.kind {
                    Some(Kind::Connect) => {
                        r.phase = Phase::Hold;
                        r.deadline = Some(t + HOLD_SECS);
                    }
                    _ => {
                        r.phase = Phase::Handshake;
                        r.deadline = Some(t + handshake_secs(r.fm));
                        let l = format!("{HELLO} SPEED {} {} meas={MEAS} reg={}{}\n", r.secs, hs_mode(&r.own), r.registered as u8,
                                        if r.jump_asked { " jump=1" } else { "" });
                        let mut run = self.run.take().unwrap();
                        self.write(&mut run, l.as_bytes());
                        run.mark(t, format!("{} test request sent ({} s)", if run.jump_asked { "Max speed" } else { "Speed" }, run.secs), "info");
                        self.run = Some(run);
                    }
                }
            }
            "DISCONNECTED" => {
                let mut run = self.run.take().unwrap();
                run.t_end = Some(t);
                if run.caller {
                    self.caller_ended(t, run);
                } else {
                    run.mark(t, "Disconnected", "info");
                    self.finish_served(t, run);
                }
            }
            "SN" => {
                if let Some(v) = w.get(1).and_then(|x| x.parse::<f64>().ok()) {
                    r.snr.push((t, v));
                    r.sn_read = Some((t, r.unsmooth.reading(v)));
                }
            }
            "BITRATE" => {
                if let Some((l, tx)) = parse_bitrate(text) {
                    if tx {
                        r.lvl.0 = Some(l);
                        r.tx_recent.retain(|p| t - p.0 < LEVEL_SPAN);
                        r.tx_recent.push((t, l));
                    } else {
                        r.lvl.1 = Some(l);
                        // HF: the frame's reading on the channel's scale
                        if let Some((ts, v)) = r.sn_read.take().filter(|_| !r.fm) {
                            let hz = r.bw.trim_end_matches(" Hz").parse().unwrap_or(2300);
                            let (c, low) = linkinsight::channel_snr(hz, l, v);
                            r.snc.push((ts, round2(c), low));
                        }
                    }
                    if let Some(wi) = r.way_now() {
                        let way = &mut r.ways[wi];
                        if way.send == tx {
                            way.level(t, l);
                        }
                    }
                }
            }
            "BUFFER" => {
                if let Some(n) = w.get(1).and_then(|x| x.parse::<u64>().ok()) {
                    r.buffer = n;
                    // the caller's report is acknowledged: disconnect now
                    if r.caller && r.phase == Phase::Report && n == 0 {
                        r.deadline = Some(t);
                    }
                    if r.caller && r.phase == Phase::UploadDrain && n == 0 {
                        r.t_drained.get_or_insert(t);
                    }
                    if let Some(wi) = r.sending() {
                        let acked = r.written.saturating_sub(n).saturating_sub(r.written0);
                        let until = r.send_until;
                        let way = &mut r.ways[wi];
                        if acked > way.bytes {
                            way.add(t, acked - way.bytes);
                        }
                        if t < until {
                            way.queue(t, n == 0);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The caller's link (or call) ended: the verdict.
    fn caller_ended(&mut self, t: f64, mut r: Run) {
        self.hub.steer.set(None);
        let was = r.phase;
        r.phase = Phase::Done;
        for w in r.ways.iter_mut() {
            if w.active() {
                w.close_level(t);
            }
        }
        self.final_stats(t, &mut r);
        let verdict = match (r.verdict.clone(), was) {
            (_, Phase::Calling) if r.t_connect.is_none() && r.t_answer.is_some() => {
                let att = r.attempts.max(1);
                r.mark(t, format!("{} answered but the link did not open", r.peer), "fail");
                (false, format!("{} answered (after {} attempt{}) but the link did not open: it did not hear this station's frames after its answer. Check this station's transmit level (overdriven audio distorts the faster frames) and the two radios' frequency offset",
                                r.peer, att, if att == 1 { "" } else { "s" }))
            }
            (_, Phase::Calling) if r.t_connect.is_none() => {
                r.mark(t, format!("No answer from {} after {} attempt{}", r.peer, r.attempts.max(1),
                                  if r.attempts == 1 { "" } else { "s" }), "fail");
                (false, format!("no answer from {} after {} attempt{}: is it listening for that call, in range, and on the same mode ({}{})?",
                                r.peer, r.attempts.max(1), if r.attempts == 1 { "" } else { "s" }, r.own,
                                if r.fm { "" } else { "; a different bandwidth may still connect" }))
            }
            (Some(v), Phase::Disconnecting) => {
                r.mark(t, format!("Disconnected after {:.1} s", t - r.t_disc.or(r.t_abort).unwrap_or(t)),
                       if v.0 { "ok" } else { "info" });
                v
            }
            (Some(v), _) => {
                r.mark(t, "Disconnected", "info");
                v
            }
            (None, p) => {
                r.mark(t, "The link ended before this station disconnected", "fail");
                (false, format!("the link ended while {} (the other station disconnected or the link was lost)",
                                p.text(true).to_lowercase()))
            }
        };
        if verdict.0 {
            r.mark(t, "Passed", "ok");
        }
        r.verdict = Some(verdict);
        let v = r.json(t);
        self.hub.note(&format!("tests: {} test to {}: {}", r.kind.map(Kind::name).unwrap_or(""), r.peer,
                               if r.verdict.as_ref().unwrap().0 { "passed".to_string() } else { format!("failed: {}", r.verdict.as_ref().unwrap().1) }));
        self.last = Some(v);
        self.run = None;
        self.role = Role::Idle;
        self.tap(false);
        self.restore();
        self.dirty = true;
    }

    /// A link the listener served has ended: into the list.
    fn finish_served(&mut self, t: f64, mut r: Run) {
        self.hub.steer.set(None);
        let was = r.phase;
        r.phase = Phase::Done;
        r.t_end.get_or_insert(t);
        for w in r.ways.iter_mut() {
            if w.active() {
                w.close_level(t);
            }
        }
        self.final_stats(t, &mut r);
        if r.kind.is_none() && r.discarded == 0 {
            r.kind = Some(Kind::Connect);
        }
        let v = match (r.verdict.clone(), r.kind, was) {
            (Some(v), _, _) => v,
            (None, Some(Kind::Connect), _) => (true, format!("connected for {:.1} s", t - r.t_connect.unwrap_or(t))),
            (None, Some(Kind::Speed), Phase::Report | Phase::Done) => (true, "speed test completed".into()),
            (None, Some(Kind::Speed), p) => (false, format!("the link ended while {}", p.text(false).to_lowercase())),
            (None, None, _) => (false, format!("not a test: {} bytes discarded", r.discarded)),
        };
        r.verdict = Some(v);
        let j = r.json(t);
        self.heard.insert(0, j);
        self.heard.truncate(HEARD_KEEP);
        self.run = None;
        self.dirty = true;
    }

    fn data(&mut self, t: f64, d: &[u8]) {
        let Some(mut r) = self.run.take() else { return };
        r.inbox.push(d);
        self.dirty = true;
        if r.caller {
            self.caller_data(t, &mut r);
        } else {
            self.listener_data(t, &mut r);
        }
        self.run = Some(r);
    }

    fn caller_data(&mut self, t: f64, r: &mut Run) {
        loop {
            match r.phase {
                Phase::Handshake => match r.inbox.line() {
                    Ok(Some(l)) if l.starts_with(&format!("{HELLO} READY")) => {
                        r.mark(t, format!("{} is ready: sending for {} s", r.peer, r.secs / 2), "ok");
                        peer_mode(t, r, &l, 2);
                        r.peer_meas = linkmeter::words(&l).contains_key("meas");
                        if r.jump_asked {
                            r.jump = linkmeter::words(&l).get("jump").is_some_and(|v| v == "1");
                            if r.jump {
                                r.mark(t, "Max speed test: each receiver steers the sender to the level its S/N supports, then up while frames pass and down while they fail", "info");
                            } else {
                                r.mark(t, format!("{} runs a VerityRF without the max speed test: the normal speed test runs", r.peer), "warn");
                            }
                        }
                        r.t_ready = Some(t);
                        self.begin_send(t, r, 0, r.secs as f64 / 2.0);
                    }
                    Ok(None) => return,
                    _ => {
                        r.inbox.buf.clear();
                        return;
                    }
                },
                Phase::Upload | Phase::UploadDrain => match r.inbox.line_max(LINE_MAX) {
                    Ok(Some(l)) if l.starts_with(&format!("{HELLO} GOT ")) => {
                        let f: Vec<&str> = l.split(' ').collect();
                        let b = f.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
                        let s = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0.0);
                        r.ways[0].peer = Some((b, s));
                        r.ways[0].close_level(t);
                        take_peer(r, 0, &l);
                        r.mark(t, format!("{} received {b} bytes in {s:.1} s; receiving for {} s", r.peer, r.secs / 2), "ok");
                        r.phase = Phase::Download;
                        // the listener starts sending once it has all of the caller's
                        r.ways[1].start(r.t_drained.unwrap_or(t).min(t));
                        if let Some(l) = r.lvl.1 {
                            r.ways[1].level(t, l);
                        }
                        r.deadline = Some(t + r.secs as f64 / 2.0 + STEP_GRACE);
                    }
                    Ok(None) => return,
                    _ => {
                        r.inbox.buf.clear();
                        return;
                    }
                },
                Phase::Download => {
                    let (n, end) = r.inbox.payload();
                    r.ways[1].add(t, n);
                    if !end {
                        return;
                    }
                    r.phase = Phase::Report;
                    let w = &mut r.ways[1];
                    w.close_level(t);
                    let (b, s, _) = w.counted();
                    r.mark(t, format!("Received {b} bytes from {} in {s:.1} s", r.peer), "ok");
                    let l = self.got_line(t, r, 1, b, s);
                    self.write(r, l.as_bytes());
                    r.deadline = Some(t + REPORT_WAIT);
                }
                Phase::Report => {
                    // the END line: bytes sent and the other station's own figures
                    match r.inbox.line_max(LINE_MAX) {
                        Ok(None) => return,
                        Ok(Some(l)) => {
                            if r.peer_meas {
                                let kv = linkmeter::words(&l);
                                r.peer_own = Some(Own::parse(&kv));
                                if let Some(q) = kv.get("q").and_then(|v| v.parse().ok()) {
                                    r.ways[1].drained_from(q);
                                }
                                r.ways[1].peer_acks = acks_of(&kv);
                                if kv.contains_key("fr") {
                                    r.ways[0].rx = Some(RxStats::parse(&kv));
                                }
                            }
                        }
                        Err(()) => {}
                    }
                    r.inbox.buf.clear();
                    return;
                }
                _ => {
                    r.inbox.buf.clear();
                    return;
                }
            }
        }
    }

    fn listener_data(&mut self, t: f64, r: &mut Run) {
        loop {
            match r.phase {
                Phase::Handshake => match r.inbox.line() {
                    Ok(Some(l)) if l.starts_with(&format!("{HELLO} SPEED ")) => {
                        let secs = l.split(' ').nth(2).and_then(|x| x.parse::<u32>().ok()).unwrap_or(60)
                            .clamp(SECS_MIN, SECS_MAX);
                        r.kind = Some(Kind::Speed);
                        r.secs = secs;
                        r.mark(t, format!("Speed test request from {} ({secs} s): receiving", r.peer), "ok");
                        peer_mode(t, r, &l, 3);
                        let kv = linkmeter::words(&l);
                        r.peer_meas = kv.contains_key("meas");
                        r.caller_registered = kv.get("reg").map(|v| v == "1");
                        r.jump = kv.get("jump").is_some_and(|v| v == "1");
                        r.jump_asked = r.jump;
                        if r.jump {
                            r.mark(t, "Max speed test: each receiver steers the sender to the level its S/N supports, then up while frames pass and down while they fail", "info");
                        }
                        self.write(r, format!("{HELLO} READY {} meas={MEAS}{}\n", hs_mode(&r.own), if r.jump { " jump=1" } else { "" }).as_bytes());
                        r.phase = Phase::Upload;
                        r.ways[0].start(t);
                        if let Some(l) = r.lvl.1 {
                            r.ways[0].level(t, l);
                        }
                    }
                    Ok(None) => return,
                    _ => {
                        r.phase = Phase::Other;
                        r.mark(t, "Data that is not a test: discarded", "info");
                    }
                },
                Phase::Upload => {
                    let (n, end) = r.inbox.payload();
                    r.ways[0].add(t, n);
                    if !end {
                        return;
                    }
                    match r.inbox.line_max(LINE_MAX) {
                        Ok(None) => {
                            // the END line is not complete: wait for its end
                            let mut b = MARK.to_vec();
                            b.append(&mut r.inbox.buf);
                            r.inbox.buf = b;
                            return;
                        }
                        Ok(Some(l)) if r.peer_meas => {
                            let kv = linkmeter::words(&l);
                            r.peer_own = Some(Own::parse(&kv));
                            if let Some(q) = kv.get("q").and_then(|v| v.parse().ok()) {
                                r.ways[0].sample(t);
                                r.ways[0].drained_from(q);
                            }
                            r.ways[0].peer_acks = acks_of(&kv);
                        }
                        _ => {}
                    }
                    let w = &mut r.ways[0];
                    w.close_level(t);
                    let (b, s, _) = w.counted();
                    // a first way that drained long shortens the second, so that it and its drain
                    // end before the test's cap
                    let secs = second_way_secs(r.secs, r.ways[0].t_start, t);
                    let short = if secs < r.secs as f64 / 2.0 { " (the first way's drain took the rest of the test's time)" } else { "" };
                    r.mark(t, format!("Received {b} bytes from {} in {s:.1} s: sending for {secs:.0} s{short}", r.peer), "ok");
                    let l = self.got_line(t, r, 0, b, s);
                    self.write(r, l.as_bytes());
                    self.begin_send(t, r, 1, secs);
                }
                Phase::Report => match r.inbox.line_max(LINE_MAX) {
                    Ok(Some(l)) if l.starts_with(&format!("{HELLO} GOT ")) => {
                        let f: Vec<&str> = l.split(' ').collect();
                        let b = f.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
                        let s = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(0.0);
                        r.ways[1].peer = Some((b, s));
                        take_peer(r, 1, &l);
                        r.mark(t, format!("{} received {b} bytes in {s:.1} s", r.peer), "ok");
                        r.verdict = Some((true, "speed test completed".into()));
                        r.inbox.buf.clear();
                        return;
                    }
                    Ok(None) => return,
                    _ => {
                        r.inbox.buf.clear();
                        return;
                    }
                },
                Phase::Other => {
                    r.discarded += r.inbox.buf.len() as u64;
                    r.inbox.buf.clear();
                    return;
                }
                _ => {
                    r.inbox.buf.clear();
                    return;
                }
            }
        }
    }

    /// At the end of a speed test: this station's own figures, and its figures of a way it
    /// received that were not taken yet.
    fn final_stats(&self, t: f64, r: &mut Run) {
        if r.kind != Some(Kind::Speed) || r.t_connect.is_none() {
            return;
        }
        r.meter.read(self.engine.input(), self.engine.fm_busy().map(|(_, v)| v.ofdm));
        for wi in 0..2 {
            if !r.ways[wi].send && r.ways[wi].active() && r.ways[wi].rx.is_none() {
                r.ways[wi].rx = Some(self.local_rx(t, r, wi));
            }
        }
        self.own_stats(t, r);
    }

    fn begin_meter(&self, r: &mut Run) {
        r.meter.begin(&self.engine);
        if let Some(l) = self.engine.rx_lag() {
            l.take_peak();
        }
        r.registered = true;
    }

    /// What this station measured of way `wi`, which it received.
    fn local_rx(&self, t: f64, r: &Run, wi: usize) -> RxStats {
        let w = &r.ways[wi];
        let a = w.t_start.unwrap_or(t);
        let b = w.t_end.unwrap_or(t);
        let au = r.meter.audio(a, b, r.fm);
        let t1 = w.t_first.unwrap_or(a);
        let sn: Vec<(f64, f64)> = r.snr.iter().copied().filter(|p| p.0 >= a && p.0 <= b).collect();
        let step = sn.len().div_ceil(SNT_MAX).max(1);
        let snt = sn.iter().step_by(step).map(|p| (p.0 - t1, p.1)).collect();
        let sc: Vec<(f64, f64, bool)> = r.snc.iter().copied().filter(|p| p.0 >= a && p.0 <= b).collect();
        let snc = sc.iter().step_by(sc.len().div_ceil(SNT_MAX).max(1)).map(|p| (p.0 - t1, p.1)).collect();
        let (mer, mer_hi) = r.meter.mer_in(a, b + 1.0);
        let (edged, cut_head, cut_tail) = r.meter.edges_in(a, b + 1.0);
        let t_link = r.t_connect.unwrap_or(t);
        let before: Vec<_> = self.ctl_offsets.iter().copied()
            .filter(|o| o.t < t_link && t_link - o.t <= crate::offset::REF_S).collect();
        let offset = if r.fm { None } else { r.meter.offset_in(t_link, b + 1.0, &before) };
        RxStats {
            offset,
            snt, snc, sn: RxStats::sn_summary(&sn.iter().map(|p| p.1).collect::<Vec<_>>()),
            level_db: au.level_db, peak_db: au.peak_db, crest_db: au.crest_db, clip_pct: r.meter.clip_pct(a, b),
            full_pct: au.full_pct,
            mer_db: mer, mer_hi_db: mer_hi, frames: w.frames, bad: w.bad, edged, cut_head, cut_tail, silent_pct: au.silent_pct,
            floor_db: au.floor_db, gaps: au.gaps, gap_ms: au.gap_ms, secs: au.secs,
        }
    }

    /// This station's own figures so far (kept in the run).
    fn own_stats(&self, t: f64, r: &mut Run) -> Own {
        let (drive, registered) = (self.hub.host().drive as f64, true);
        let au = r.meter.audio(r.t_connect.unwrap_or(t), t, r.fm);
        let sent = r.ways.iter().find(|w| w.send && w.active());
        r.lag_cpu.tick(true);
        let at_max = r.lag_cpu.at_max;
        let o = Own {
            drive_db: if r.fm { Some(drive) } else { self.engine.amp().map(|a| linkmeter::db20(a as f64)) },
            gain_db: Some(self.engine.input().gain_db()),
            health: Some(r.meter.health_since(&self.engine)),
            lag_s: r.lag_max,
            lag_cpu: at_max.and_then(|m| m.1),
            lag_sys: at_max.and_then(|m| m.2),
            lag_cores: Some(verityrf_modem::rx::decode_threads() as u32),
            deaf: r.meter.deaf(),
            queue_empty_pct: sent.and_then(|w| w.facts(t, r.fm, &r.bw, &[], false).queue_empty_pct),
            registered: Some(registered),
            hw_ptt: Some(r.meter.ptt_timing.is_some()),
            gaps: au.gaps,
            gap_ms: au.gap_ms,
        };
        r.figures = Some(o.clone());
        o
    }

    /// The `GOT` line for way `wi` (received): bytes and seconds, then (to a station that
    /// reads them) this station's figures of it and its own.
    fn got_line(&self, t: f64, r: &mut Run, wi: usize, b: u64, s: f64) -> String {
        let rx = self.local_rx(t, r, wi);
        r.ways[wi].rx = Some(rx.clone());
        let own = self.own_stats(t, r);
        let jump = if r.jump { r.ways[wi].jump_view(t).map(|j| format!(" {}", j.word())).unwrap_or_default() } else { String::new() };
        // the listener's figures go in its END (its GOT starts its own sending, at a low level)
        if r.peer_meas && r.caller {
            format!("{HELLO} GOT {b} {s:.2} {} {}{jump}\n", rx.words(), own.words())
        } else {
            format!("{HELLO} GOT {b} {s:.2}{jump}\n")
        }
    }

    /// This station starts sending way `w` for `secs`.
    fn begin_send(&self, t: f64, r: &mut Run, w: usize, secs: f64) {
        r.phase = if w == 0 { Phase::Upload } else { Phase::Download };
        r.ways[w].start(t);
        if let Some(l) = r.lvl.0 {
            r.ways[w].level(t, l);
        }
        r.written0 = r.written;
        r.sent_payload = 0;
        r.send_until = t + secs;
        r.deadline = None;
        self.top_up(t, r);
    }

    /// Keep [`queue_target`] queued while sending (what is written less what `BUFFER` says
    /// was acknowledged) at the highest transmit level of the last `LEVEL_SPAN` s, topped up
    /// once a quarter of it went out; HF: at most [`end_queue`] near the sending time's end.
    fn top_up(&self, t: f64, r: &mut Run) {
        let Some(wi) = r.sending() else { return };
        if t >= r.send_until {
            return;
        }
        let lvl = r.tx_recent.iter().map(|p| p.1).max().or(r.lvl.0);
        // FM max speed test: queued for the top level, so a jump up does not empty the turn
        let lvl = if r.jump && r.fm { Some(linkinsight::mode_top(true, &r.bw)) } else { lvl };
        let mut target = queue_target(r.fm, &r.bw, lvl);
        // HF has no dropping of what is queued: near the end of the sending time the queue
        // stays within what the link carried in the last DRAIN_SPAN s (once the way ran that
        // long) by then and in its drain
        let way = &r.ways[wi];
        if !r.fm && way.t_start.is_some_and(|t0| t - t0 >= DRAIN_SPAN) {
            if let Some(most) = end_queue(way.recent_bps(t, DRAIN_SPAN), r.send_until - t) {
                target = target.min(most);
            }
        }
        let queued = r.written.saturating_sub(r.written0 + r.ways[wi].bytes);
        if queued + target / 4 <= target {
            let n = (target - queued) as usize;
            let d = r.noise.fill(n);
            self.write(r, &d);
            r.sent_payload += n as u64;
        }
    }

    fn end_send(&self, t: f64, r: &mut Run) {
        let wi = r.sending();
        let mut queued = 0;
        if let Some(wi) = wi {
            r.ways[wi].queue(t, false);
            r.ways[wi].t_send_end = Some(t);
            if r.fm {
                // what the link carries in DRAIN_SECS, and at least a transmission of the
                // level (the turn that carries the END line goes full), stays queued; the
                // rest is not sent
                let lvl = r.tx_recent.iter().map(|p| p.1).max().or(r.lvl.0);
                let keep = ((r.ways[wi].recent_bps(t, DRAIN_SPAN) * DRAIN_SECS / 8.0) as usize).max(AHEAD_FRAMES as usize * fm_frame(&r.bw, lvl));
                if let Some(n) = self.engine.drop_unsent(keep, 0).filter(|&n| n > 0) {
                    let n = (n as u64).min(r.sent_payload);
                    r.written -= n;
                    r.sent_payload -= n;
                    r.mark(t, format!("{n} bytes queued beyond what the link carries in {DRAIN_SECS:.0} s dropped"), "info");
                }
            }
            queued = r.written.saturating_sub(r.written0 + r.ways[wi].bytes);
        }
        let own = self.own_stats(t, r);
        let acks = wi.map(|w| (r.ways[w].acks, r.ways[w].nacks)).unwrap_or_default();
        let rx = if r.caller { String::new() } else { r.ways[0].rx.as_ref().map(|x| format!(" {}", x.words())).unwrap_or_default() };
        let l = if r.peer_meas {
            format!("END {} {} q={queued} acks={},{}{rx}\n", r.sent_payload, own.words(), acks.0, acks.1)
        } else {
            format!("END {}\n", r.sent_payload)
        };
        let mut d = MARK.to_vec();
        d.extend_from_slice(l.as_bytes());
        self.write(r, &d);
        r.end_len = d.len() as u64;
        r.cut_at = (r.fm && wi.is_some()).then(|| {
            let late = t + DRAIN_LATE;
            match r.ways[0].t_start {
                Some(t0) if !r.caller => late.min(t0 + r.secs as f64 + CAP_EXTRA - END_RESERVE),
                _ => late,
            }
        });
        if r.caller {
            r.phase = Phase::UploadDrain;
            r.mark(t, format!("Sending time over: {} bytes written, the last in flight", r.sent_payload), "info");
            r.deadline = Some(t + STEP_GRACE);
        } else {
            r.phase = Phase::Report;
            r.mark(t, format!("Sending time over: {} bytes written", r.sent_payload), "info");
            r.deadline = None;
        }
    }

    /// FM: once the drain after the sending time reaches `cut_at`, the payload still queued
    /// after the frames in flight is dropped (the END line stays, its counts as they were).
    fn late_cut(&self, t: f64, r: &mut Run) {
        let (Some(at), Some(wi)) = (r.cut_at, r.sending()) else { return };
        if t < at || !matches!(r.phase, Phase::UploadDrain | Phase::Report) {
            return;
        }
        r.cut_at = None;
        let queued = r.written.saturating_sub(r.written0 + r.ways[wi].bytes);
        if queued <= r.end_len {
            return;
        }
        if let Some(n) = self.engine.drop_unsent(0, r.end_len as usize).filter(|&n| n > 0) {
            let n = (n as u64).min(r.sent_payload);
            r.written -= n;
            r.sent_payload -= n;
            r.mark(t, format!("Still draining {:.0} s after the sending time: {n} bytes not yet sent dropped",
                              t - r.ways[wi].t_send_end.unwrap_or(t)), "info");
        }
    }

    fn tick(&mut self, t: f64) {
        if self.role == Role::Idle {
            return;
        }
        if self.hub.status().cmd_client {
            self.hub.note("tests: a command-port client connected: the test ends");
            self.error = "a client connected to the command port: the test ended".into();
            self.error_at = t;
            match self.role {
                Role::Listener => self.disarm("ended: a client connected"),
                _ => self.stop_caller(t, "a client connected to the command port"),
            }
            return;
        }
        let Some(mut r) = self.run.take() else { return };
        if r.t_connect.is_some() && r.phase != Phase::Done {
            let sense = self.engine.fm_busy().map(|(_, v)| v.ofdm);
            r.meter.read(self.engine.input(), sense);
            if let Some(l) = self.engine.rx_lag().and_then(|l| l.take_peak()) {
                r.lag_max = Some(r.lag_max.map_or(l, |m: f64| m.max(l)));
                r.lag_cpu.note(l);
            }
            r.lag_cpu.tick(false);
        }
        if t - r.last_sample >= 1.0 && r.t_connect.is_some() && r.phase != Phase::Done {
            r.last_sample = t;
            for w in r.ways.iter_mut() {
                w.sample(t);
            }
            r.samples.push(json!({"t": round2(t), "a": r.ways[0].bytes, "b": r.ways[1].bytes,
                                  "snr": r.snr.last().map(|p| p.1), "ltx": r.lvl.0, "lrx": r.lvl.1}));
            self.dirty = true;
        }
        self.steer_tick(t, &mut r);
        if r.sending().is_some() {
            if t >= r.send_until && matches!(r.phase, Phase::Upload | Phase::Download) {
                self.end_send(t, &mut r);
            } else {
                self.top_up(t, &mut r);
                self.late_cut(t, &mut r);
            }
        }
        let over = r.caller && r.kind == Some(Kind::Speed)
            && !matches!(r.phase, Phase::Report | Phase::Disconnecting | Phase::Done)
            && r.cap().is_some_and(|c| t > c);
        let due = r.deadline.is_some_and(|d| t >= d);
        self.run = Some(r);
        if over {
            self.stop_caller(t, "the test ran past its time limit");
            return;
        }
        if !due {
            return;
        }
        let r = self.run.as_mut().unwrap();
        r.deadline = None;
        let (phase, caller, peer, fm) = (r.phase, r.caller, r.peer.clone(), r.fm);
        if !caller {
            return;
        }
        match phase {
            Phase::Calling => self.stop_caller(t, "the call did not end: aborted"),
            Phase::Hold => {
                r.verdict = Some((true, format!("connected and held for {HOLD_SECS:.0} s")));
                self.disconnect(t);
            }
            Phase::Handshake => {
                r.mark(t, format!("No answer to the speed test request within {:.0} s", handshake_secs(fm)), "fail");
                self.stop_caller(t, &format!("{peer} didn't answer the speed test: it needs VerityRF in \"Wait for test\" (the connection itself worked)"));
            }
            Phase::UploadDrain => self.stop_caller(t, &format!("{peer} did not confirm what it received")),
            Phase::Download => self.stop_caller(t, &format!("{peer}'s data did not end in time")),
            Phase::Report => {
                if r.verdict.is_none() {
                    r.verdict = Some((true, "speed test completed".into()));
                }
                self.disconnect(t);
            }
            Phase::Disconnecting => {
                if r.t_abort.is_none() {
                    r.t_abort = Some(t);
                    r.mark(t, "No DISCONNECTED: ABORT sent", "fail");
                    r.deadline = Some(t + ABORT_WAIT);
                    self.host("ABORT");
                } else {
                    let r = self.run.take().unwrap();
                    self.caller_ended(t, r);
                }
            }
            _ => {}
        }
    }

    /// Max speed test, receiving: once the way has S/N readings and its first frames, the
    /// search starts at the level the S/N supports; each data frame heard goes to it, and the
    /// level it tries is the one this station's answers steer the sender to. When it ends (or
    /// the way does) the steering ends and the link's own adaptation holds from there.
    fn steer_tick(&self, t: f64, r: &mut Run) {
        let heard = self.hub.steer.take();
        let mut want = None;
        let wi = r.way_now().filter(|&w| r.jump && !r.ways[w].send && r.ways[w].active() && r.ways[w].t_end.is_none());
        // a search of a way not current now keeps its time limits
        for w in (0..r.ways.len()).filter(|&w| Some(w) != wi) {
            let way = &mut r.ways[w];
            if let Some(b) = way.bracket.as_mut() {
                if b.tick(t) {
                    let found = way.t_start.map(|t0| round2(b.t_end.unwrap_or(t) - t0));
                    way.jump = Some(Jump::of(b, found));
                    way.bracket = None;
                }
            }
        }
        if let Some(wi) = wi {
            let t0 = r.ways[wi].t_start.unwrap_or(t);
            if r.ways[wi].bracket.is_none() && r.ways[wi].jump.is_none() {
                let readings = r.readings();
                let mut sn: Vec<f64> = readings.iter().filter(|p| p.0 >= t0).map(|p| p.1).collect();
                let n = jump_sn(r.fm);
                if sn.len() < n && t - t0 >= jump_wait(r.fm) {
                    sn = readings.iter().rev().take(n).map(|p| p.1).collect();
                } else if sn.len() < n {
                    sn.clear();
                }
                sn.truncate(n);
                let chain = jump_chain(r.fm, &r.bw, r.caller_registered == Some(false));
                // the search's time counts from the way's start
                let mut lim = jump_limits(r.fm, r.secs as f64, t0, r.cap());
                lim.total_secs = (lim.total_secs - (t - t0)).max(lim.silent_secs.min(10.0));
                if let Some(snr) = linkmeter::median(&sn) {
                    let b = Bracket::new(chain, linkinsight::supported(r.fm, &r.bw, snr), snr, t, lim);
                    r.mark(t, format!("Max speed: S/N {snr:.1} dB predicts L{}: steering the sender there", b.predicted), "info");
                    r.ways[wi].bracket = Some(b);
                } else if t - t0 >= 2.0 * jump_wait(r.fm) {
                    let l = r.lvl.1.unwrap_or(1);
                    let b = Bracket::new(chain, l, f64::NAN, t, lim);
                    r.mark(t, format!("Max speed: no S/N reading: the search starts at the level heard, L{}", b.predicted), "info");
                    r.ways[wi].bracket = Some(b);
                }
                r.ways[wi].sn_seen = t;
            }
            if let Some(mut b) = r.ways[wi].bracket.take() {
                // a newer reading predicting higher moves the search up (early readings read low)
                let seen = r.ways[wi].sn_seen;
                if let Some(&(ts, v)) = r.readings().last().filter(|p| p.0 > seen) {
                    r.ways[wi].sn_seen = ts;
                    if let Some(l) = b.repredict(t, linkinsight::supported(r.fm, &r.bw, v)) {
                        r.mark(t, format!("Max speed: S/N {v:.1} dB predicts more: trying L{l}"), "info");
                    }
                }
                for (l, good) in heard {
                    let before = b.judged.len();
                    b.frame(t, l, good);
                    if let Some(&(lj, ok)) = b.judged.get(before) {
                        let (g, n) = b.tally.get(&lj).copied().unwrap_or_default();
                        let next = b.target.map_or("search over".to_string(), |n| format!("trying L{n}"));
                        r.mark(t, format!("Max speed: L{lj} {} ({g} of {n} frames good): {next}", if ok { "carries" } else { "fails" }),
                               if ok { "ok" } else { "info" });
                    }
                    if b.done() {
                        break;
                    }
                }
                if !b.done() {
                    let before = b.judged.len();
                    b.tick(t);
                    if let (Some(&(lj, _)), Some(n)) = (b.judged.get(before), b.target) {
                        r.mark(t, format!("Max speed: L{lj} not judged in time (the sender did not stay there): trying L{n}"), "info");
                    }
                }
                if b.done() {
                    let j = Jump::of(&b, Some(round2(b.t_end.unwrap_or(t) - t0)));
                    let why = match b.end {
                        Some(End::Silent) => " (no data frames heard for a while)",
                        Some(End::Budget) => " (the search's time ran out)",
                        _ => "",
                    };
                    r.mark(t, match j.best {
                        Some(l) => format!("Max speed: L{l} is the highest level that carried frames (found in {:.1} s{why}): {}", t - t0, if r.fm { "the link's own adaptation holds from there" } else { "the sender is held there for the rest of the way" }),
                        None => format!("Max speed: no level heard carried frames{why}: the link's own adaptation takes over"),
                    }, "ok");
                    if let Some(n) = j.note() {
                        r.mark(t, format!("Max speed: {n}"), "warn");
                    }
                    r.ways[wi].jump = Some(j);
                } else {
                    want = b.steer();
                    r.ways[wi].bracket = Some(b);
                }
            }
            // HF: after the search the rest of the way (its drain included) goes at the best
            // level found: the levels above it failed, and the link's own adaptation would
            // climb back into them on the S/N (a frame lost unheard is not a failed climb)
            if !r.fm && want.is_none() && r.ways[wi].bracket.is_none() {
                want = r.ways[wi].jump.as_ref().and_then(|j| j.best);
            }
        }
        if self.hub.steer.target() != want {
            self.hub.steer.set(want);
        }
    }

    fn view(&self, t: f64) -> Value {
        let role = match self.role {
            Role::Idle => "idle",
            Role::Caller => "caller",
            Role::Listener => "listener",
        };
        let st = self.hub.status();
        let (fm, bw, mycalls) = {
            let h = self.hub.host();
            (h.fm, if h.fm { h.fm_bw.clone() } else { format!("{} Hz", h.bw) }, h.mycalls.clone())
        };
        let call = mycalls.first().cloned();
        json!({
            "type": "test", "t": t, "role": role, "call": call,
            "mode": if fm { "fm" } else { "hf" }, "bw": bw,
            "idle": st.state == "idle" && !st.cmd_client,
            "cmd_client": st.cmd_client,
            "listening_as": if self.role == Role::Listener { json!(self.listen_call) } else { Value::Null },
            "armed_at": self.armed_at,
            "run": self.run.as_ref().map(|r| r.json(t)).or_else(|| self.last.clone()),
            "heard": self.heard,
            "error": self.error,
        })
    }

    fn publish_now(&mut self, force: bool) {
        let t = now();
        if !self.error.is_empty() && t - self.error_at >= ERROR_SHOWN {
            self.error.clear();
            self.dirty = true;
        }
        let live = self.run.is_some();
        if !(force || self.dirty || (live && t - self.last_pub >= 1.0)) {
            return;
        }
        if !force && t - self.last_pub < 0.25 {
            return;
        }
        self.dirty = false;
        self.last_pub = t;
        let line: Arc<str> = self.view(t).to_string().into();
        *self.snap.lock().unwrap() = Some(line.clone());
        (self.publish)(line);
    }
}

/// The other station's figures in its `GOT` line for way `wi` (which this station sent).
fn take_peer(r: &mut Run, wi: usize, l: &str) {
    let kv = linkmeter::words(l);
    if r.jump {
        r.ways[wi].jump = kv.get("jump").and_then(|v| Jump::parse(v));
    }
    if !r.peer_meas {
        return;
    }
    if kv.contains_key("fr") {
        r.ways[wi].rx = Some(RxStats::parse(&kv));
    }
    if kv.contains_key("ur") {
        r.peer_own = Some(Own::parse(&kv));
    }
}

/// `acks=n,bad` of an END line.
fn acks_of(kv: &BTreeMap<String, String>) -> Option<(u32, u32)> {
    let (a, b) = kv.get("acks")?.split_once(',')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn rx_json(x: &RxStats) -> Value {
    json!({
        "snr": x.sn.map(|s| json!({"min": s.0, "med": s.1, "max": s.2, "n": s.3})),
        "level_db": x.level_db, "peak_db": x.peak_db, "crest_db": x.crest_db, "clip_pct": x.clip_pct, "full_pct": x.full_pct,
        "mer_db": x.mer_db, "mer_hi_db": x.mer_hi_db, "frames": x.frames, "bad": x.bad,
        "silent_pct": x.silent_pct, "floor_db": x.floor_db, "gaps": x.gaps, "gap_ms": x.gap_ms, "secs": x.secs,
        "edged": x.edged, "cut_head": x.cut_head.map(|c| json!([c.0, c.1])), "cut_tail": x.cut_tail.map(|c| json!([c.0, c.1])),
        "offset": x.offset.map(|o| json!({"hz": o.0, "spread": o.1, "n": o.2})),
    })
}

fn own_json(o: &Own) -> Value {
    json!({
        "drive_db": o.drive_db, "gain_db": o.gain_db.map(|g| (g * 10.0).round() / 10.0),
        "underruns": o.health.map(|h| h.underruns), "late": o.health.map(|h| h.late),
        "out_lost": o.health.map(|h| h.out_lost), "in_lost": o.health.map(|h| h.in_lost),
        "lag_s": o.lag_s, "lag_cpu_pct": o.lag_cpu, "lag_sys_pct": o.lag_sys, "lag_cores": o.lag_cores, "deaf_s": o.deaf.map(|d| d.0), "deaf_n": o.deaf.map(|d| d.1),
        "queue_empty_pct": o.queue_empty_pct, "registered": o.registered, "gaps": o.gaps, "gap_ms": o.gap_ms,
    })
}

/// A mode label as the handshake carries it: `HF 2300`, `FM narrow`.
fn hs_mode(own: &str) -> String {
    own.trim_end_matches(" Hz").to_string()
}

/// The other station's mode from handshake line `l` (its words from `at`): kept, and a
/// warning on the timeline when it differs from this station's.
fn peer_mode(t: f64, r: &mut Run, l: &str, at: usize) {
    let w: Vec<&str> = l.split(' ').skip(at).collect();
    if w.len() < 2 {
        return;
    }
    let fm = w[0] == "FM";
    let p = label(fm, &if fm { w[1].to_lowercase() } else { format!("{} Hz", w[1]) });
    if p != r.own {
        r.mark(t, format!("Mode differs: the other station is on {p}, this one on {}", r.own), "warn");
    }
    r.peer_mode = Some(p);
}

/// CONNECTED's bandwidth word as shown (`2300 Hz`, `narrow`).
fn bw_of(fm: bool, w: &str) -> String {
    if fm { w.to_lowercase() } else { format!("{w} Hz") }
}

/// The mode and bandwidth: `HF 2300 Hz`, `FM narrow`.
fn label(fm: bool, bw: &str) -> String {
    format!("{} {bw}", if fm { "FM" } else { "HF" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_words() {
        let j = Jump { predicted: 12, snr: 18.4, best: Some(13), found: Some(21.5), tried: vec![(12, 3, 3), (13, 3, 3), (14, 0, 2)],
                       hold_bps: Some(2875.0), end: Some(End::Found), confirmed: true };
        let w = j.word();
        assert_eq!(w, "jump=12/18.4/13/21.5/2875/12:3:3,13:3:3,14:0:2/found");
        assert_eq!(Jump::parse(w.strip_prefix("jump=").unwrap()), Some(j.clone()));
        let none = Jump { best: None, found: None, hold_bps: None, tried: vec![], end: None, ..j.clone() };
        assert_eq!(Jump::parse(none.word().strip_prefix("jump=").unwrap()), Some(none));
        // a word without the end field
        let old = Jump::parse("12/18.4/13/21.5/2875/12:3:3").unwrap();
        assert_eq!((old.end, old.tried.len()), (None, 1));
        let silent = Jump { end: Some(End::Silent), ..j };
        assert_eq!(Jump::parse(silent.word().strip_prefix("jump=").unwrap()).unwrap().end, Some(End::Silent));
        let low = Jump { predicted: 12, best: Some(9), ..Default::default() };
        assert!(low.note().unwrap().contains("something other than S/N limits it"));
        assert!(Jump { predicted: 12, best: Some(11), ..Default::default() }.note().is_none());
    }

    #[test]
    fn jump_results_without_the_receiver() {
        // the receiver's way ends with its search running: concluded with what it heard
        let mut w = Way::new("a".into(), false);
        w.start(0.0);
        let mut b = Bracket::new((1..=13).collect(), 11, 28.0, 1.0, Limits::default());
        b.frame(2.0, 11, true);
        b.frame(3.0, 11, false);
        b.frame(4.0, 10, true);
        w.bracket = Some(b);
        w.close_level(30.0);
        let j = w.jump_view(30.0).unwrap();
        assert_eq!((j.end, j.found, j.confirmed), (Some(End::WayEnded), Some(30.0), true));
        assert_eq!(j.tried, vec![(10, 1, 1), (11, 1, 2)]);
        let v = j.json(true, "narrow");
        assert_eq!(v["done"], json!(true));
        // a way this station sent with no result from the receiver: its answers by level,
        // unconfirmed
        let mut w = Way::new("b".into(), true);
        w.start(0.0);
        w.sent.insert(5, (3, 3));
        w.sent.insert(8, (1, 3));
        w.close_level(60.0);
        let j = w.jump_view(60.0).unwrap();
        assert_eq!((j.best, j.confirmed, j.found), (Some(5), false, Some(60.0)));
        let v = j.json(true, "narrow");
        assert_eq!((v["predicted"].clone(), v["snr"].clone(), v["confirmed"].clone()), (Value::Null, Value::Null, json!(false)));
        assert!(j.note().is_none());
    }

    #[test]
    fn jump_chain_caps() {
        assert_eq!(jump_chain(false, "2300 Hz", false).last(), Some(&16));
        assert!(!jump_chain(false, "500 Hz", false).contains(&15));
        assert_eq!(jump_chain(false, "2300 Hz", true).last(), Some(&4));
        assert_eq!(jump_chain(true, "narrow", true).last(), Some(&2));
    }

    #[test]
    fn inbox_lines_and_payload() {
        let mut b = Inbox::default();
        b.push(b"VRFTEST/1 READY\nabc");
        assert_eq!(b.line(), Ok(Some("VRFTEST/1 READY".into())));
        let mut d = vec![7u8; 100];
        d.extend_from_slice(MARK);
        d.extend_from_slice(b"END 103\n");
        b.push(&d[..50]);
        let first = 3 + 50 - (MARK.len() as u64 - 1);
        assert_eq!(b.payload(), (first, false));
        b.push(&d[50..]);
        let (n, end) = b.payload();
        assert!(end);
        assert_eq!(n + first, 103);
        assert_eq!(b.line(), Ok(Some("END 103".into())));
        let mut g = Inbox::default();
        g.push(&[1u8; 300]);
        assert_eq!(g.line(), Err(()));
    }

    #[test]
    fn noise_is_incompressible() {
        let d = Noise(12345).fill(20000);
        let z = entropy(&d);
        assert!(z > 0.99, "{z}");
    }

    /// The bytes' entropy over 8 bits (random data: 1).
    fn entropy(d: &[u8]) -> f64 {
        let mut c = [0u32; 256];
        for &b in d {
            c[b as usize] += 1;
        }
        let n = d.len() as f64;
        let h: f64 = c.iter().filter(|&&k| k > 0).map(|&k| { let p = k as f64 / n; -p * p.log2() }).sum();
        h / 8.0
    }

    #[test]
    fn rates_and_tops() {
        assert_eq!(top_bps(false, "2300 Hz"), 7050);
        assert_eq!(top_bps(false, "500 Hz"), 1543);
        assert_eq!(top_bps(false, "2750 Hz"), 8489);
        assert!(top_bps(true, "wide") > top_bps(true, "narrow"));
        assert_eq!(parse_bitrate("BITRATE (12)  3219 bps TX"), Some((12, true)));
        assert_eq!(parse_bitrate("BITRATE (4)  175 bps RX"), Some((4, false)));
        let mut w = Way::new("x".into(), false);
        w.start(0.0);
        for k in 1..=20 {
            w.add(k as f64, if k <= 10 { 100 } else { 300 });
            w.sample(k as f64);
        }
        assert!((w.peak() - 2400.0).abs() < 1e-6, "{}", w.peak());
        let j = w.json(20.0, 7050);
        assert_eq!(j["bytes"], 4000);
        assert_eq!(j["avg_bps"], 1600.0);
    }

    #[test]
    fn queue_follows_the_level() {
        // HF 2300 level 9: 8 s of level 10 (2011 bps) is more than two of its 897-byte frames;
        // level 1 and unknown: the minimum
        assert_eq!(queue_target(false, "2300 Hz", Some(9)), 2011);
        assert_eq!(queue_target(false, "2300 Hz", Some(1)), QUEUE_MIN);
        assert_eq!(queue_target(false, "2300 Hz", None), QUEUE_MIN);
        // FM narrow level 3: two of its frames (1427 bytes), two of level 6 (3401), one of
        // level 4 (1903); level 10: level 11 for both above; the top: three of its frames
        assert_eq!(queue_target(true, "narrow", Some(3)), 2 * 1427 + 2 * 3401 + 1903);
        assert_eq!(queue_target(true, "narrow", Some(10)), 2 * 6697 + 3 * 7306);
        assert_eq!(queue_target(true, "narrow", Some(11)), 3 * 7306);
        let top = |bw: &str| queue_target(true, bw, Some(verityrf_fm::level::Bandwidth::parse(bw).unwrap().levels() as u32));
        assert_eq!(top("wide"), 3 * 6958);
        assert!(top("narrow") > queue_target(true, "narrow", Some(1)));
    }

    #[test]
    fn hf_queue_bounded_at_the_end() {
        // no limit before the last DRAIN_SPAN s
        assert_eq!(end_queue(2000.0, DRAIN_SPAN), None);
        assert_eq!(end_queue(0.0, 40.0), None);
        // then what the link carries by the end and in DRAIN_SECS after it
        assert_eq!(end_queue(2000.0, 6.0), Some((2000.0 / 8.0 * (6.0 + DRAIN_SECS)) as u64));
        assert_eq!(end_queue(2000.0, 0.0), Some((2000.0 / 8.0 * DRAIN_SECS) as u64));
        // a link that carried nothing: the least queue
        assert_eq!(end_queue(0.0, 3.0), Some(QUEUE_MIN));
        // the level above at L16 (8 s of 7050 bps) is more than 10 s at 1000 bps: the drain of
        // a link that fell back stays near DRAIN_SECS
        let most = end_queue(1000.0, 0.0).unwrap();
        assert!(most < queue_target(false, "2300 Hz", Some(16)));
        assert!(most as f64 * 8.0 / 1000.0 <= DRAIN_SECS + 1e-9);
    }

    #[test]
    fn jump_search_within_the_test() {
        // a 180 s test: the first way's search ends JUMP_OVER s after its 90 s at the latest
        let l = jump_limits(false, 180.0, 0.0, Some(180.0 + CAP_EXTRA));
        assert_eq!(l.total_secs, 90.0 + JUMP_OVER);
        // a second way that started 110 s into the test: SEND_RESERVE s before the cap
        let l = jump_limits(false, 180.0, 110.0, Some(180.0 + CAP_EXTRA));
        assert_eq!(l.total_secs, 180.0 + CAP_EXTRA - SEND_RESERVE - 110.0);
        assert!(110.0 + l.total_secs + SEND_RESERVE <= 180.0 + CAP_EXTRA);
        // short tests: 0.75 of the test, at least 20 s; no cap known: the way's limits only
        assert_eq!(jump_limits(true, 20.0, 0.0, None).total_secs, 20.0);
        assert_eq!(jump_limits(true, 40.0, 0.0, None).total_secs, 30.0);
    }

    #[test]
    fn second_way_ends_before_the_cap() {
        // a first way that drained in time: half the test
        assert_eq!(second_way_secs(180, Some(100.0), 100.0 + 90.0 + 20.0), 90.0);
        // a long drain: the second way ends SEND_RESERVE s before the cap
        let (t0, t) = (100.0, 100.0 + 90.0 + 40.0);
        let s = second_way_secs(180, Some(t0), t);
        assert!(s < 90.0);
        assert!((t + s - (t0 + 180.0 + CAP_EXTRA - SEND_RESERVE)).abs() < 1e-9);
        // at least SEND_MIN; no start known: half the test
        assert_eq!(second_way_secs(180, Some(t0), t0 + 300.0), SEND_MIN);
        assert_eq!(second_way_secs(120, None, 500.0), 60.0);
    }
}
