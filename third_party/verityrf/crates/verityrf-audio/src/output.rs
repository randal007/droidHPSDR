//! The transmit side: one playback stream for the whole session, written on the device's
//! demand (silence between bursts), each burst handed over whole and scheduled at a stream
//! index. Nothing but the device's own queue (`tlength`) sits in front of playback, so the
//! latency is short and constant, and a burst cannot run dry while the engine stalls: the
//! writer is a thread of its own (realtime when permitted) or the device's callback.
//!
//! `BurstMixer` is the pure scheduling (a burst due at an index the writer has passed goes out
//! at once, a burst queued behind another starts no earlier than that one's end; each burst's
//! real start is reported). `OutputShared` holds it with the writer's reports; `Output` is
//! the engine's handle: `play` puts a burst on the air a gap after a wall time and places PTT
//! on the real audio (the host's PTT ON with its first sample, PTT OFF `PTT_OFF_LAG` after its
//! last; hardware PTT keyed `lead` before it and released `tail` after).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::Duration;

use crate::input::Input;
use crate::ptt::Ptt;
use crate::record::{Event, Tap};
use crate::{now, sleep_until, RATE};

/// The host's PTT ON against the audio's first sample at the device, s.
pub const PTT_ON_LAG: f64 = 0.0;
/// The host's PTT OFF after the audio's last sample, s.
pub const PTT_OFF_LAG: f64 = 0.045;
/// The device queue in front of playback, ms.
pub const TLENGTH_MS: u32 = 40;
/// Samples per write (5.3 ms).
pub const CHUNK: usize = 256;
/// A burst is never scheduled closer than this to the writer, s.
pub const MARGIN: f64 = 0.012;
/// SCHED_FIFO priority of the writer when permitted.
pub const PRIO: i32 = 70;
/// How long the writer's last report is extrapolated, s.
const EXTRAPOLATE: f64 = 0.1;
/// Reports in a row, each later than the clock by more than `STEP`, that move the clock to
/// them at once (the device played silence in between: playback is later from then on).
const STEP_REPORTS: usize = 2;
/// How much later than the clock those reports must be, s (above the spread of a sound
/// server's write returns and of the reference input's clock).
const STEP: f64 = 0.02;
/// A blocking write returning this much later than its queue (`tlength` and the chunk) after
/// the previous one means the device ran dry in between, s.
const DRY_SLACK: f64 = 0.01;
/// How long an edge waits for a writer that has stopped moving to hand its sample to the
/// device, s.
const WRITER_WAIT: f64 = 2.0;

/// Mappings kept for stream samples already played (each from the sample it starts at).
const ANCHORS_KEEP: usize = 256;

/// The mapping of the output's stream index onto a clock (the wall clock, or the reference
/// input's samples) from the writer's reports. Each report estimates that clock's reading at
/// stream index 0; an estimate is never early (a write returns at or after the moment the
/// device had room), so a mapping is the least estimate since it was placed. A new mapping
/// is placed from the next estimate after `restart` (the device came back or ran dry), and at
/// once when the last `STEP_REPORTS` estimates all lie later than the mapping by more than the
/// step (the device played silence in between). Each new mapping holds from the stream sample
/// the silence came before; earlier samples keep the one they played by.
#[derive(Debug, Default)]
struct Anchor {
    /// The latest estimates with the write index they were made at.
    recent: VecDeque<(f64, i64)>,
    /// (first stream sample, mapping), oldest first.
    segs: VecDeque<(i64, f64)>,
    /// The next estimate places a new mapping from this sample.
    restart_from: Option<i64>,
}

impl Anchor {
    fn push(&mut self, est: f64, w: i64, step: f64) {
        self.recent.push_back((est, w));
        if self.recent.len() > STEP_REPORTS + 1 {
            self.recent.pop_front();
        }
        let k = self.recent.len();
        match (self.segs.back_mut(), self.restart_from.take()) {
            (None, _) => self.segs.push_back((i64::MIN, est)),
            (Some(_), Some(from)) => self.segs.push_back((from, est)),
            (Some(last), None) => {
                let v = last.1;
                let steps = self.recent.range(k.saturating_sub(STEP_REPORTS)..);
                if k > STEP_REPORTS && steps.clone().all(|&(e, _)| e > v + step) {
                    // from the write index of the report before them
                    let from = self.recent[k - STEP_REPORTS - 1].1;
                    let m = steps.map(|&(e, _)| e).fold(f64::INFINITY, f64::min);
                    self.segs.push_back((from, m));
                } else {
                    last.1 = v.min(est);
                }
            }
        }
        if self.segs.len() > ANCHORS_KEEP {
            self.segs.pop_front();
        }
    }
    /// The next estimate places a new mapping from stream sample `from` on.
    fn restart(&mut self, from: i64) {
        self.recent.clear();
        self.restart_from = Some(from);
    }
    /// The mapping stream sample `s` plays by (the oldest kept for a sample before it).
    fn at(&self, s: i64) -> Option<f64> {
        self.segs.iter().rev().find(|&&(from, _)| from <= s).or(self.segs.front()).map(|&(_, v)| v)
    }
}

#[derive(Debug)]
struct Burst {
    id: u64,
    start: i64,
    real: Option<i64>,
    x: Vec<f32>,
}

/// A burst's first sample has been handed to the device: its real stream span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Started {
    pub id: u64,
    pub start: i64,
    pub end: i64,
}

/// Bursts in stream order, mixed into the writer's chunks.
#[derive(Debug, Default)]
pub struct BurstMixer {
    w: i64,
    q: VecDeque<Burst>,
}

impl BurstMixer {
    pub fn new() -> Self {
        Self::default()
    }
    /// Samples written so far.
    pub fn written(&self) -> i64 {
        self.w
    }
    pub fn pending(&self) -> usize {
        self.q.len()
    }
    /// Queue a burst whose first sample should have stream index `start`.
    pub fn queue(&mut self, id: u64, start: i64, x: Vec<f32>) {
        self.q.push_back(Burst { id, start, real: None, x });
    }
    /// Drop every queued burst and move the write index `n` samples on (the device was away
    /// that long: what was due meanwhile is not played late).
    pub fn skip(&mut self, n: i64) {
        self.q.clear();
        self.w += n.max(0);
    }
    /// The next chunk (`out.len()` samples, from index `written()`); returns the bursts whose
    /// first sample is in it.
    pub fn fill(&mut self, out: &mut [f32]) -> Vec<Started> {
        let chunk = out.len() as i64;
        let w = self.w;
        out.iter_mut().for_each(|s| *s = 0.0);
        let mut started = Vec::new();
        let mut free_from = w;
        let mut i = 0;
        while i < self.q.len() {
            let b = &mut self.q[i];
            let n = b.x.len() as i64;
            if b.real.is_none() {
                let st = b.start.max(free_from);
                if st < w + chunk {
                    b.real = Some(st);
                    started.push(Started { id: b.id, start: st, end: st + n });
                }
            }
            let Some(real) = b.real else { break };
            let a = real.max(w);
            let e = (real + n).min(w + chunk);
            for k in a..e {
                out[(k - w) as usize] = b.x[(k - real) as usize];
            }
            free_from = real + n;
            if real + n <= w + chunk {
                self.q.remove(i);
            } else {
                i += 1;
            }
        }
        self.w += chunk;
        started
    }
}

#[derive(Debug, Default)]
struct Reports {
    /// Samples handed to the device at wall time `tw` (that index is `tlength` from playback).
    w: i64,
    tw: Option<f64>,
    /// Stream index 0 on the reference input's clock (`ref_input`, in its samples), and on
    /// the wall clock.
    n0a: Anchor,
    t0a: Anchor,
    starts: HashMap<u64, (i64, i64)>,
    /// End index of the last burst queued.
    end: i64,
    /// The device's own latency report, s.
    latency: Option<f64>,
    /// The next report places the clock afresh from this stream sample on (the device came
    /// back, or ran dry while the writer was held up).
    reanchor: Option<i64>,
    /// The writer saw the device run dry and has not reported since: the clock is stale.
    dry: bool,
    /// Reports not yet applied to `n0a`, oldest first (placing them reads the input's clock,
    /// which the writer never waits for), and the wall time of the last one queued.
    n_pending: VecDeque<NJob>,
    n_last: f64,
}

/// A report waiting to be placed on the reference input's clock.
#[derive(Debug, Clone, Copy)]
enum NJob {
    /// Stream sample `w` plays at wall time `at`.
    Est { at: f64, w: i64 },
    /// The clock is placed afresh from this stream sample on.
    Restart(i64),
}

/// Reports queued for the reference input's clock at most this often, s.
const N_EVERY: f64 = 0.01;
/// Reports kept waiting for the reference input's clock at the most.
const N_PENDING: usize = 8192;

/// The mixer and the writer's reports, shared by the writer (thread or device callback) and
/// the engine's `Output`.
pub struct OutputShared {
    mixer: Mutex<BurstMixer>,
    rep: Mutex<Reports>,
    cond: Condvar,
    running: AtomicBool,
    /// The device is there (false between its failure and its reopening).
    device_ok: AtomicBool,
    next_id: AtomicU64,
    /// The device queue in front of playback, s.
    pub tlength: f64,
    pub chunk: usize,
    ref_input: Option<Arc<Input>>,
    /// Held while queued reports are placed on the reference input's clock (one at a time, in
    /// order).
    settling: Mutex<()>,
    /// The rendered audio's recent chunks: (wall time rendered, samples, sum of squares, peak).
    levels: Mutex<VecDeque<(f64, usize, f64, f32)>>,
    /// Where rendered audio and PTT edges are also sent (a recording).
    tap: OnceLock<Arc<Tap>>,
    /// Health counters, read without any lock the writer takes.
    health: OutputHealth,
}

