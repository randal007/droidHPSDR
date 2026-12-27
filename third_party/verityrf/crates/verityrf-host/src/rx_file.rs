//! Receiving a recording offline: the listener's link machine, the hearing and the idle
//! monitor run on a recording of a caller's transmissions as the engine runs them on a sound
//! card (a call answered, the link's frames decoded and delivered); the station's own
//! transmissions are rendered and their air time passed, never played. Three clocks:
//!
//! - [`RxClock::Ideal`]: the stream clock advances only by waiting for audio, so every decode
//!   finishes the moment its audio is in (an infinitely fast receiver; decode time limits off).
//!   The run takes the receive work's own time: how much CPU the recording costs at most.
//! - [`RxClock::Cpu`]: the stream clock also advances by the time the work takes on this CPU,
//!   with idle time skipped: one core doing everything in turn, as on a single-core computer,
//!   decodes as late as they would be live (time limits on), faster than real time when the
//!   CPU keeps up.
//! - [`RxClock::Wall`]: real time: the recording is fed at its own pace by a thread of its own
//!   into the engine's input, the idle monitor polls on another every 50 ms, waits sleep.
//!
//! The report gives every burst heard (its span, what it was, how long after its end it was
//! known and the work it took), the host lines, the bytes delivered, the time per part
//! (naming and block levels, frame decodes by stage, rendering, the idle monitor) and the
//! work against the recording's length.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use verityrf_audio::{Input, InputCore, BLOCK};
use verityrf_modem::cq::{self, Monitor};
use verityrf_modem::rx::{FrameRx, Spent};

use crate::hearing::{Ear, Hearing};
use crate::iface::*;
use crate::modem_dsp::ModemDsp;
use crate::protocol::{CALLER_TURNAROUND, DATA_WAIT, LISTENER_TURNAROUND, ONSET_WAIT, REQUEST_REPLY};
use crate::runner::{Listener, EARLY_REPLY};

/// Input rate.
pub const RATE: f64 = crate::protocol::RATE as f64;
const B: i64 = BLOCK as i64;
/// s between the idle monitor's polls.
const MONITOR_EVERY: f64 = 0.05;
/// s from asking for a transmission to its first sample on the air (the output's queue).
const TX_LATENCY: f64 = 0.02;

/// How the stream clock runs (module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxClock {
    Ideal,
    Cpu,
    Wall,
}

impl std::str::FromStr for RxClock {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "ideal" => Ok(RxClock::Ideal),
            "cpu" => Ok(RxClock::Cpu),
            "wall" => Ok(RxClock::Wall),
            _ => Err(format!("unknown clock {s} (ideal, cpu or wall)")),
        }
    }
}

/// The run's settings.
#[derive(Debug, Clone)]
pub struct RxOptions {
    pub bw: u32,
    /// The station's calls (the listener answers requests to them).
    pub mycalls: Vec<String>,
    pub clock: RxClock,
    /// The idle monitor runs too (as in the engine).
    pub monitor: bool,
    /// The monitor watches for KISS broadcasts too (the KISS port served).
    pub kiss: bool,
    /// s of silence after the recording before the run stops.
    pub tail: f64,
    /// The weak-link paths.
    pub weak_links: bool,
    /// The receivers are warmed before the run (one frame per level decoded once).
    pub warm: bool,
    /// The table set heard.
    pub set: vara_dsp::table_set::TableSet,
}

impl Default for RxOptions {
    fn default() -> Self {
        RxOptions { bw: 2300, mycalls: Vec::new(), clock: RxClock::Cpu, monitor: true,
                    kiss: true, tail: 3.0, weak_links: false, warm: true, set: vara_dsp::table_set::TableSet::Pre2027 }
    }
}

/// What one listening window brought.
#[derive(Debug, Clone, PartialEq)]
pub struct BurstRec {
    /// Stream seconds of the burst's start and end (None: nothing heard).
    pub span: Option<(f64, f64)>,
    /// "control NAME", "frame Ln CRC ok", "frame Ln CRC failed", "energy, no frame" or
    /// "nothing".
    pub what: String,
    /// Frame bytes (a good frame's).
    pub bytes: usize,
    /// Levels tried, the first first.
    pub tried: Vec<i32>,
    /// s after the burst's end it was known (the stream clock).
    pub late: Option<f64>,
    /// s of work in the window (waiting for audio left out).
    pub work: f64,
    /// The latest it may be known (s after its end) for this station's answer to start in the
    /// other station's reply window: a connect request's, a control burst's or a frame's.
    pub deadline: Option<f64>,
    /// Stream second the window ended.
    pub at: f64,
}

impl BurstRec {
    /// Known too late for this station's answer to start in the other station's reply window.
    pub fn missed(&self) -> bool {
        matches!((self.late, self.deadline), (Some(l), Some(d)) if l > d)
    }
}

/// Seconds and count of a part of the work.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Part {
    pub secs: f64,
    pub n: u64,
}

impl Part {
    fn add(&mut self, s: f64) {
        self.secs += s;
        self.n += 1;
    }
}

/// The run's results.
#[derive(Debug, Clone, Default)]
pub struct RxReport {
    /// s of recording.
    pub audio: f64,
    /// s the run took (warm-up left out).
    pub elapsed: f64,
    /// s building and warming the receivers.
    pub warm: f64,
    /// Stream seconds the run ended at.
    pub stream_end: f64,
    pub bursts: Vec<BurstRec>,
    /// (stream s, line) of the host interface.
    pub lines: Vec<(f64, String)>,
    pub delivered: Vec<u8>,
    /// Listening windows (naming, block levels, frame decodes, all but waits).
    pub hear: Part,
    /// The link receiver's frame decodes, by part and stage.
    pub decode: Spent,
    /// The machine's questions (span namings, readings, block levels).
    pub query: Part,
    /// The station's transmissions rendered.
    pub render: Part,
    /// The idle monitor's polls.
    pub monitor: Part,
}

impl RxReport {
    /// The work's seconds: the windows, questions, renders and monitor polls.
    pub fn work(&self) -> f64 {
        self.hear.secs + self.query.secs + self.render.secs + self.monitor.secs
    }

    /// The report as text: one line per burst, the host lines, the parts and the totals.
    pub fn text(&self, bursts: bool) -> String {
        let mut s = String::new();
        if bursts {
            for b in &self.bursts {
                if b.span.is_none() {
                    continue;
                }
                let (b0, b1) = b.span.unwrap();
                let late = b.late.map(|l| format!("{l:+7.2}")).unwrap_or_else(|| "      -".into());
                let miss = if b.missed() { " LATE" } else { "" };
                s.push_str(&format!("{b0:8.2} {b1:8.2}  {:<34} {:>4} B  known {late} s after its end{miss}, work {:6.3} s  tried {:?}\n",
                                    b.what, b.bytes, b.work, b.tried));
            }
            for (t, l) in &self.lines {
                s.push_str(&format!("{t:8.2}  < {l}\n"));
            }
        }
        let a = self.audio.max(1e-9);
        let row = |name: &str, secs: f64, n: u64| format!("  {name:<28} {secs:8.3} s  {:6.3} x real time  ({n})\n", secs / a);
        s.push_str(&format!("work by part (recording {:.1} s):\n", self.audio));
        let d = &self.decode;
        s.push_str(&row("listening windows", self.hear.secs, self.hear.n));
        s.push_str(&row(" of which frame decodes", d.total(), d.stages.iter().map(|x| x.1).sum()));
        s.push_str(&row("   12 kHz + analytic", d.prep, 0));
        s.push_str(&row("   receiver passes", d.burst, 0));
        s.push_str(&row("   S/N reading", d.reading, 0));
        s.push_str(&row("   cheap stage", d.stages[0].0, d.stages[0].1));
        s.push_str(&row("   timing retries", d.stages[1].0, d.stages[1].1));
        s.push_str(&row(" naming, levels, rest", (self.hear.secs - d.total()).max(0.0), 0));
        s.push_str(&row("questions", self.query.secs, self.query.n));
        s.push_str(&row("rendering this station's bursts", self.render.secs, self.render.n));
        s.push_str(&row("idle monitor", self.monitor.secs, self.monitor.n));
        s.push_str(&row("all", self.work(), 0));
        let heard = self.bursts.iter().filter(|b| b.span.is_some()).count();
        let late: Vec<f64> = self.bursts.iter().filter_map(|b| b.late).collect();
        let worst = late.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let mean = late.iter().sum::<f64>() / late.len().max(1) as f64;
        let missed = self.bursts.iter().filter(|b| b.missed()).count();
        s.push_str(&format!("{heard} bursts heard; known after their end: mean {mean:.2} s, worst {}; {missed} too late to answer in time; {} bytes delivered\n",
                            if late.is_empty() { "-".into() } else { format!("{worst:.2} s") }, self.delivered.len()));
        s.push_str(&format!("{:.1} s of recording in {:.1} s ({:.2} x real time); receivers warmed in {:.1} s\n",
                            self.audio, self.elapsed, self.elapsed / a, self.warm));
        s
    }
}