/// The output's health counters (atomics: the writer and the device callback update them
/// without a lock, any thread reads them).
#[derive(Debug, Default)]
struct OutputHealth {
    /// Times the device played silence because the writer was late (underruns), since the start.
    underruns: AtomicU64,
    /// Bursts that went out after their requested start, since the start.
    late: AtomicU64,
    /// Times the device failed and was reopened, since the start.
    lost: AtomicU64,
    /// The longest device callback (or chunk render, for a writer thread) since the last
    /// `take_callback_max`, ns.
    cb_max_ns: AtomicU64,
    /// The writer counts the device's underruns (`count_underruns`).
    counts_underruns: AtomicBool,
}

/// The output's health counters since the start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutputCounts {
    /// Times the device played silence because the writer was late.
    pub underruns: u64,
    /// Bursts that went out after their requested start.
    pub late: u64,
    /// Times the device failed and was reopened.
    pub lost: u64,
}

/// Chunks of rendered audio kept for `OutputShared::level`.
const LEVEL_KEEP: usize = 256;

/// dB full scale of an amplitude (-200 for silence).
fn db(a: f64) -> f64 {
    if a > 1e-10 { 20.0 * a.log10() } else { -200.0 }
}

impl OutputShared {
    pub fn new(tlength: f64, chunk: usize, ref_input: Option<Arc<Input>>) -> Arc<Self> {
        Arc::new(Self {
            mixer: Mutex::new(BurstMixer::new()),
            rep: Mutex::new(Reports::default()),
            cond: Condvar::new(),
            running: AtomicBool::new(true),
            device_ok: AtomicBool::new(true),
            next_id: AtomicU64::new(1),
            tlength,
            chunk,
            ref_input,
            settling: Mutex::new(()),
            levels: Mutex::new(VecDeque::new()),
            tap: OnceLock::new(),
            health: OutputHealth::default(),
        })
    }

    /// Send the rendered audio and the PTT edges to `tap` too (once; false: one is set).
    pub fn set_tap(&self, tap: Arc<Tap>) -> bool {
        self.tap.set(tap).is_ok()
    }

    fn tap_send(&self, e: Event) {
        if let Some(t) = self.tap.get() {
            t.send(e);
        }
    }

    /// The input stream position output sample `w` is played at (on `input`'s clock: the
    /// reference input's, or the wall clock mapped onto `input`); None before the writer's
    /// first report.
    pub fn input_pos(&self, w: i64, input: &Input) -> Option<i64> {
        let (n0, t0) = self.anchor_at(w);
        match (n0, &self.ref_input) {
            (Some(n0), Some(_)) => Some(n0 + w),
            _ => t0.map(|t0| input.sample_at(t0 + w as f64 / RATE as f64)),
        }
    }

    /// The level of the audio rendered over the last `secs`: (RMS, peak), dB full scale
    /// (-200: silence or nothing rendered).
    pub fn level(&self, secs: f64) -> (f64, f64) {
        let since = now() - secs;
        let l = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        let (mut n, mut e, mut p) = (0usize, 0f64, 0f32);
        for &(t, k, s2, pk) in l.iter().rev() {
            if t < since {
                break;
            }
            n += k;
            e += s2;
            p = p.max(pk);
        }
        if n == 0 {
            return (-200.0, -200.0);
        }
        (db((e / n as f64).sqrt()), db(p as f64))
    }

    /// Stream index 0 for stream sample `s`: on the reference input's samples and on the wall
    /// clock (None before the first report).
    fn anchor_at(&self, s: i64) -> (Option<i64>, Option<f64>) {
        self.settle();
        let r = self.rep();
        (r.n0a.at(s).map(|v| v.round() as i64), r.t0a.at(s))
    }

    fn rep(&self) -> MutexGuard<'_, Reports> {
        self.rep.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Place the queued reports on the reference input's clock (on the caller's thread: the
    /// input's lock is taken here, never by the writer).
    fn settle(&self) {
        let Some(inp) = &self.ref_input else { return };
        let _one = self.settling.lock().unwrap_or_else(|e| e.into_inner());
        let jobs: Vec<NJob> = self.rep().n_pending.drain(..).collect();
        if jobs.is_empty() {
            return;
        }
        let has = inp.n() > 0;
        let placed: Vec<NJob> = jobs.into_iter().filter_map(|j| match j {
            NJob::Est { at, w } if has => {
                let p = inp.sample_at(at);
                (p > 0).then_some(NJob::Est { at: (p - w) as f64, w })
            }
            NJob::Est { .. } => None,
            r => Some(r),
        }).collect();
        let mut r = self.rep();
        for j in placed {
            match j {
                NJob::Est { at, w } => r.n0a.push(at, w, STEP * RATE as f64),
                NJob::Restart(from) => r.n0a.restart(from),
            }
        }
    }

    /// Writer side: fill the next chunk (called before handing it to the device).
    pub fn render(&self, out: &mut [f32]) {
        let (w, started) = {
            let mut m = self.mixer.lock().unwrap_or_else(|e| e.into_inner());
            let w = m.written();
            (w, m.fill(out))
        };
        if self.tap.get().is_some() && out.iter().any(|&v| v != 0.0) {
            self.tap_send(Event::Tx { pos: w, x: out.to_vec() });
        }
        {
            let (e, p) = out.iter().fold((0f64, 0f32), |(e, p), &v| (e + (v as f64) * (v as f64), p.max(v.abs())));
            let mut l = self.levels.lock().unwrap_or_else(|e| e.into_inner());
            l.push_back((now(), out.len(), e, p));
            if l.len() > LEVEL_KEEP {
                l.pop_front();
            }
        }
        if !started.is_empty() {
            let mut r = self.rep();
            for s in started {
                r.starts.insert(s.id, (s.start, s.end));
            }
            drop(r);
            self.cond.notify_all();
        }
    }

    /// Writer side: `w` samples have been handed to the device by wall time `t`, with `queued`
    /// s in front of playback (`tlength` for a device written on its demand).
    ///
    /// Each report re-estimates where stream index 0 is on the wall clock and on the reference
    /// input's samples (once that input has some); the clocks follow the estimates as `Anchor`
    /// does. Nothing here waits for the input: this runs in the device's callback, and the
    /// input's lock can be held for tens of ms by its own work; the estimates on the input's
    /// clock are queued (one per `N_EVERY`) and placed by the next reader of the clock.
    pub fn report(&self, w: i64, t: f64, queued: f64) {
        let mut r = self.rep();
        let restart = r.reanchor.take();
        if let Some(from) = restart {
            r.t0a.restart(from);
        }
        r.dry = false;
        r.w = w;
        r.tw = Some(t);
        let est = t + queued - w as f64 / RATE as f64;
        r.t0a.push(est, w, STEP);
        if self.ref_input.is_some() {
            if let Some(from) = restart {
                r.n_pending.push_back(NJob::Restart(from));
            }
            if restart.is_some() || t - r.n_last >= N_EVERY {
                r.n_last = t;
                r.n_pending.push_back(NJob::Est { at: t + queued, w });
                if r.n_pending.len() > N_PENDING {
                    // the oldest estimate goes (a restart is kept)
                    if let Some(k) = r.n_pending.iter().position(|j| matches!(j, NJob::Est { .. })) {
                        r.n_pending.remove(k);
                    }
                }
            }
        }
        drop(r);
        self.cond.notify_all();
    }

    /// Writer side: this writer counts the device's underruns (`count_underruns`).
    pub fn set_counts_underruns(&self) {
        self.health.counts_underruns.store(true, Ordering::Relaxed);
    }

    /// Whether the writer counts the device's underruns.
    pub fn counts_underruns(&self) -> bool {
        self.health.counts_underruns.load(Ordering::Relaxed)
    }

    /// Writer side: the device played silence `n` times because the writer was late.
    pub fn count_underruns(&self, n: u64) {
        self.health.underruns.fetch_add(n, Ordering::Relaxed);
    }

    /// Writer side: one device callback (or one chunk's render) took `d`.
    pub fn note_callback(&self, d: Duration) {
        self.health.cb_max_ns.fetch_max(d.as_nanos().min(u64::MAX as u128) as u64, Ordering::Relaxed);
    }

    /// The longest callback noted since the last call, s (None: none noted).
    pub fn take_callback_max(&self) -> Option<f64> {
        let ns = self.health.cb_max_ns.swap(0, Ordering::Relaxed);
        (ns > 0).then(|| ns as f64 * 1e-9)
    }

    /// The health counters since the start (no lock taken).
    pub fn counts(&self) -> OutputCounts {
        let h = &self.health;
        OutputCounts { underruns: h.underruns.load(Ordering::Relaxed), late: h.late.load(Ordering::Relaxed),
                       lost: h.lost.load(Ordering::Relaxed) }
    }