/// A recording's channel `channel` (0: the first) at 48 kHz: 16-bit or 32-bit float WAV, or
/// FLAC; other rates resampled.
pub fn load(path: &str, channel: usize) -> Result<Vec<f32>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let (rate, x) = if raw.starts_with(b"fLaC") {
        let mut r = claxon::FlacReader::new(std::io::Cursor::new(&raw)).map_err(|e| format!("{path}: {e}"))?;
        let si = r.streaminfo();
        let ch = si.channels as usize;
        if channel >= ch {
            return Err(format!("{path}: no channel {} (it has {ch})", channel + 1));
        }
        let k = 1.0 / (1u64 << (si.bits_per_sample - 1)) as f64;
        let v: Result<Vec<f64>, _> = r.samples().skip(channel).step_by(ch).map(|s| s.map(|v| v as f64 * k)).collect();
        (si.sample_rate, v.map_err(|e| format!("{path}: {e}"))?)
    } else {
        wav(path, &raw, channel)?
    };
    let x = if rate == RATE as u32 {
        x
    } else {
        verityrf_audio::resample::Resampler::new(rate, RATE as u32).process(&x)
    };
    Ok(x.into_iter().map(|v| v as f32).collect())
}

fn wav(path: &str, raw: &[u8], channel: usize) -> Result<(u32, Vec<f64>), String> {
    if raw.len() < 12 || &raw[..4] != b"RIFF" || &raw[8..12] != b"WAVE" {
        return Err(format!("{path}: not a WAV or FLAC file"));
    }
    let (mut fmt, mut ch, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
    let mut i = 12;
    while i + 8 <= raw.len() {
        let id = &raw[i..i + 4];
        let len = u32::from_le_bytes(raw[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &raw[i + 8..(i + 8 + len).min(raw.len())];
        if id == b"fmt " && body.len() >= 16 {
            fmt = u16::from_le_bytes([body[0], body[1]]);
            ch = u16::from_le_bytes([body[2], body[3]]) as usize;
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes([body[14], body[15]]);
            if fmt == 0xfffe && body.len() >= 26 {
                fmt = u16::from_le_bytes([body[24], body[25]]);
            }
        } else if id == b"data" {
            if ch == 0 {
                return Err(format!("{path}: no fmt chunk"));
            }
            if channel >= ch {
                return Err(format!("{path}: no channel {} (it has {ch})", channel + 1));
            }
            let x: Vec<f64> = match (fmt, bits) {
                (1, 16) => body.chunks_exact(2 * ch)
                    .map(|f| i16::from_le_bytes([f[2 * channel], f[2 * channel + 1]]) as f64 / 32768.0).collect(),
                (3, 32) => body.chunks_exact(4 * ch)
                    .map(|f| f32::from_le_bytes(f[4 * channel..4 * channel + 4].try_into().unwrap()) as f64).collect(),
                _ => return Err(format!("{path}: need 16-bit PCM or 32-bit float (format {fmt}, {bits} bits)")),
            };
            return Ok((rate, x));
        }
        i += 8 + len + (len & 1);
    }
    Err(format!("{path}: no data chunk"))
}

/// Stream time <-> sample, linear from 0.
struct Linear;

impl StreamClock for Linear {
    fn time_of(&self, n: i64) -> f64 {
        n as f64 / RATE
    }
    fn sample_at(&self, t: f64) -> i64 {
        (t * RATE) as i64
    }
}

/// The idle monitor and its receiver.
struct Mon {
    mon: Monitor,
    frx: FrameRx,
}

impl Mon {
    fn new(kiss: bool, warm: bool, set: vara_dsp::table_set::TableSet) -> Result<Mon, String> {
        let mut frx = FrameRx::new(500, 8, set)?;
        frx.monitor = true;
        if warm {
            let levels: &[usize] = if kiss { &[cq::CQ_LEVEL, 4] } else { &[cq::CQ_LEVEL] };
            crate::hearing::warm_rx_levels(&mut frx, levels);
        }
        Ok(Mon { mon: Monitor::new(None, true, kiss, set), frx })
    }
}

/// The recording as a stream whose clock is simulated ([`RxClock::Ideal`] / [`RxClock::Cpu`]):
/// blocks come in as the clock passes their end; the idle monitor polls as the clock passes
/// each 50 ms while audio is waited for.
struct FileEar {
    core: Mutex<InputCore>,
    x: Vec<f32>,
    cpu: bool,
    /// (stream s at the last sync, the instant of it).
    clock: Mutex<(f64, Instant)>,
    mon: Mutex<Option<Mon>>,
    next_poll: Mutex<f64>,
    linked: AtomicBool,
    monitor: Mutex<Part>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FileEar {
    fn new(x: Vec<f32>, cpu: bool, mon: Option<Mon>) -> FileEar {
        let input = Input::link();
        let core = input.lock().clone();
        FileEar { core: Mutex::new(core), x, cpu, clock: Mutex::new((0.0, Instant::now())), mon: Mutex::new(mon),
                  next_poll: Mutex::new(MONITOR_EVERY), linked: AtomicBool::new(false), monitor: Mutex::new(Part::default()) }
    }

    fn t(&self) -> f64 {
        let c = lock(&self.clock);
        if self.cpu { c.0 + c.1.elapsed().as_secs_f64() } else { c.0 }
    }

    /// Blocks whose end the clock has passed (zeros past the recording).
    fn feed(&self) {
        // (a block's end time is exact to well under a sample)
        let upto = (self.t() * RATE + 1e-3) as i64;
        let mut c = lock(&self.core);
        let mut zeros = Vec::new();
        while c.n + B <= upto {
            let n = c.n as usize;
            let at = (c.n + B) as f64 / RATE;
            if n + BLOCK <= self.x.len() {
                c.push_block(&self.x[n..n + BLOCK], at);
            } else {
                zeros.clear();
                zeros.extend((n..n + BLOCK).map(|k| self.x.get(k).copied().unwrap_or(0.0)));
                c.push_block(&zeros, at);
            }
        }
    }

    /// Move the clock on to stream second `t` (idle time: nothing is spent), polling the
    /// monitor at each 50 ms passed.
    fn idle_to(&self, t: f64) {
        loop {
            let now = self.t();
            if now >= t {
                break;
            }
            let poll = *lock(&self.next_poll);
            let step = poll.min(t);
            *lock(&self.clock) = (step.max(now), Instant::now());
            self.feed();
            if step >= poll {
                *lock(&self.next_poll) = poll + MONITOR_EVERY;
                self.poll_monitor();
            }
        }
        self.feed();
    }

    fn poll_monitor(&self) {
        let mut g = lock(&self.mon);
        let Some(m) = g.as_mut() else { return };
        let t0 = Instant::now();
        let active = !self.linked.load(Ordering::Relaxed);
        let ear = CqEar(self);
        let _ = m.mon.poll(&ear, &mut m.frx, &|| active, false);
        lock(&self.monitor).add(t0.elapsed().as_secs_f64());
    }
}

impl Ear for FileEar {
    type Core<'a> = MutexGuard<'a, InputCore>;
    fn core(&self) -> Self::Core<'_> {
        self.feed();
        lock(&self.core)
    }
    fn now(&self) -> f64 {
        self.t()
    }
    fn wait(&self, n: i64, timeout: f64) -> bool {
        self.feed();
        if lock(&self.core).n >= n {
            return true;
        }
        let need = ((n + B - 1).div_euclid(B) * B) as f64 / RATE;
        let now = self.t();
        self.idle_to(need.min(now + timeout));
        lock(&self.core).n >= n
    }
    fn limits(&self) -> bool {
        self.cpu
    }
}

/// The monitor's view of a [`FileEar`].
struct CqEar<'a>(&'a FileEar);

impl cq::Ear for CqEar<'_> {
    fn n(&self) -> i64 {
        lock(&self.0.core).n
    }
    fn onset(&self, since: i64) -> Option<i64> {
        lock(&self.0.core).onset(since)
    }
    fn audio(&self, a: i64, b: i64) -> Vec<f64> {
        lock(&self.0.core).audio(a, b).into_iter().map(|v| v as f64).collect()
    }
    fn threshold(&self) -> f64 {
        lock(&self.0.core).threshold()
    }
    fn rms(&self, b0: i64, b1: i64) -> Vec<f64> {
        lock(&self.0.core).rms.slice(b0, b1)
    }
    /// The audio waited for always comes (the clock moves only as it does), as from a live
    /// device that keeps delivering.
    fn timed_out(&self, _target: i64, _started: Instant, _timeout: f64) -> bool {
        false
    }
}

/// The stream the machine runs on: simulated or the engine's own input fed in real time.
trait Air {
    fn now(&self) -> f64;
    fn idle_to(&self, t: f64);
    fn hear(&self, dsp: &mut ModemDsp, req: &HearRequest) -> Option<Heard>;
    fn query(&self, dsp: &mut ModemDsp, q: &DspQuery) -> DspAnswer;
    fn sample_at(&self, t: f64) -> i64;
    fn time_of(&self, n: i64) -> f64;
    fn clock(&self) -> Arc<dyn StreamClock>;
    /// The idle monitor rests (a link is up, or the station transmits).
    fn set_linked(&self, on: bool);
    /// Seconds of this thread's receive work so far (the monitor's polls left out).
    fn work(&self) -> f64;
}

/// This thread's CPU time, s.
#[cfg(unix)]
fn thread_cpu() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes the timespec it is given
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
}

#[cfg(not(unix))]
fn thread_cpu() -> f64 {
    use std::sync::OnceLock;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn ask<E: Ear>(h: &mut Hearing, ear: &E, q: &DspQuery) -> DspAnswer {
    match q {
        DspQuery::NameSpan { a, b } => DspAnswer::Named(h.name_span(ear, *a, *b, 4)),
        DspQuery::RequestReading { name, start } => DspAnswer::Reading(h.request_reading(ear, name, *start)),
        DspQuery::LastLoud { a, b } => DspAnswer::Sample(h.last_loud(ear, *a, *b)),
        DspQuery::LoudFrac { a, b } => DspAnswer::Frac(h.loud_frac(ear, *a, *b)),
        DspQuery::QuietFrom { from } => DspAnswer::Sample(h.quiet_from(ear, *from)),
    }
}

impl Air for FileEar {
    fn now(&self) -> f64 {
        self.t()
    }
    fn idle_to(&self, t: f64) {
        FileEar::idle_to(self, t)
    }
    fn hear(&self, dsp: &mut ModemDsp, req: &HearRequest) -> Option<Heard> {
        dsp.hearing.hear(self, req, &|| false)
    }
    fn query(&self, dsp: &mut ModemDsp, q: &DspQuery) -> DspAnswer {
        ask(&mut dsp.hearing, self, q)
    }
    fn sample_at(&self, t: f64) -> i64 {
        (t * RATE) as i64
    }
    fn time_of(&self, n: i64) -> f64 {
        n as f64 / RATE
    }
    fn clock(&self) -> Arc<dyn StreamClock> {
        Arc::new(Linear)
    }
    fn set_linked(&self, on: bool) {
        self.linked.store(on, Ordering::Relaxed);
    }
    fn work(&self) -> f64 {
        thread_cpu() - lock(&self.monitor).secs
    }
}

/// The engine's input fed in real time ([`RxClock::Wall`]); times are stream seconds from the
/// feed's start.
struct WallAir {
    input: Arc<Input>,
    t0: f64,
    linked: Arc<AtomicBool>,
}

impl Air for WallAir {
    fn now(&self) -> f64 {
        verityrf_audio::now() - self.t0
    }
    fn idle_to(&self, t: f64) {
        verityrf_audio::sleep_until(self.t0 + t);
    }
    fn hear(&self, dsp: &mut ModemDsp, req: &HearRequest) -> Option<Heard> {
        let mut r = req.clone();
        r.until += self.t0;
        r.blind_deadline = r.blind_deadline.map(|d| d + self.t0);
        dsp.hear(&self.input, &r, &|| false)
    }
    fn query(&self, dsp: &mut ModemDsp, q: &DspQuery) -> DspAnswer {
        dsp.query(&self.input, q)
    }
    fn sample_at(&self, t: f64) -> i64 {
        self.input.sample_at(t + self.t0)
    }
    fn time_of(&self, n: i64) -> f64 {
        self.input.time_of(n) - self.t0
    }
    fn clock(&self) -> Arc<dyn StreamClock> {
        Arc::new(Shifted { input: self.input.clone(), t0: self.t0 })
    }
    fn set_linked(&self, on: bool) {
        self.linked.store(on, Ordering::Relaxed);
    }
    fn work(&self) -> f64 {
        thread_cpu()
    }
}

/// The input's clock in stream seconds from the feed's start.
struct Shifted {
    input: Arc<Input>,
    t0: f64,
}

impl StreamClock for Shifted {
    fn time_of(&self, n: i64) -> f64 {
        self.input.time_of(n) - self.t0
    }
    fn sample_at(&self, t: f64) -> i64 {
        self.input.sample_at(t + self.t0)
    }
}

/// The listener's link parameters as the engine sets them for `o` (no client commands).
fn params(o: &RxOptions) -> LinkParams {
    let mut h = crate::commands::Host::new();
    h.mycalls = o.mycalls.clone();
    h.bw = o.bw;
    LinkParams {
        mycalls: h.mycalls.clone(),
        src: h.mycalls[0].clone(),
        dst: String::new(),
        bw: h.bw,
        compression: Compression::parse(&h.compression).unwrap_or_default(),
        cwid: h.cwid,
        two_rounds: false,
        cw_id_any: false,
        chat: h.chat,
        tries: h.tries(),
        request_extra: h.request_extra(true),
        turnaround: LISTENER_TURNAROUND,
        steer: None,
    }
}

/// Receive the 48 kHz recording `x` as a listener (module docs).
pub fn run(x: Vec<f32>, o: &RxOptions) -> Result<RxReport, String> {
    if o.mycalls.is_empty() {
        return Err("no call to listen for (MYCALL)".into());
    }
    let mut rep = RxReport { audio: x.len() as f64 / RATE, ..Default::default() };
    let t_warm = Instant::now();
    let mon = if o.monitor { Some(Mon::new(o.kiss, o.warm, o.set)?) } else { None };
    let mut dsp = ModemDsp::with_set(o.set);
    dsp.warm = o.warm;
    dsp.hearing.weak_links = o.weak_links;
    dsp.set_mode(o.bw);
    for f in dsp.hearing.frxs.values_mut() {
        f.spent = Spent::default();
    }
    rep.warm = t_warm.elapsed().as_secs_f64();
    let end = rep.audio + o.tail;
    let t_run = Instant::now();
    match o.clock {
        RxClock::Ideal | RxClock::Cpu => {
            let ear = FileEar::new(x, o.clock == RxClock::Cpu, mon);
            drive(&ear, &mut dsp, o, end, &mut rep);
            rep.monitor = *lock(&ear.monitor);
        }
        RxClock::Wall => {
            let input = Arc::new(Input::link());
            let t0 = verityrf_audio::now();
            let stop = Arc::new(AtomicBool::new(false));
            let feeder = {
                let (input, stop) = (input.clone(), stop.clone());
                std::thread::Builder::new().name("rx-file-feed".into()).spawn(move || {
                    let mut n = 0usize;
                    let mut blk = vec![0f32; BLOCK];
                    while !stop.load(Ordering::Relaxed) {
                        let due = t0 + (n + BLOCK) as f64 / RATE;
                        verityrf_audio::sleep_until(due);
                        for (k, v) in blk.iter_mut().enumerate() {
                            *v = x.get(n + k).copied().unwrap_or(0.0);
                        }
                        input.feed_at(&blk, verityrf_audio::now());
                        n += BLOCK;
                    }
                }).map_err(|e| e.to_string())?
            };
            let linked = Arc::new(AtomicBool::new(false));
            let part = Arc::new(Mutex::new(Part::default()));
            let poller = mon.map(|mut m| {
                let (input, stop, linked, part) = (input.clone(), stop.clone(), linked.clone(), part.clone());
                std::thread::Builder::new().name("rx-file-monitor".into()).spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_secs_f64(MONITOR_EVERY));
                        let t = Instant::now();
                        let active = !linked.load(Ordering::Relaxed);
                        let ear = crate::modem_dsp::InputEar(&input);
                        let _ = m.mon.poll(&ear, &mut m.frx, &|| active, false);
                        lock(&part).add(t.elapsed().as_secs_f64());
                    }
                })
            });
            let air = WallAir { input, t0, linked };
            drive(&air, &mut dsp, o, end, &mut rep);
            stop.store(true, Ordering::Relaxed);
            let _ = feeder.join();
            if let Some(Ok(h)) = poller {
                let _ = h.join();
            }
            rep.monitor = *lock(&part);
        }
    }
    rep.elapsed = t_run.elapsed().as_secs_f64();
    if let Some(f) = dsp.hearing.frxs.get(&o.bw) {
        rep.decode = f.spent.clone();
    }
    Ok(rep)
}