    /// Writer side: the device ran dry before stream sample `from` (the writer was held up):
    /// the clock is stale until the next report, which places it afresh from `from` on.
    pub fn ran_dry(&self, from: i64) {
        let mut r = self.rep();
        r.dry = true;
        r.reanchor = Some(from);
    }

    /// Whether stream sample `s` is in the device and the clock has been reported since (an
    /// edge on it can be placed by the clock): the writer has rendered the chunk after it.
    fn handed_over(&self, s: i64) -> bool {
        let dry = self.rep().dry;
        !dry && self.rendered() > s + self.chunk as i64
    }

    pub fn report_latency(&self, s: f64) {
        self.rep().latency = Some(s);
    }

    /// Writer side: the device failed or the writer ended.
    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        self.cond.notify_all();
    }

    /// `stop` was called (the writer ends for good).
    pub fn stopped(&self) -> bool {
        !self.running.load(Ordering::SeqCst)
    }

    /// The writer runs and its device is there.
    pub fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst) && self.device_ok.load(Ordering::SeqCst)
    }

    /// Writer side: the device failed; it is being reopened (`running` is false until
    /// `device_back`).
    pub fn device_lost(&self) {
        if self.device_ok.swap(false, Ordering::SeqCst) {
            self.health.lost.fetch_add(1, Ordering::Relaxed);
        }
        self.cond.notify_all();
    }

    /// Writer side: the device is open again after `gap` samples' time away: the bursts still
    /// queued are dropped, the write index moves on by the gap and the clock is placed afresh
    /// at the next report.
    pub fn device_back(&self, gap: i64) {
        let from = {
            let mut m = self.mixer.lock().unwrap_or_else(|e| e.into_inner());
            m.skip(gap);
            m.written()
        };
        self.rep().reanchor = Some(from);
        self.device_ok.store(true, Ordering::SeqCst);
        self.cond.notify_all();
    }

    /// Samples rendered so far (the mixer's write index).
    pub fn rendered(&self) -> i64 {
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).written()
    }

    /// Block until the writer's first report (the stream is up), or `timeout` s.
    pub fn wait_started(&self, timeout: f64) -> bool {
        let end = now() + timeout;
        let mut r = self.rep();
        while r.tw.is_none() && self.running() {
            let left = end - now();
            if left <= 0.0 {
                return false;
            }
            r = self.cond.wait_timeout(r, Duration::from_secs_f64(left)).unwrap().0;
        }
        r.tw.is_some()
    }
}

/// Run a blocking device writer (`write` returns once the device has room) on this thread
/// until the device fails or `stop` is called: one chunk at a time, a report every ~50 ms.
pub fn run_writer(shared: &OutputShared, write: impl FnMut(&[f32]) -> std::io::Result<()>,
                  latency: impl FnMut() -> Option<f64>) {
    if let Err(e) = write_until(shared, write, latency) {
        log::error!("output: write failed: {e}");
    }
    shared.stop();
}

/// `run_writer` without the stop at the end: Ok once `running` is false, the write's error
/// when it fails.
pub fn write_until(shared: &OutputShared, mut write: impl FnMut(&[f32]) -> std::io::Result<()>,
                   mut latency: impl FnMut() -> Option<f64>) -> std::io::Result<()> {
    let chunk = shared.chunk;
    let mut buf = vec![0f32; chunk];
    let every = ((RATE as usize / 20) / chunk).max(1) as u64;
    let mut nw = 0u64;
    let mut last_l = 0.0;
    let chunk_s = chunk as f64 / RATE as f64;
    let dry_after = shared.tlength + chunk_s + DRY_SLACK;
    let mut t_prev: Option<f64> = None;
    // writes since the device ran dry (None: it has not, since the last report)
    let mut dry: Option<u64> = None;
    shared.set_counts_underruns();
    while shared.running() {
        let t_r = std::time::Instant::now();
        shared.render(&mut buf);
        shared.note_callback(t_r.elapsed());
        let t_go = now();
        write(&buf)?;
        nw += 1;
        let t = now();
        if t_prev.is_some_and(|p| t - p > dry_after) {
            // the chunk just written came after the silence
            shared.ran_dry(shared.rendered() - chunk as i64);
            shared.count_underruns(1);
            dry = Some(0);
        }
        t_prev = Some(t);
        // after the device ran dry, a report as soon as a write waits for room (the queue is
        // full again), or `every` writes on when none does; else at the usual pace
        let due = match dry.as_mut() {
            Some(k) => {
                *k += 1;
                t - t_go > 0.5 * chunk_s || *k > every
            }
            None => nw % every == 0,
        };
        if due {
            dry = None;
            shared.report(shared.rendered(), t, shared.tlength);
        }
        if t - last_l > 1.0 {
            if let Some(l) = latency() {
                shared.report_latency(l);
            }
            last_l = t;
        }
    }
    Ok(())
}

/// When a PTT edge happens, as `play` calls it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The burst's audio reaches the device (the host's `PTT ON`).
    On,
    /// The audio has played, + PTT_OFF_LAG (the host's `PTT OFF`).
    Off,
}

/// `play_live`'s segment, samples (50 ms).
pub const LIVE_SEG: usize = 2400;
/// How far ahead of the writer `play_live` queues its segments, s.
pub const LIVE_AHEAD: f64 = 0.15;

/// How long beyond `time_of` a burst's start is looked for on the monitor at the least, s.
pub const EXTRA_GUESS: f64 = 0.11;
/// A burst longer on the monitor than written by more than this is an underrun, s.
pub const GLITCH: f64 = 0.001;
/// Correlation a burst's start must reach on the monitor to count as found.
const FOUND: f64 = 0.6;

/// This output heard on the device's monitor: each burst found there by correlation gives
/// the latency beyond `time_of` (`extra`, the median of the last five) and whether it played
/// whole (its length on the monitor against its length written).
struct Monitor {
    input: Arc<Input>,
    /// (start, end, the burst's first and last samples) waiting to be measured.
    queue: Mutex<VecDeque<(i64, i64, Vec<f32>, Vec<f32>)>>,
    extras: Mutex<Vec<f64>>,
    glitches: Mutex<Vec<(i64, i64)>>,
}

/// Normalised cross-correlation of `tpl` over `win`: the best (index, score), ignoring
/// windows with under a tenth of the template's energy.
fn best_match(win: &[f32], tpl: &[f32]) -> Option<(usize, f64)> {
    if win.len() < tpl.len() || tpl.is_empty() {
        return None;
    }
    let nt: f64 = tpl.iter().map(|&v| (v as f64).powi(2)).sum();
    if nt <= 0.0 {
        return None;
    }
    let mut e2: f64 = win[..tpl.len()].iter().map(|&v| (v as f64).powi(2)).sum();
    let mut best = (0usize, f64::MIN);
    for k in 0..=win.len() - tpl.len() {
        if k > 0 {
            e2 += (win[k + tpl.len() - 1] as f64).powi(2) - (win[k - 1] as f64).powi(2);
        }
        let r = if e2 > 0.1 * nt {
            let c: f64 = tpl.iter().zip(&win[k..]).map(|(&a, &b)| a as f64 * b as f64).sum();
            c / (e2.max(1e-12) * nt).sqrt()
        } else {
            0.0
        };
        if r > best.1 {
            best = (k, r);
        }
    }
    Some(best)
}

/// The engine's handle on the transmit stream.
pub struct Output {
    pub shared: Arc<OutputShared>,
    margin: i64,
    ptt: Option<Arc<Mutex<Box<dyn Ptt>>>>,
    monitor: Option<Arc<Monitor>>,
    /// The station's receive input, told of each transmission ([`Input::own_tx`]).
    rx: OnceLock<Arc<Input>>,
}

impl Output {
    pub fn new(shared: Arc<OutputShared>, ptt: Option<Box<dyn Ptt>>) -> Self {
        let margin = (MARGIN * RATE as f64) as i64 + shared.chunk as i64;
        Self { shared, margin, ptt: ptt.map(|p| Arc::new(Mutex::new(p))), monitor: None, rx: OnceLock::new() }
    }

    /// Tell `input` (the station's receiver) of every transmission from now on: from the
    /// transmitter keyed to released, on the air (once; false: one is set).
    pub fn mark_on(&self, input: Arc<Input>) -> bool {
        self.rx.set(input).is_ok()
    }

    /// Mark the burst at stream samples [start, end) on the receive input, keyed `lead` s
    /// before its first sample and released `tail` s after its last.
    fn mark_own(&self, start: i64, end: i64, lead: f64, tail: f64) {
        if let Some(i) = self.rx.get() {
            i.own_tx(self.on_air(start) - lead, self.on_air(end) + tail.max(PTT_OFF_LAG));
        }
    }

    /// Measure the output on `mon` (the device's monitor of this output's sink): `extra` becomes
    /// the measured latency beyond `time_of` (0 until the first measurement: `time_of` already
    /// counts the device queue).
    pub fn with_monitor(mut self, mon: Arc<Input>) -> Arc<Self> {
        let m = Arc::new(Monitor { input: mon, queue: Mutex::default(), extras: Mutex::default(),
                                   glitches: Mutex::default() });
        self.monitor = Some(m.clone());
        let me = Arc::new(self);
        let weak = Arc::downgrade(&me);
        thread::Builder::new().name("verityrf-measure".into()).spawn(move || loop {
            let Some(o) = weak.upgrade() else { return };
            let job = m.queue.lock().unwrap().pop_front();
            match job {
                Some((a, b, head, tail)) => o.measure(&m, a, b, &head, &tail),
                None => {
                    drop(o);
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }).expect("measure thread");
        me
    }

    /// Where stream sample `sample` (whose neighbourhood is `tpl`, `pre` samples before it)
    /// is on the monitor: its latency beyond `time_of`, and its monitor index.
    fn find(&self, m: &Monitor, sample: i64, tpl: &[f32], pre: i64, post: i64) -> Option<(f64, i64)> {
        let t = self.time_of(sample);
        let deadline = now() + 2.0;
        let wait = self.extra().max(EXTRA_GUESS) + post as f64 / RATE as f64 + 0.12;
        while now() < t + wait && now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let m0 = m.input.sample_at(t) - pre - (0.05 * RATE as f64) as i64;
        let win = m.input.audio(m0, m0 + (0.5 * RATE as f64) as i64 + tpl.len() as i64);
        if win.len() < tpl.len() + RATE as usize / 10 {
            return None;
        }
        let (k, r) = best_match(&win, tpl)?;
        if r < FOUND {
            return None;
        }
        let idx = m0 + k as i64 + pre;
        Some((m.input.time_of(idx) - self.time_of(sample), idx))
    }

    fn measure(&self, m: &Monitor, a: i64, b: i64, head: &[f32], tail: &[f32]) {
        let r = RATE as f64;
        let (pre_a, post_b) = ((0.03 * r) as i64, (0.03 * r) as i64);
        let mut tpl = vec![0f32; pre_a as usize];
        tpl.extend_from_slice(head);
        let Some((ea, ia)) = self.find(m, a, &tpl, pre_a, head.len() as i64) else { return };
        m.extras.lock().unwrap().push(ea);
        let mut tpl = tail.to_vec();
        tpl.extend(std::iter::repeat_n(0f32, post_b as usize));
        if let Some((_, ib)) = self.find(m, b, &tpl, tail.len() as i64, post_b) {
            let d = (ib - ia) - (b - a);
            if d.abs() as f64 > GLITCH * r {
                m.glitches.lock().unwrap().push((a, d));
            }
        }
    }

    /// Bursts that played with a gap or overlap on the monitor: (start, samples).
    pub fn glitches(&self) -> Vec<(i64, i64)> {
        self.monitor.as_ref().map(|m| m.glitches.lock().unwrap().clone()).unwrap_or_default()
    }

    /// Samples handed to the device by now (the last report extrapolated, at most 0.1 s on).
    pub fn written(&self) -> i64 {
        let r = self.shared.rep();
        match r.tw {
            Some(tw) => r.w + ((now() - tw).clamp(0.0, EXTRAPOLATE) * RATE as f64) as i64,
            None => 0,
        }
    }

    /// The first stream index a burst queued now can have.
    pub fn busy_until(&self) -> i64 {
        (self.written() + self.margin).max(self.shared.rep().end)
    }

    /// Wall time stream sample `sample` is due at the device's output (playback).
    pub fn time_of(&self, sample: i64) -> f64 {
        let (n0, t0) = self.shared.anchor_at(sample);
        match (n0, &self.shared.ref_input) {
            (Some(n0), Some(inp)) => inp.time_of(n0 + sample),
            _ => t0.unwrap_or_else(now) + sample as f64 / RATE as f64,
        }
    }

    /// Latency beyond `time_of`, s: the median of the last five monitor measurements
    /// (0 before the first, and with no monitor: `time_of` already counts the device queue).
    pub fn extra(&self) -> f64 {
        let Some(m) = &self.monitor else { return 0.0 };
        let e = m.extras.lock().unwrap();
        if e.is_empty() {
            return 0.0;
        }
        let mut v: Vec<f64> = e[e.len().saturating_sub(5)..].to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = v.len();
        if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) }
    }

    /// Wall time a stream sample is on the air.
    pub fn on_air(&self, sample: i64) -> f64 {
        self.time_of(sample) + self.extra()
    }

    /// Samples of silence that put a burst queued now `gap` s (on the air) after wall time
    /// `after_end`: 0 when that moment has passed.
    pub fn pad_for(&self, after_end: Option<f64>, gap: f64) -> i64 {
        let Some(t) = after_end else { return 0 };
        let t_next = self.on_air(self.busy_until());
        ((t + gap - t_next).max(0.0) * RATE as f64) as i64
    }

    pub fn late(&self) -> u64 {
        self.shared.health.late.load(Ordering::Relaxed)
    }

    pub fn device_latency(&self) -> Option<f64> {
        self.shared.rep().latency
    }

    pub fn alive(&self) -> bool {
        self.shared.running()
    }

    /// Hand a burst to the writer for stream index `start` (or the first free one after it);
    /// returns its id.
    pub fn queue(&self, audio: Vec<f32>, start: i64) -> u64 {
        let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
        let n = audio.len() as i64;
        {
            let mut r = self.shared.rep();
            r.end = r.end.max(start) + n;
        }
        self.shared.mixer.lock().unwrap_or_else(|e| e.into_inner()).queue(id, start, audio);
        id
    }

    /// The real span of burst `id` once its first sample is written (None: the writer died or
    /// `timeout` passed).
    pub fn started(&self, id: u64, timeout: f64) -> Option<(i64, i64)> {
        let end = now() + timeout;
        let mut r = self.shared.rep();
        loop {
            if let Some(s) = r.starts.remove(&id) {
                return Some(s);
            }
            let left = end - now();
            if left <= 0.0 || !self.shared.running() {
                return None;
            }
            r = self.shared.cond.wait_timeout(r, Duration::from_secs_f64(left.min(0.05))).unwrap().0;
        }
    }

    /// Put `audio` on the air `gap` s after wall time `after_end` (at once if None or passed),
    /// calling `edge(On)` when it reaches the device and `edge(Off)` PTT_OFF_LAG after it has
    /// played; hardware PTT is keyed its lead (and its command latency) before the audio and
    /// released its tail after. Blocks until the Off edge; returns the real (start, end).
    pub fn play(&self, audio: Vec<f32>, after_end: Option<f64>, gap: f64,
                mut edge: impl FnMut(Edge)) -> (i64, i64) {
        let n = audio.len() as i64;
        let mut want = self.busy_until() + self.pad_for(after_end, gap);
        let (lead, tail) = match &self.ptt {
            Some(p) => {
                let p = p.lock().unwrap_or_else(|e| e.into_inner());
                (p.lead() + p.latency(), p.tail())
            }
            None => (0.0, 0.0),
        };
        let marks = self.ptt_marks(self.ptt.as_ref());
        if lead > 0.0 {
            // room to key the transmitter before the first sample
            let t_key = now() + lead + 0.005;
            let need = self.busy_until()
                + ((t_key - self.on_air(self.busy_until())).max(0.0) * RATE as f64) as i64;
            want = want.max(need);
        }
        let mut keyed = false;
        if let Some(p) = &self.ptt {
            p.lock().unwrap_or_else(|e| e.into_inner()).key_soon(self.on_air(want) - lead);
            sleep_until(self.on_air(want) - lead);
            if self.alive() {
                keyed = true;
                if let Err(e) = p.lock().unwrap_or_else(|e| e.into_inner()).set(true) {
                    log::warn!("ptt: key failed: {e}");
                }
            }
        }
        let (head, tail_x) = if self.monitor.is_some() {
            let h = (0.12 * RATE as f64) as usize;
            (audio[..h.min(audio.len())].to_vec(), audio[audio.len().saturating_sub(h)..].to_vec())
        } else {
            (Vec::new(), Vec::new())
        };
        let id = self.queue(audio, want);
        let (start, end) = self.started(id, 5.0).unwrap_or((want, want + n));
        if keyed && let Some(p) = &self.ptt {
            p.lock().unwrap_or_else(|e| e.into_inner()).unkey_soon(self.on_air(end) + tail);
        }
        self.mark_own(start, end, lead, tail);
        self.tap_send(Event::Ptt { pos: start - marks.0, on: true });
        self.tap_send(Event::Ptt { pos: end + marks.1, on: false });
        if start > want {
            self.shared.health.late.fetch_add(1, Ordering::Relaxed);
        }
        {
            let mut r = self.shared.rep();
            r.end = r.end.max(end);
        }
        if let Some(m) = &self.monitor {
            m.queue.lock().unwrap().push_back((start, end, head, tail_x));
        }
        let ptt = self.ptt.as_ref();
        self.wait_played(start, PTT_ON_LAG, ptt, &mut keyed);
        edge(Edge::On);
        self.wait_played(end, PTT_OFF_LAG, ptt, &mut keyed);
        edge(Edge::Off);
        self.wait_played(end, tail, ptt, &mut keyed);
        if keyed {
            unkey(ptt);
        }
        (start, end)
    }