/// The engine's drive loop for listener machines, one after another, until stream second `end`.
fn drive<A: Air>(air: &A, dsp: &mut ModemDsp, o: &RxOptions, end: f64, rep: &mut RxReport) {
    let p = params(o);
    let mut pending: Vec<String> = Vec::new();
    let mut at_ptt: Vec<Vec<u8>> = Vec::new();
    // a link is up: the idle monitor rests
    let mut linked = false;
    while air.now() < end {
        let mut m = Listener::machine(p.clone(), air.clock());
        let mut q = std::collections::VecDeque::from([LinkEvent::Start]);
        let mut ended = false;
        while let Some(ev) = q.pop_front() {
            if air.now() >= end {
                break;
            }
            for a in m.on_event(ev, air.now()) {
                match a {
                    LinkAction::Lines(l) => rep.lines.extend(l.into_iter().map(|l| (air.now(), l))),
                    LinkAction::Pending { lines, front } => {
                        if front {
                            let mut v = lines;
                            v.append(&mut pending);
                            pending = v;
                        } else {
                            pending.extend(lines);
                        }
                    }
                    LinkAction::FlushPending => {
                        let t = air.now();
                        rep.lines.extend(pending.drain(..).map(|l| (t, l)));
                    }
                    LinkAction::Deliver { data, .. } => rep.delivered.extend(data),
                    LinkAction::DeliverAtPtt(d) => at_ptt.push(d),
                    LinkAction::Linked => {
                        linked = true;
                        air.set_linked(true);
                    }
                    LinkAction::End { tell, .. } => {
                        if tell {
                            rep.lines.push((air.now(), "DISCONNECTED".into()));
                        }
                        linked = false;
                        air.set_linked(false);
                        ended = true;
                    }
                    LinkAction::Dropped { .. } => {
                        rep.lines.push((air.now(), "DISCONNECTED".into()));
                        linked = false;
                        air.set_linked(false);
                    }
                    LinkAction::BusyAfterId { .. } | LinkAction::Note(_) => {}
                    LinkAction::Setup(s) => dsp.link(&s),
                    LinkAction::Ask(dq) => {
                        let t = Instant::now();
                        let ans = air.query(dsp, &dq);
                        rep.query.add(t.elapsed().as_secs_f64());
                        q.push_back(LinkEvent::Answer(ans));
                    }
                    LinkAction::Transmit { burst, after_end, lines } => {
                        let t = Instant::now();
                        let r = dsp.render(&burst, 0.19);
                        rep.render.add(t.elapsed().as_secs_f64());
                        let now = air.now();
                        let start = (now + TX_LATENCY).max(after_end.map(|e| e + CALLER_TURNAROUND).unwrap_or(now));
                        let stop = start + r.audio.len() as f64 / RATE;
                        // the idle monitor rests while the station transmits, as in the engine
                        air.set_linked(true);
                        air.idle_to(start);
                        rep.lines.extend(pending.drain(..).chain(lines).chain(["PTT ON".to_string()]).map(|l| (start, l)));
                        for d in at_ptt.drain(..) {
                            rep.delivered.extend(d);
                        }
                        air.idle_to(stop);
                        air.set_linked(linked);
                        rep.lines.push((stop, "PTT OFF".into()));
                        q.push_back(LinkEvent::Sent { start, end: stop });
                    }
                    LinkAction::Listen(req) => {
                        let mut r = req.clone();
                        if r.since.is_none() {
                            r.since = Some(air.sample_at(air.now()) - (EARLY_REPLY * RATE) as i64);
                        }
                        let (h, rec) = listen(air, dsp, &r, p.request_extra);
                        rep.hear.add(rec.work);
                        rep.bursts.push(rec);
                        q.push_back(LinkEvent::Heard(h));
                    }
                    LinkAction::Wait { until } => {
                        air.idle_to(until.min(end));
                        q.push_back(LinkEvent::Waited);
                    }
                }
            }
            if ended {
                break;
            }
        }
    }
    rep.delivered.extend(at_ptt.into_iter().flatten());
    rep.stream_end = air.now();
}