    /// Wait until `after` s past stream sample `s` on the air, on the clock as it stands each
    /// step (it moves later when the device plays silence while its writer is held up), and
    /// until the writer has handed `s` to the device (unless it stops moving for
    /// `WRITER_WAIT` s). A hardware PTT still keyed (`keyed`) is released as soon as the output's device
    /// fails meanwhile (within 20 ms); the wait then ends at the time on the clock.
    fn wait_played(&self, s: i64, after: f64, ptt: Option<&Arc<Mutex<Box<dyn Ptt>>>>, keyed: &mut bool) {
        // (rendered index, when it last moved): the writer gets `WRITER_WAIT` s without
        // progress before the edge goes by the clock alone
        let mut progress = (self.shared.rendered(), now());
        loop {
            if *keyed && !self.alive() {
                log::warn!("ptt: released: the output device failed");
                unkey(ptt);
                *keyed = false;
            }
            let t = self.on_air(s) + after;
            let n = now();
            if n >= t {
                if !self.alive() || self.shared.handed_over(s) {
                    return;
                }
                let w = self.shared.rendered();
                if w != progress.0 {
                    progress = (w, n);
                } else if n - progress.1 >= WRITER_WAIT {
                    log::warn!("output: the writer has not moved for {WRITER_WAIT} s (sample {s} not handed to the device)");
                    return;
                }
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            sleep_until(t.min(n + 0.02));
        }
    }

    /// Put audio of `n` samples on the air at once, produced while it plays: `produce(offset, len)`
    /// gives the samples [offset, offset + len) when they are queued (`LIVE_AHEAD` before the
    /// writer reaches them), so a level read inside `produce` takes effect within that; `produce`
    /// returning an empty vector ends the audio there. With `key` the hardware PTT is keyed
    /// its lead before the audio and released its tail after (always, also when the writer
    /// dies); without it no PTT device is touched. `edge` as for `play`. Blocks until the Off
    /// edge; returns the real (start, end).
    pub fn play_live(&self, n: usize, mut produce: impl FnMut(usize, usize) -> Vec<f32>, key: bool,
                     mut edge: impl FnMut(Edge)) -> (i64, i64) {
        let ptt = if key { self.ptt.as_ref() } else { None };
        let marks = self.ptt_marks(ptt);
        let (lead, tail) = match ptt {
            Some(p) => {
                let p = p.lock().unwrap_or_else(|e| e.into_inner());
                (p.lead() + p.latency(), p.tail())
            }
            None => (0.0, 0.0),
        };
        let mut want = self.busy_until();
        if lead > 0.0 {
            let t_key = now() + lead + 0.005;
            let need = self.busy_until()
                + ((t_key - self.on_air(self.busy_until())).max(0.0) * RATE as f64) as i64;
            want = want.max(need);
        }
        let mut keyed = false;
        if let Some(p) = ptt {
            p.lock().unwrap_or_else(|e| e.into_inner()).key_soon(self.on_air(want) - lead);
            sleep_until(self.on_air(want) - lead);
            if self.alive() {
                keyed = true;
                if let Err(e) = p.lock().unwrap_or_else(|e| e.into_inner()).set(true) {
                    log::warn!("ptt: key failed: {e}");
                }
            }
        }
        let first = produce(0, LIVE_SEG.min(n));
        let mut off = first.len();
        let id = self.queue(first, want);
        let (start, mut end) = self.started(id, 5.0).unwrap_or((want, want + off as i64));
        self.mark_own(start, start + n as i64, lead, tail);
        self.tap_send(Event::Ptt { pos: start - marks.0, on: true });
        let ahead = (LIVE_AHEAD * RATE as f64) as i64;
        let mut on_sent = false;
        while off < n && off > 0 && self.alive() {
            if !on_sent && now() >= self.on_air(start) + PTT_ON_LAG && self.shared.handed_over(start) {
                edge(Edge::On);
                on_sent = true;
            }
            if self.written() + ahead < end {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let seg = produce(off, LIVE_SEG.min(n - off));
            if seg.is_empty() {
                break;
            }
            off += seg.len();
            let k = seg.len() as i64;
            self.queue(seg, end);
            end += k;
        }
        {
            let mut r = self.shared.rep();
            r.end = r.end.max(end);
        }
        if keyed && let Some(p) = ptt {
            p.lock().unwrap_or_else(|e| e.into_inner()).unkey_soon(self.on_air(end) + tail);
        }
        self.mark_own(start, end, lead, tail);
        self.tap_send(Event::Ptt { pos: end + marks.1, on: false });
        if !on_sent {
            self.wait_played(start, PTT_ON_LAG, ptt, &mut keyed);
            edge(Edge::On);
        }
        self.wait_played(end, PTT_OFF_LAG, ptt, &mut keyed);
        edge(Edge::Off);
        self.wait_played(end, tail, ptt, &mut keyed);
        if keyed {
            unkey(ptt);
        }
        (start, end)
    }

    fn tap_send(&self, e: Event) {
        self.shared.tap_send(e);
    }

    /// Where the transmitter is keyed against a burst, samples: (before its first sample,
    /// after its last). A hardware PTT: its lead and tail; else the host's PTT lines (ON with
    /// the first sample, OFF `PTT_OFF_LAG` after the last).
    fn ptt_marks(&self, ptt: Option<&Arc<Mutex<Box<dyn Ptt>>>>) -> (i64, i64) {
        let r = RATE as f64;
        match ptt {
            Some(p) => {
                let p = p.lock().unwrap_or_else(|e| e.into_inner());
                ((p.lead() * r).round() as i64, (p.tail() * r).round() as i64)
            }
            None => (0, (PTT_OFF_LAG * r).round() as i64),
        }
    }

    /// Whether a hardware PTT device keys the transmitter.
    pub fn has_ptt(&self) -> bool {
        self.ptt.is_some()
    }

    /// The hardware PTT device's (lead + command latency, tail), s: it is keyed that long before
    /// a burst's first sample (the host's `PTT ON`) and released its tail after the last
    /// (`PTT_OFF_LAG` before the host's `PTT OFF`). None: no device.
    pub fn ptt_timing(&self) -> Option<(f64, f64)> {
        self.ptt.as_ref().map(|p| {
            let p = p.lock().unwrap_or_else(|e| e.into_inner());
            (p.lead() + p.latency(), p.tail())
        })
    }

    /// The hardware PTT device, described (None: no device).
    pub fn ptt_describe(&self) -> Option<String> {
        self.ptt.as_ref().map(|p| p.lock().unwrap_or_else(|e| e.into_inner()).describe())
    }

    /// Ask the hardware PTT device whether it answers, without keying it.
    pub fn ptt_check(&self) -> std::io::Result<String> {
        let Some(p) = &self.ptt else { return Err(std::io::Error::other("no PTT device")) };
        p.lock().unwrap_or_else(|e| e.into_inner()).check()
    }

    /// Key the hardware PTT for `secs` with no audio, then release it (also when keying
    /// failed). Returns how long it was held, s.
    pub fn key_for(&self, secs: f64) -> std::io::Result<f64> {
        let Some(p) = &self.ptt else { return Err(std::io::Error::other("no PTT device")) };
        let tail = p.lock().unwrap_or_else(|e| e.into_inner()).tail();
        p.lock().unwrap_or_else(|e| e.into_inner()).key_soon(now());
        let t = now();
        // on the receive input from the key command to the expected release, then to the real one
        if let Some(i) = self.rx.get() {
            i.own_tx(t, t + secs.max(0.0) + tail);
        }
        let r = p.lock().unwrap_or_else(|e| e.into_inner()).set(true);
        p.lock().unwrap_or_else(|e| e.into_inner()).unkey_soon(t + secs.max(0.0));
        if r.is_ok() {
            thread::sleep(Duration::from_secs_f64(secs.max(0.0)));
        }
        let held = now() - t;
        let u = p.lock().unwrap_or_else(|e| e.into_inner()).set(false);
        if let Some(i) = self.rx.get() {
            i.own_tx(t, now() + tail);
        }
        r?;
        u?;
        Ok(held)
    }

    /// Wait until everything queued has played, + `extra` s.
    pub fn drain(&self, extra: f64) {
        let end = self.shared.rep().end;
        self.wait_played(end, extra, None, &mut false);
    }

    pub fn stop(&self) {
        self.shared.stop();
    }

    /// Release the hardware PTT (at exit).
    pub fn release_ptt(&self) {
        if let Some(p) = &self.ptt {
            if let Err(e) = p.lock().unwrap_or_else(|e| e.into_inner()).set(false) {
                log::warn!("ptt: unkey failed: {e}");
            }
        }
    }

    /// Release the hardware PTT and close its device (serial port, HID device, connection),
    /// so that it can be opened again while this output is still referenced (a port opened
    /// exclusively, as on Windows, is free once this returns). Keying it afterwards fails.
    /// Bounded in time: the release by each device's own timeout, the close by its owner's
    /// (a rig thread that does not end is left running, `RigHandle`).
    pub fn close_ptt(&self) {
        if let Some(p) = &self.ptt {
            let mut g = p.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = g.set(false) {
                log::error!("ptt: unkey failed at close: {e}: PTT release NOT confirmed, check the transmitter");
            }
            let what = g.describe();
            *g = Box::new(ClosedPtt(what));
        }
    }
}

/// A hardware PTT whose device was closed (`Output::close_ptt`).
struct ClosedPtt(String);

impl Ptt for ClosedPtt {
    fn set(&mut self, on: bool) -> std::io::Result<()> {
        if on { Err(std::io::Error::other("the PTT device is closed")) } else { Ok(()) }
    }
    fn lead(&self) -> f64 {
        0.0
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn describe(&self) -> String {
        format!("{} (closed)", self.0)
    }
    fn check(&mut self) -> std::io::Result<String> {
        Err(std::io::Error::other("the PTT device is closed"))
    }
}

/// Release a hardware PTT (a failure is logged).
fn unkey(ptt: Option<&Arc<Mutex<Box<dyn Ptt>>>>) {
    if let Some(p) = ptt {
        if let Err(e) = p.lock().unwrap_or_else(|e| e.into_inner()).set(false) {
            log::warn!("ptt: unkey failed: {e}");
        }
    }
}

/// A writer for tests and for running with no sound device: plays at the wall clock's rate
/// into nothing (or into `sink`, e.g. a loopback), written on its demand like a device with
/// `tlength` of queue.
pub fn spawn_clock_writer(shared: Arc<OutputShared>,
                          mut sink: Option<Box<dyn FnMut(&[f32]) + Send>>) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("verityrf-writer".into())
        .spawn(move || {
            let t0 = now();
            let chunk = shared.chunk as f64 / RATE as f64;
            let mut k = 0u64;
            let s2 = shared.clone();
            run_writer(&shared, |x| {
                // the device has room once the sample `tlength` ahead of now is due
                k += 1;
                sleep_until(t0 + k as f64 * chunk - s2.tlength);
                if let Some(f) = sink.as_mut() {
                    f(x);
                }
                Ok(())
            }, || None);
        })
        .expect("writer thread")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ptt::Ptt;
    use crate::record::{Event, Tap};

    #[test]
    fn mixer_places_bursts() {
        let mut m = BurstMixer::new();
        let mut out = vec![0f32; 256];
        m.queue(1, 300, vec![1.0; 100]);
        assert!(m.fill(&mut out).is_empty());
        assert!(out.iter().all(|&s| s == 0.0));
        let st = m.fill(&mut out); // [256, 512)
        assert_eq!(st, vec![Started { id: 1, start: 300, end: 400 }]);
        assert_eq!(out[43], 0.0);
        assert_eq!(out[44], 1.0);
        assert_eq!(out[143], 1.0);
        assert_eq!(out[144], 0.0);
        assert_eq!(m.pending(), 0);
    }

    #[test]
    fn mixer_late_and_queued_behind() {
        let mut m = BurstMixer::new();
        let mut out = vec![0f32; 256];
        m.fill(&mut out);
        m.fill(&mut out); // w = 512
        // due at 100: passed, goes out at once (512); the next due at 600 waits for its end
        m.queue(1, 100, vec![1.0; 300]);
        m.queue(2, 600, vec![2.0; 10]);
        let st = m.fill(&mut out);
        assert_eq!(st, vec![Started { id: 1, start: 512, end: 812 }]);
        let st = m.fill(&mut out); // [768, 1024)
        assert_eq!(st, vec![Started { id: 2, start: 812, end: 822 }]);
        assert_eq!(out[812 - 768 - 1], 1.0);
        assert_eq!(out[812 - 768], 2.0);
        assert_eq!(out[822 - 768], 0.0);
    }

    #[test]
    fn mixer_burst_spanning_chunks() {
        let mut m = BurstMixer::new();
        let mut out = vec![0f32; 256];
        let x: Vec<f32> = (0..1000).map(|i| i as f32).collect();
        m.queue(7, 10, x);
        let mut all = Vec::new();
        for _ in 0..5 {
            m.fill(&mut out);
            all.extend_from_slice(&out);
        }
        for i in 0..1000 {
            assert_eq!(all[10 + i], i as f32);
        }
        assert_eq!(all[1010], 0.0);
    }

    #[test]
    fn play_lands_where_asked() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a wall-clock writer: a burst asked 0.3 s after a moment lands there on the air, PTT
        // ON with its first sample and OFF 0.045 s after its last
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let out = Output::new(shared, None);
        thread::sleep(Duration::from_millis(100));
        let t_ref = now();
        let mut edges = Vec::new();
        let (s, e) = out.play(vec![0.5; 4800], Some(t_ref), 0.3, |ed| edges.push((ed, now())));
        assert_eq!(e - s, 4800);
        let on_air = out.on_air(s);
        assert!((on_air - (t_ref + 0.3)).abs() < 0.001, "on air {:.4}", on_air - t_ref);
        assert_eq!(edges[0].0, Edge::On);
        assert!((edges[0].1 - on_air).abs() < 0.01);
        assert!((edges[1].1 - (out.on_air(e) + PTT_OFF_LAG)).abs() < 0.01);
        // at once when the moment has passed: margin + chunk ahead of the writer
        let t = now();
        let (s2, _) = out.play(vec![0.5; 480], Some(t - 1.0), 0.1, |_| {});
        let lat = out.on_air(s2) - t;
        assert!(lat > 0.0 && lat < 0.04 + MARGIN + 0.02, "latency {lat}");
        assert_eq!(out.late(), 0);
    }

    #[test]
    fn transmissions_are_marked_on_the_receive_input() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // the receive input (its stream at the wall clock) holds each burst as the station's own,
        // from OWN_LEAD before its first sample to OWN_GUARD after its last, on the air
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let inp = Arc::new(Input::link());
        inp.feed_at(&vec![0.0; RATE as usize], now());
        let out = Output::new(shared, None);
        assert!(out.mark_on(inp.clone()));
        assert!(!out.mark_on(inp.clone()));
        let (s, e) = out.play(vec![0.5; 24000], None, 0.0, |_| {});
        let c = inp.lock();
        let blk = |t: f64| c.sample_at(t) / crate::BLOCK as i64;
        let (t0, t1) = (out.on_air(s), out.on_air(e));
        assert!(!c.is_own(blk(t0 - 0.1)));
        assert!(c.is_own(blk(t0 - 0.03)) && c.is_own(blk(0.5 * (t0 + t1))));
        assert!(c.is_own(blk(t1 + crate::input::OWN_GUARD - 0.05)));
        assert!(!c.is_own(blk(t1 + crate::input::OWN_GUARD + 0.1)));
    }