/// One listening window, with the CPU time it took.
fn listen<A: Air>(air: &A, dsp: &mut ModemDsp, r: &HearRequest, extra: f64) -> (Option<Heard>, BurstRec) {
    let w0 = air.work();
    let h = air.hear(dsp, r);
    let work = air.work() - w0;
    let at = air.now();
    let mut rec = BurstRec { span: None, what: "nothing".into(), bytes: 0, tried: Vec::new(), late: None, work, at,
                             deadline: None };
    // the station's answer starts a turnaround and the output's queue after the burst is known
    let lead = LISTENER_TURNAROUND + TX_LATENCY;
    match &h {
        None => {}
        Some(Heard::Control { name, start, end, .. }) => {
            rec.span = Some((air.time_of(*start), air.time_of(*end)));
            rec.what = format!("control {name}");
            rec.late = Some(at - air.time_of(*end));
            let request = name.msg == verityrf_modem::name::Name::Request;
            rec.deadline = Some(if request { REQUEST_REPLY + extra } else { ONSET_WAIT } - lead);
        }
        Some(Heard::Frame { frame, b0, b1, tried, short, .. }) => {
            rec.span = Some((air.time_of(*b0), air.time_of(*b1)));
            rec.what = match (frame, short) {
                (Some(f), _) => format!("frame L{} CRC {}", f.level, if f.crc_ok { "ok" } else { "failed" }),
                (None, Some(s)) => format!("energy {s:.2} s, too short"),
                (None, None) => "energy, no frame".into(),
            };
            rec.bytes = frame.as_ref().filter(|f| f.crc_ok).map(|f| f.data.len()).unwrap_or(0);
            rec.tried = tried.clone();
            rec.late = Some(at - air.time_of(*b1));
            rec.deadline = Some(DATA_WAIT - lead);
        }
    }
    (h, rec)
}