    #[test]
    fn a_stuck_recording_never_holds_up_play() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a tap nobody reads, full after two events: bursts land as without it, PTT marks and
        // rendered audio are dropped and counted
        let (tap, _rx) = Tap::new(2);
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        assert!(shared.set_tap(tap.clone()));
        assert!(!shared.set_tap(tap.clone()));
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let out = Output::new(shared, None);
        thread::sleep(Duration::from_millis(100));
        for k in 0..3 {
            let t_ref = now();
            let (s, e) = out.play(vec![0.5; 4800], Some(t_ref), 0.2, |_| {});
            assert_eq!(e - s, 4800);
            let err = out.on_air(s) - (t_ref + 0.2);
            assert!(err.abs() < 0.001, "burst {k}: {err}");
        }
        assert_eq!(out.late(), 0);
        assert!(tap.dropped() > 50, "{}", tap.dropped());
    }

    #[test]
    fn the_tap_gets_bursts_and_ptt_marks() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (tap, rx) = Tap::new(10_000);
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        shared.set_tap(tap);
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let out = Output::new(shared, Some(Box::new(Rec(log))));
        let (s, e) = out.play(vec![0.5; 1000], None, 0.0, |_| {});
        thread::sleep(Duration::from_millis(100));
        let ev: Vec<Event> = rx.try_iter().collect();
        let marks: Vec<(i64, bool)> = ev.iter().filter_map(|e| match e {
            Event::Ptt { pos, on } => Some((*pos, *on)),
            _ => None,
        }).collect();
        // the hardware PTT's lead (0.05 s) and tail (0.02 s)
        assert_eq!(marks, vec![(s - 2400, true), (e + 960, false)]);
        let mut got = Vec::new();
        for x in &ev {
            if let Event::Tx { pos, x } = x {
                for (i, &v) in x.iter().enumerate() {
                    if v != 0.0 {
                        got.push(pos + i as i64);
                    }
                }
            }
        }
        assert_eq!(got.first(), Some(&s));
        assert_eq!(got.last(), Some(&(e - 1)));
        assert_eq!(got.len(), 1000);
    }

    struct Rec(Arc<Mutex<Vec<(bool, f64)>>>);
    impl Ptt for Rec {
        fn set(&mut self, on: bool) -> std::io::Result<()> {
            self.0.lock().unwrap().push((on, now()));
            Ok(())
        }
        fn lead(&self) -> f64 { 0.05 }
        fn tail(&self) -> f64 { 0.02 }
        fn describe(&self) -> String { "rec".into() }
    }

    #[test]
    fn a_callback_writer_with_uneven_buffers_plays_a_burst_whole() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a device callback asking for 2-22 ms at a time, sometimes several callbacks back to
        // back and then a pause: every burst comes out sample for sample, with nothing between
        // its samples, and so does the tap
        let (tap, rx) = Tap::new(100_000);
        let shared = OutputShared::new(0.0, CHUNK, None);
        shared.set_tap(tap);
        let played = Arc::new(Mutex::new(Vec::<f32>::new()));
        let (sh, pl) = (shared.clone(), played.clone());
        let dev = thread::spawn(move || {
            let sizes = [96usize, 1056, 192, 480, 240, 960, 144, 288, 1024, 48];
            let t0 = now();
            let mut n = 0usize;
            let mut buf = Vec::new();
            for k in 0.. {
                if sh.stopped() {
                    break;
                }
                // three callbacks at once every fourth time, then the device catches up
                let m = sizes[k % sizes.len()];
                buf.resize(m, 0.0);
                sh.render(&mut buf);
                pl.lock().unwrap().extend_from_slice(&buf);
                n += m;
                sh.report(sh.rendered(), now(), m as f64 / RATE as f64);
                if k % 4 != 3 {
                    sleep_until(t0 + n as f64 / RATE as f64);
                }
            }
        });
        assert!(shared.wait_started(2.0));
        let out = Output::new(shared.clone(), None);
        let mut spans = Vec::new();
        for b in 0..3 {
            let burst: Vec<f32> = (0..30_000).map(|i| 1.0 + i as f32 + b as f32 * 1e5).collect();
            spans.push(out.play(burst, None, 0.0, |_| {}));
        }
        thread::sleep(Duration::from_millis(50));
        shared.stop();
        dev.join().unwrap();
        let played = played.lock().unwrap();
        let mut tapped = vec![0f32; played.len()];
        for e in rx.try_iter() {
            if let Event::Tx { pos, x } = e {
                tapped[pos as usize..pos as usize + x.len()].copy_from_slice(&x);
            }
        }
        for (b, &(s, e)) in spans.iter().enumerate() {
            assert_eq!(e - s, 30_000);
            for (i, k) in (s..e).enumerate() {
                let want = 1.0 + i as f32 + b as f32 * 1e5;
                assert_eq!(played[k as usize], want, "burst {b}: sample {i} played as {}", played[k as usize]);
                assert_eq!(tapped[k as usize], want, "burst {b}: sample {i} tapped as {}", tapped[k as usize]);
            }
        }
        assert_eq!(out.late(), 0);
    }

    #[test]
    fn play_live_is_contiguous_and_follows_the_level() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // 0.5 s produced in segments: the samples land back to back, a level changed while it
        // plays shows in the later segments, and without `key` the PTT device is not touched
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let got = Arc::new(Mutex::new(Vec::<f32>::new()));
        let g2 = got.clone();
        let _w = spawn_clock_writer(shared.clone(), Some(Box::new(move |x: &[f32]| g2.lock().unwrap().extend_from_slice(x))));
        assert!(shared.wait_started(2.0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let out = Output::new(shared.clone(), Some(Box::new(Rec(log.clone()))));
        let n = RATE as usize / 2;
        let level = Arc::new(Mutex::new(0.5f32));
        let l2 = level.clone();
        let t0 = now();
        let mut edges = Vec::new();
        let (s, e) = out.play_live(n, |off, len| {
            if off >= n / 2 {
                *l2.lock().unwrap() = 0.25;
            }
            vec![*l2.lock().unwrap(); len]
        }, false, |ed| edges.push(ed));
        assert_eq!(e - s, n as i64);
        assert!(now() - t0 >= 0.5);
        assert_eq!(edges, vec![Edge::On, Edge::Off]);
        assert!(log.lock().unwrap().is_empty());
        thread::sleep(Duration::from_millis(100));
        let x = got.lock().unwrap().clone();
        let a = &x[s as usize..e as usize];
        assert!(a[..n / 2].iter().all(|&v| v == 0.5));
        assert!(a[n / 2 + LIVE_SEG..].iter().all(|&v| v == 0.25));
        assert!(a.iter().all(|&v| v > 0.0), "a gap in the audio");
        assert_eq!(x[e as usize], 0.0);
        // the level of what was rendered
        let (rms, pk) = shared.level(10.0);
        assert!(pk > -6.1 && pk < -5.9, "peak {pk}");
        assert!(rms < pk);
        // with `key`: keyed before and released after
        let (s, e) = out.play_live(4800, |_, len| vec![0.1; len], true, |_| {});
        assert_eq!(e - s, 4800);
        let l = log.lock().unwrap().clone();
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false]);
        // an empty segment ends it early
        let (s, e) = out.play_live(48000, |off, len| if off >= 4800 { Vec::new() } else { vec![0.1; len] }, false, |_| {});
        assert_eq!(e - s, 4800);
    }

    #[test]
    fn key_for_keys_and_releases() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let out = Output::new(shared.clone(), None);
        assert!(!out.has_ptt());
        assert!(out.key_for(0.1).is_err());
        let log = Arc::new(Mutex::new(Vec::new()));
        let out = Output::new(shared, Some(Box::new(Rec(log.clone()))));
        assert_eq!(out.ptt_describe().as_deref(), Some("rec"));
        let held = out.key_for(0.2).unwrap();
        assert!(held >= 0.2 && held < 0.4, "{held}");
        let l = log.lock().unwrap().clone();
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false]);
    }

    #[test]
    fn key_for_is_marked_on_the_receive_input() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a PTT test is the station's own transmission on the receive input, keyed to released +
        // guard
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let inp = Arc::new(Input::link());
        inp.feed_at(&vec![0.0; RATE as usize], now());
        let out = Output::new(shared, Some(Box::new(Rec(Arc::new(Mutex::new(Vec::new()))))));
        assert!(out.mark_on(inp.clone()));
        let t0 = now();
        out.key_for(0.3).unwrap();
        let t1 = now();
        let c = inp.lock();
        let blk = |t: f64| c.sample_at(t) / crate::BLOCK as i64;
        assert!(!c.is_own(blk(t0 - 0.1)));
        assert!(c.is_own(blk(t0)) && c.is_own(blk(0.5 * (t0 + t1))) && c.is_own(blk(t1)));
        assert!(c.is_own(blk(t1 + crate::input::OWN_GUARD - 0.05)));
        assert!(!c.is_own(blk(t1 + crate::input::OWN_GUARD + 0.2)));
    }

    #[test]
    fn max_key_down_releases_the_hardware_only() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a 2 s burst on a PTT held to 0.3 s: the device is released 0.3 s after keying (its
        // lead before the audio; the watchdog's poll and the scheduler add to that), while
        // the burst plays to its end and both edges (the client's PTT ON / PTT OFF) come as usual
        use crate::ptt::Guarded;
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let trips = Arc::new(Mutex::new(0));
        let t2 = trips.clone();
        let g = Guarded::new(Box::new(Rec(log.clone())), 0.3,
                             Some(Box::new(move |_| *t2.lock().unwrap() += 1)));
        let out = Output::new(shared, Some(Box::new(g)));
        let mut edges = Vec::new();
        let (s, e) = out.play(vec![0.5; 2 * RATE as usize], None, 0.0, |ed| edges.push((ed, now())));
        assert_eq!(e - s, 2 * RATE as i64);
        assert_eq!(edges.iter().map(|x| x.0).collect::<Vec<_>>(), vec![Edge::On, Edge::Off]);
        assert!(edges[1].1 - edges[0].1 > 1.95);
        let l = log.lock().unwrap().clone();
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false, false]);
        let held = l[1].1 - l[0].1;
        // held to the limit, then released while the burst still had at least 0.5 s to play
        assert!(held >= 0.29, "held {held}");
        assert!(l[1].1 < edges[1].1 - 0.5, "released {:.3} s before the burst's end", edges[1].1 - l[1].1);
        assert_eq!(*trips.lock().unwrap(), 1);
    }

    #[test]
    fn a_failed_output_releases_ptt_at_once() {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // a 2 s burst whose device fails 0.4 s in: the PTT device is released within the
        // watch step, the edges still come
        let shared = OutputShared::new(TLENGTH_MS as f64 / 1000.0, CHUNK, None);
        let _w = spawn_clock_writer(shared.clone(), None);
        assert!(shared.wait_started(2.0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let out = Output::new(shared.clone(), Some(Box::new(Rec(log.clone()))));
        let sh = shared.clone();
        let lost = Arc::new(Mutex::new(0.0));
        let l2 = lost.clone();
        let k = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            *l2.lock().unwrap() = now();
            sh.device_lost();
        });
        let mut edges = Vec::new();
        out.play(vec![0.5; 2 * RATE as usize], None, 0.0, |ed| edges.push(ed));
        k.join().unwrap();
        assert_eq!(edges, vec![Edge::On, Edge::Off]);
        let l = log.lock().unwrap().clone();
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false]);
        let after = l[1].1 - *lost.lock().unwrap();
        assert!((0.0..0.05).contains(&after), "released {after:.3} s after the failure");
        // a burst asked for while the device is away keys nothing
        log.lock().unwrap().clear();
        out.play(vec![0.5; 4800], None, 0.0, |_| {});
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn reports_never_wait_and_the_clock_is_placed_again_after_a_gap() {
        // the reference input has no samples yet: the report returns at once and stream index 0
        // is placed at the first report after the input has some
        let inp = Arc::new(Input::link());
        let sh = OutputShared::new(0.04, CHUNK, Some(inp.clone()));
        let t = now();
        sh.report(4800, t, 0.04);
        assert!(now() - t < 0.05);
        assert_eq!(sh.anchor_at(0).0, None);
        inp.feed_at(&vec![0.0; 48000], t);
        sh.report(9600, t + 0.1, 0.04);
        assert!(sh.anchor_at(0).0.is_some());
        // the device goes away for 2 s: queued bursts dropped, the write index moved on by the
        // gap, the clock placed afresh at the next report
        let mut m = BurstMixer::new();
        m.queue(1, 0, vec![1.0; 10]);
        m.skip(96000);
        assert_eq!((m.written(), m.pending()), (96000, 0));
        sh.device_lost();
        assert!(!sh.running());
        let w0 = sh.rendered();
        sh.device_back(96000);
        assert!(sh.running());
        assert_eq!(sh.rendered(), w0 + 96000);
        inp.feed_at(&vec![0.0; 3 * 48000], t + 3.0);
        sh.report(9600 + 3 * 48000, t + 3.1, 0.04);
        sh.settle();
        let r = sh.rep();
        assert_eq!(r.t0a.recent.len(), 1);
        assert_eq!(r.n0a.recent.len(), 1);
        assert_eq!(r.n0a.segs.back().map(|x| x.0), Some(w0 + 96000));
        assert!(r.reanchor.is_none());
    }

    #[test]
    fn a_report_never_waits_for_the_reference_input() {
        // the input's lock held for 0.3 s (its own work): the writer's reports return at once,
        // and the estimates on the input's clock are placed by the next reader, in order
        let inp = Arc::new(Input::link());
        let sh = OutputShared::new(0.04, CHUNK, Some(inp.clone()));
        let t = now();
        inp.feed_at(&vec![0.0; 48000], t);
        let (held, go) = (Arc::new(std::sync::Barrier::new(2)), inp.clone());
        let h = held.clone();
        let holder = thread::spawn(move || {
            let _g = go.lock();
            h.wait();
            thread::sleep(Duration::from_millis(300));
        });
        held.wait();
        let a = now();
        for k in 0..50 {
            sh.report(4800 + 96 * k, t + 0.1 + 0.002 * k as f64, 0.04);
        }
        sh.ran_dry(9600);
        sh.report(20_000, t + 0.5, 0.04);
        assert!(now() - a < 0.05, "reports took {:.3} s", now() - a);
        holder.join().unwrap();
        // the reports 2 ms apart: one estimate per 10-12 ms, then the restart and its estimate
        let pending = sh.rep().n_pending.len();
        assert!((10..=12).contains(&pending), "{pending}");
        let (n0, _) = sh.anchor_at(20_000);
        assert!(sh.rep().n_pending.is_empty());
        assert!((n0.unwrap() - (inp.sample_at(t + 0.54) - 20_000)).abs() <= 1, "{n0:?}");
        let n_old = sh.anchor_at(4800).0.unwrap();
        assert!((n_old - (inp.sample_at(t + 0.14) - 4800)).abs() <= 1, "{n_old}");
    }

    #[test]
    fn the_clock_takes_the_least_estimate_and_steps_later_from_the_silence_on() {
        let mut a = Anchor::default();
        assert_eq!(a.at(0), None);
        // estimates jitter late: the least is kept, a single late one does not move it
        for (k, e) in [10.004, 10.001, 10.003, 10.050, 10.002].iter().enumerate() {
            a.push(*e, 1000 * k as i64, 0.02);
        }
        assert_eq!(a.at(0), Some(10.001));
        // two in a row 0.3 s later: playback moved later from the report before them on
        a.push(10.302, 5000, 0.02);
        a.push(10.301, 6000, 0.02);
        assert_eq!(a.segs.len(), 2);
        assert_eq!(a.at(3999), Some(10.001));
        assert_eq!(a.at(4000), Some(10.301));
        assert_eq!(a.at(9000), Some(10.301));
        // a restart places the next estimate as is from the given sample
        a.restart(7000);
        a.push(10.5, 7500, 0.02);
        assert_eq!(a.at(6999), Some(10.301));
        assert_eq!(a.at(7000), Some(10.5));
        a.push(10.49, 8000, 0.02);
        assert_eq!(a.at(7000), Some(10.49));
        assert_eq!(a.at(i64::MIN), Some(10.001));
    }

    /// A blocking device on the wall clock with `tl` s of queue: a write waits for room, and
    /// when the queue has run dry the device has played silence meanwhile, so what is written
    /// next plays later. Records the wall time each written chunk starts to play.
    struct SimDevice {
        tl: f64,
        end: f64,
        starts: Vec<f64>,
    }

    impl SimDevice {
        fn write(&mut self, x: &[f32]) {
            let d = x.len() as f64 / RATE as f64;
            sleep_until(self.end - (self.tl - d));
            let start = self.end.max(now());
            self.end = start + d;
            self.starts.push(start);
        }
        /// Wall time stream sample `s` played at (chunks of `CHUNK`).
        fn played(&self, s: i64) -> f64 {
            self.starts[s as usize / CHUNK] + (s as usize % CHUNK) as f64 / RATE as f64
        }
    }

    /// Bursts with a hardware PTT through a writer held up for 0.15 s every ~0.3 s (the device
    /// plays silence each time): the edges and the PTT stay on the audio as it really played.
    fn stalls_keep_edges_on_the_audio(reference: bool) {
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let tl = TLENGTH_MS as f64 / 1000.0;
        let input = reference.then(|| Arc::new(Input::link()));
        let stop = Arc::new(AtomicBool::new(false));
        let feeder = input.clone().map(|inp| {
            // the device's capture side: 10 ms reads stamped on the wall clock
            let stop = stop.clone();
            thread::spawn(move || {
                let t0 = now();
                let mut k = 0u64;
                while !stop.load(Ordering::SeqCst) {
                    k += 1;
                    let t = t0 + k as f64 * 0.01;
                    sleep_until(t);
                    inp.feed_at(&[0.0; 480], t);
                }
            })
        });
        if let Some(inp) = &input {
            while inp.n() == 0 {
                thread::sleep(Duration::from_millis(5));
            }
        }
        let shared = OutputShared::new(tl, CHUNK, input.clone());
        let dev = Arc::new(Mutex::new(SimDevice { tl, end: now(), starts: Vec::new() }));
        let d2 = dev.clone();
        let sh = shared.clone();
        let writer = thread::spawn(move || {
            let mut k = 0u64;
            run_writer(&sh, |x| {
                k += 1;
                if k % 60 == 0 {
                    thread::sleep(Duration::from_millis(150));
                }
                d2.lock().unwrap().write(x);
                Ok(())
            }, || None);
        });
        assert!(shared.wait_started(2.0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let out = Output::new(shared.clone(), Some(Box::new(Rec(log.clone()))));
        let mut worst = (0f64, 0f64, 0f64, 0f64);
        for b in 0..4 {
            log.lock().unwrap().clear();
            let mut edges = Vec::new();
            let (s, e) = out.play(vec![0.5; 4800 + 9000 * b], None, 0.0, |ed| edges.push((ed, now())));
            let d = dev.lock().unwrap();
            let (a_on, a_off) = (d.played(s), d.played(e - 1) + 1.0 / RATE as f64);
            drop(d);
            let l = log.lock().unwrap().clone();
            assert_eq!(edges.iter().map(|x| x.0).collect::<Vec<_>>(), vec![Edge::On, Edge::Off]);
            assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), vec![true, false]);
            let on = edges[0].1 - a_on;
            let off = edges[1].1 - (a_off + PTT_OFF_LAG);
            let key = a_on - l[0].1;
            let unkey = l[1].1 - a_off;
            // the host's edges never before the audio and at most the device queue after it
            // (an edge due while the writer refills the queue after a stall waits for the
            // clock's next report); the transmitter keyed at least its lead before the audio
            // and released at least its tail after (after the host's PTT OFF, which comes later)
            let within = -0.002..tl + 0.01;
            assert!(within.contains(&on), "burst {b}: PTT ON {on:+.3} s from the audio");
            assert!(within.contains(&off), "burst {b}: PTT OFF {off:+.3} s from the audio's end");
            assert!(key >= 0.05 - 0.002, "burst {b}: keyed {key:.3} s before the audio");
            // afterwards the clock still maps the burst's samples to where they played
            let (cs, ce) = (out.on_air(s) - a_on, out.on_air(e) - a_off);
            assert!(within.contains(&cs) && within.contains(&ce),
                    "burst {b}: on the clock {cs:+.3} / {ce:+.3} s from the audio");
            assert!(unkey >= 0.02 - 0.002 && unkey < PTT_OFF_LAG + tl + 0.01,
                    "burst {b}: released {unkey:.3} s after the audio");
            worst = (worst.0.max(on.abs()), worst.1.max(off.abs()), worst.2.max(key), worst.3.max(unkey));
        }
        // the device did play silence between writes
        let st = dev.lock().unwrap().starts.clone();
        let dry = st.windows(2).filter(|w| w[1] - w[0] > CHUNK as f64 / RATE as f64 + 0.05).count();
        assert!(dry >= 5, "{dry} underruns");
        eprintln!("reference {reference}: worst on {:.4} off {:.4} key {:.4} unkey {:.4}; {dry} underruns",
                  worst.0, worst.1, worst.2, worst.3);
        shared.stop();
        writer.join().unwrap();
        stop.store(true, Ordering::SeqCst);
        if let Some(f) = feeder {
            f.join().unwrap();
        }
    }

    #[test]
    fn stalls_keep_edges_on_the_audio_wall_clock() {
        stalls_keep_edges_on_the_audio(false);
    }

    #[test]
    fn stalls_keep_edges_on_the_audio_reference_input() {
        stalls_keep_edges_on_the_audio(true);
    }
}
