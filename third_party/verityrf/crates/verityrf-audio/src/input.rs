//! The receive side: one continuous input stream, kept for its last `KEEP_IN` samples and
//! indexed by absolute stream position, its samples mapped to wall time by the earliest-arrival
//! clock, block levels and the running noise floor, burst onsets by energy against that floor.
//! Where DC or mains hum is a material part of the noise floor, and always on the link input
//! (onsets relative to its noise, `InputCore::link`), block levels are measured through a
//! high-pass at `LEVEL_HP_HZ` instead; the samples kept are the input as it came.
//!
//! `InputCore` is the pure state (fed block by block with each block's arrival time, so it is
//! tested on synthetic streams); `Input` wraps it for the reader thread and its consumers.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::record::{Event, Tap};
use crate::{now, BLOCK, RATE};

/// The noise floor is the `FLOOR_PCT` percentile of the last `FLOOR_BLOCKS` block levels
/// (20 s): bursts leave at least ~9 % of that quiet even in back-to-back two-frame turns.
pub const FLOOR_BLOCKS: usize = 2000;
pub const FLOOR_PCT: f64 = 5.0;
/// Below this a block is digital silence (exact zeros from the sound server), not noise.
pub const SILENT: f64 = 1e-6;
/// The floor's window starts at the first sound once this many blocks have followed it.
pub const FLOOR_MIN: usize = 300;
/// Blocks (2 s) of digital silence after which the stream counts as started again.
pub const SILENCE_RESET: usize = 200;
/// The link input's least onset level (-85 dBFS RMS): a block under it is digital silence or
/// near it, never signal, whatever the noise.
pub const LINK_ON_RMS: f64 = 5.6e-5;
/// The link input's onset factor: a block this many times the noise is signal.
pub const LINK_FACTOR: f64 = 1.7;
/// The link input's noise. Each floor update takes the lowest band of the floor window's block
/// levels with sound (digital silence left out) `NOISE_BAND_DB` wide holding `NOISE_SHARE` of
/// them, with `NOISE_MIN` of them at least (`noise_level`), and its level: the `NOISE_PCT`
/// percentile of the levels within `NOISE_NEAR_DB` of that band's median. The levels of the
/// last `NOISE_KEEP` updates (120 s) count when at most `NOISE_RATIO` of the loudest signals of
/// those updates (each update's 95th percentile of the levels with sound), so levels from
/// before the first signal count once it comes. The noise is the median of the counted levels
/// within `NOISE_SPAN_DB` of their highest: a receiver near-silent for a while after each
/// strong signal (its AGC held down) gives windows whose lowest band lies far under its noise,
/// which then come and go. With none counted (a busy link whose windows hold only signals) the
/// noise held before stays. The levels are replaced by the update's own level when under
/// `NOISE_SEEN` of the window's levels with sound lie within `NOISE_NEAR_DB` of that noise, the
/// update's level counts, and the window holds a steady run of it (`NOISE_STEADY`): the noise
/// itself has changed (another band, the radio's gain).
/// An update's level more than `NOISE_SPAN_DB` over the noise held is not counted (a busy
/// link's quieter frames fill the window's lowest band); only the steady run replaces the
/// noise with it.
/// Blocks of the station's own transmissions (`InputCore::mark_own`) are left out of all of it and
/// of the floor.
pub const NOISE_BAND_DB: f64 = 4.5;
pub const NOISE_SHARE: f64 = 0.05;
pub const NOISE_MIN: usize = 100;
pub const NOISE_RATIO: f64 = 0.5;
pub const NOISE_KEEP: usize = 600;
pub const NOISE_SPAN_DB: f64 = 10.0;
pub const NOISE_PCT: f64 = 90.0;
pub const NOISE_NEAR_DB: f64 = 3.0;
pub const NOISE_SEEN: f64 = 0.01;
/// The steady run that replaces the noise: consecutive blocks with sound, none of the station's own
/// transmissions, all within `NOISE_NEAR_DB` of the update's level, at least `NOISE_STEADY`
/// blocks (1.5 s) when that level is under the noise and `NOISE_STEADY_UP` (5 s) when over it.
/// A receiver's recovery after its own transmission is a ramp, not a steady level; signals are
/// over the noise, and no frame is that long and steady at a level the counting takes for noise.
pub const NOISE_STEADY: usize = 150;
pub const NOISE_STEADY_UP: usize = 1500;   // droidHPSDR: 500; its own frames are up to 7.4 s (README.md)
/// The station's own transmissions on the input's timeline (`InputCore::mark_own`): from `OWN_LEAD`
/// s before the transmitter is keyed to its release, and a guard of `OWN_GUARD` s after it. While
/// its station transmits a receiver's audio is digital zero, the codec's own floor (~-96 dBFS) or
/// its own signal: those blocks are left out of the floor and the noise. After it the receiver
/// recovers (relay ~0.15 s, an AGC held down by the station's own signal up to ~1.3 s, rising
/// through -80...-60 dBFS): the guard's blocks more than `NOISE_NEAR_DB` under the noise held are
/// left out too, the rest (the noise back, a reply) count. None is left out of onsets (a reply may
/// start inside the guard).
pub const OWN_LEAD: f64 = 0.05;
pub const OWN_GUARD: f64 = 1.5;
/// With no level counted (no signals over the noise yet), the window's own level is the noise, the
/// receiver's own when the window holds no digital silence or the input has had sound without a
/// break for `NOISE_RUN` blocks (5 s); else (sound only in stretches between digital silence: a
/// gated input's signals, or the first seconds after silence) the onset level is at most `GATE`. A
/// stretch of sound that digital silence ends, the silence starting outside the station's own
/// transmissions, is a gated input's transmission (a 5 s handshake frame, two frames sent back to
/// back), not noise, however long; while the window holds one, the stretch going on at its end
/// counts only from `NOISE_RUN_GATED` blocks (15 s, longer than any transmission).
pub const NOISE_RUN: usize = 500;
pub const NOISE_RUN_GATED: usize = 1500;
/// The link input's onset level while its noise is not known to be its own (-34 dBFS RMS).
pub const GATE: f64 = 0.02;
/// Samples kept (older positions read as silence).
pub const KEEP_IN: usize = 120 * RATE as usize;
/// Reads each side of a sample over which the earliest arrival is taken (1 s).
pub const CLOCK_SPAN: usize = 100;
/// Clock entries kept.
pub const CLOCK_KEEP: usize = KEEP_IN / BLOCK;
/// The block levels' high-pass corner (4th-order Butterworth), Hz: DC and 50/60 Hz hum are
/// below it, the HF passband (from 300 Hz) above.
pub const LEVEL_HP_HZ: f64 = 250.0;
/// Block levels are measured through the high-pass while the floor of the input as it came is
/// more than this many times the floor through it (DC or hum is a material part of it; white
/// noise alone: ~1.005).
pub const LF_RATIO: f64 = 1.25;
/// Samples the level filter runs before a stretch it measures afresh (its step response has
/// died away by then).
const LEVEL_WARM: usize = 2 * BLOCK;

/// One biquad section (direct form II transposed).
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// A high-pass at `fc` with quality `q` (bilinear transform at `RATE`).
    fn highpass(fc: f64, q: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * fc / RATE as f64;
        let (sn, cs) = w.sin_cos();
        let al = sn / (2.0 * q);
        let a0 = 1.0 + al;
        let k = (1.0 + cs) / 2.0 / a0;
        Biquad { b: [k, -2.0 * k, k], a: [-2.0 * cs / a0, (1.0 - al) / a0], z: [0.0; 2] }
    }
    fn step(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The high-pass the block levels are measured through.
#[derive(Debug, Clone, Copy)]
pub struct LevelFilter([Biquad; 2]);

impl Default for LevelFilter {
    fn default() -> Self {
        // 4th-order Butterworth: sections of Q 1/(2 cos(pi/8)) and 1/(2 cos(3 pi/8))
        LevelFilter([Biquad::highpass(LEVEL_HP_HZ, 0.541_196_100_146_197),
                     Biquad::highpass(LEVEL_HP_HZ, 1.306_562_964_876_376_5)])
    }
}

impl LevelFilter {
    pub fn step(&mut self, x: f32) -> f64 {
        let y = self.0[0].step(x as f64);
        self.0[1].step(y)
    }
    /// The RMS of `v` through the filter.
    pub fn rms(&mut self, v: &[f32]) -> f64 {
        (v.iter().map(|&s| self.step(s).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
    }
}

/// The last `keep` items (at least) of a growing sequence, indexed by absolute position;
/// older positions read as `T::default()`.
#[derive(Debug, Clone)]
pub struct Tail<T: Copy + Default> {
    keep: usize,
    base: usize,
    v: Vec<T>,
}

impl<T: Copy + Default> Tail<T> {
    pub fn new(keep: usize) -> Self {
        Self { keep, base: 0, v: Vec::new() }
    }
    /// Absolute length (everything ever pushed).
    pub fn len(&self) -> usize {
        self.base + self.v.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The oldest position still held.
    pub fn base(&self) -> usize {
        self.base
    }
    pub fn push_slice(&mut self, x: &[T]) {
        self.v.extend_from_slice(x);
        if self.v.len() > 2 * self.keep {
            let drop = self.v.len() - self.keep;
            self.v.drain(..drop);
            self.base += drop;
        }
    }
    pub fn push(&mut self, x: T) {
        self.push_slice(std::slice::from_ref(&x));
    }
    /// Item at absolute position `i` (default when older than the kept part or past the end).
    pub fn get(&self, i: i64) -> T {
        if i < self.base as i64 {
            return T::default();
        }
        self.v.get(i as usize - self.base).copied().unwrap_or_default()
    }
    /// Items [a, b) by absolute position (clipped at the end; older ones read as default).
    pub fn slice(&self, a: i64, b: i64) -> Vec<T> {
        let b = b.min(self.len() as i64);
        if b <= a {
            return Vec::new();
        }
        let mut out = Vec::with_capacity((b - a) as usize);
        let base = self.base as i64;
        if a < base {
            out.resize((base.min(b) - a) as usize, T::default());
        }
        let lo = a.max(base);
        if lo < b {
            out.extend_from_slice(&self.v[(lo - base) as usize..(b - base) as usize]);
        }
        out
    }
    /// Items from absolute position `a` to the end.
    pub fn from(&self, a: i64) -> Vec<T> {
        self.slice(a, self.len() as i64)
    }
}

/// The `pct`th percentile: linear interpolation between the sorted values at positions
/// `floor(pct / 100 * (n - 1))` and the next (0 when empty).
/// The share of a steady tail's blocks within `NOISE_NEAR_DB` of its median, for the noise to
/// rise to a new level over `NOISE_STEADY_UP` blocks ([`steady_tail`]), and how far over the
/// noise held that level must be, dB.
pub const STEADY_SHARE: f64 = 0.95;
pub const NOISE_RISE_DB: f64 = 1.0;
/// The steady tail that puts the noise back where it was before it fell (within
/// `NOISE_NEAR_DB` of it): blocks (1 s), and the share of them within `NOISE_NEAR_DB` of their
/// median.
pub const NOISE_BACK: usize = 100;
pub const BACK_SHARE: f64 = 0.9;
/// Blocks (1 s) the noise is held over the level it fell to, short of the noise before the fall,
/// before that earlier noise is forgotten: the input has come back from the fall, at another
/// level, so the fall was a change of the noise (a strong signal taken for the noise ending, the
/// receiver's gain), not a quiet stretch the noise comes back from.
pub const PRIOR_DROP: usize = 100;

/// The level of the last `blocks` blocks of `lv` when they are all heard, all over `over` and
/// `share` of them within `NOISE_NEAR_DB` of their median (None otherwise): the `NOISE_PCT`
/// percentile of those, as the noise is measured.
fn steady_tail(lv: &[f64], heard: &dyn Fn(usize) -> bool, over: f64, blocks: usize, share: f64) -> Option<f64> {
    if lv.len() < blocks {
        return None;
    }
    let a = lv.len() - blocks;
    if !(a..lv.len()).all(|i| heard(i) && lv[i] > over) {
        return None;
    }
    let tail = &lv[a..];
    let m = percentile(tail, 50.0);
    let k = 10f64.powf(NOISE_NEAR_DB / 20.0);
    let near: Vec<f64> = tail.iter().copied().filter(|&v| v >= m / k && v <= m * k).collect();
    (near.len() as f64 >= share * tail.len() as f64).then(|| percentile(&near, NOISE_PCT))
}

pub fn percentile(x: &[f64], pct: f64) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let mut s = x.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pos = pct / 100.0 * (s.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    s[lo] + (s[hi] - s[lo]) * (pos - lo as f64)
}

/// Add block span `s` to spans `q` (in order, not overlapping), dropping those ending before
/// block `old`.
fn merge_span(q: &mut VecDeque<(i64, i64)>, s: (i64, i64), old: i64) {
    q.push_back(s);
    let mut v: Vec<(i64, i64)> = q.drain(..).collect();
    v.sort_unstable();
    for (a, b) in v {
        if b < old {
            continue;
        }
        match q.back_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => q.push_back((a, b)),
        }
    }
}

/// The first block of the floor's window over `n` blocks: the last `FLOOR_BLOCKS`, from block
/// `live_from` on once `FLOOR_MIN` blocks have followed it.
fn floor_from(n: usize, live_from: usize) -> i64 {
    let mut lo = n as i64 - FLOOR_BLOCKS as i64;
    if n >= live_from && n - live_from >= FLOOR_MIN {
        lo = lo.max(live_from as i64);
    }
    lo.max(0)
}

/// The floor over the last `FLOOR_BLOCKS` block levels, from block `live_from` on once
/// `FLOOR_MIN` blocks have followed it; else over them all.
pub fn noise_floor(rms: &Tail<f64>, live_from: usize) -> f64 {
    percentile(&rms.from(floor_from(rms.len(), live_from)), FLOOR_PCT)
}

/// The noise of block levels `v` (with sound): the median of the lowest `NOISE_BAND_DB` band
/// holding `NOISE_SHARE` of them; None for fewer than `NOISE_MIN`.
pub fn noise_level(v: &[f64]) -> Option<f64> {
    if v.len() < NOISE_MIN {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let need = ((NOISE_SHARE * s.len() as f64).ceil() as usize).max(1);
    let k = 10f64.powf(NOISE_BAND_DB / 20.0);
    let mut j = 0;
    for i in 0..s.len() {
        j = j.max(i);
        while j < s.len() && s[j] < s[i] * k {
            j += 1;
        }
        if j - i >= need {
            return Some(s[(i + j) / 2]);
        }
    }
    None
}

/// The input stream's state. Positions are absolute sample indices (i64: callers may ask
/// before the stream's start).
#[derive(Debug, Clone)]
pub struct InputCore {
    pub buf: Tail<f32>,
    /// Samples received so far.
    pub n: i64,
    /// (samples after the read, its arrival wall time), the last CLOCK_KEEP..2*CLOCK_KEEP reads.
    clock: VecDeque<(i64, f64)>,
    /// Per-block level (absolute block index): the RMS as it came, or through the level
    /// filter while `hp_on` (DC or hum in the floor) and on the link input.
    pub rms: Tail<f64>,
    /// Per-block RMS as it came and through the level filter.
    raw: Tail<f64>,
    filtered: Tail<f64>,
    /// Per-block: `rms` was measured through the level filter.
    hp_blocks: Tail<bool>,
    /// Block levels are measured through the level filter (decided with each floor update).
    pub hp_on: bool,
    hp: LevelFilter,
    pub on_rms: f64,
    /// A block this many times the noise RMS is signal.
    pub factor: f64,
    /// droidHPSDR: how many blocks a level must stay before the noise rises to it: `NOISE_STEADY_UP`, or more where a signal
    /// can last longer (packets without a link, 32 s). `rising`: since which block it has looked that way.
    pub steady_up: usize,
    rising: Option<i64>,
    pub floor: f64,
    /// The onset level follows the input's noise (`noise_level`; the link input), its block
    /// levels always through the level filter.
    pub by_noise: bool,
    /// The input's noise (the `NOISE_*` rules; 0: none known), and whether it is the receiver's
    /// own.
    pub noise: f64,
    pub noise_own: bool,
    louds: VecDeque<f64>,
    /// Each update's noise level (0: none), and the noise held at the last update (0: none).
    noises: VecDeque<f64>,
    kept: f64,
    /// The first block the noise is taken from (the last `reset_noise`).
    noise_from: i64,
    /// The noise before it last fell by more than `NOISE_NEAR_DB` (0: none since), the level it
    /// fell to, and the block from which the noise has been over that level without being back
    /// at `prior` (None: not over it).
    prior: f64,
    prior_low: f64,
    prior_rose: Option<i64>,
    /// The station's own transmissions with their guard, and without it: block spans [a, b), in
    /// order, not overlapping.
    own: VecDeque<(i64, i64)>,
    own_tx: VecDeque<(i64, i64)>,
    /// Blocks with sound since the last digital silence, and that count kept per block.
    run: usize,
    runs: Tail<u32>,
    pub live_from: Option<usize>,
    pub zero_run: usize,
    pending: Vec<f32>,
}

impl InputCore {
    pub fn new(on_rms: f64, factor: f64) -> Self {
        Self {
            buf: Tail::new(KEEP_IN),
            n: 0,
            clock: VecDeque::new(),
            rms: Tail::new(KEEP_IN / BLOCK),
            raw: Tail::new(KEEP_IN / BLOCK),
            filtered: Tail::new(KEEP_IN / BLOCK),
            hp_blocks: Tail::new(KEEP_IN / BLOCK),
            hp_on: false,
            hp: LevelFilter::default(),
            on_rms,
            factor,
            floor: 0.0,
            steady_up: NOISE_STEADY_UP,
            rising: None,
            by_noise: false,
            noise: 0.0,
            noise_own: false,
            louds: VecDeque::new(),
            noises: VecDeque::new(),
            kept: 0.0,
            noise_from: 0,
            prior: 0.0,
            prior_low: 0.0,
            prior_rose: None,
            own: VecDeque::new(),
            own_tx: VecDeque::new(),
            run: 0,
            runs: Tail::new(KEEP_IN / BLOCK),
            live_from: None,
            zero_run: 0,
            pending: Vec::new(),
        }
    }

    /// The link input: signal at [`LINK_FACTOR`] times its noise, never under [`LINK_ON_RMS`].
    pub fn link() -> Self {
        Self { by_noise: true, ..Self::new(LINK_ON_RMS, LINK_FACTOR) }
    }

    /// Samples as they arrive, in any read size: re-blocked into `BLOCK`-sample reads, each
    /// stamped with `arrival` (the wall time this read came in).
    pub fn feed(&mut self, x: &[f32], arrival: f64) {
        self.pending.extend_from_slice(x);
        let whole = self.pending.len() / BLOCK * BLOCK;
        if whole == 0 {
            return;
        }
        let blocks: Vec<f32> = self.pending.drain(..whole).collect();
        for b in blocks.chunks(BLOCK) {
            self.push_block(b, arrival);
        }
    }

    /// One read of `BLOCK` samples that arrived at wall time `arrival`.
    pub fn push_block(&mut self, v: &[f32], arrival: f64) {
        let raw = (v.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>() / v.len().max(1) as f64)
            .sqrt();
        let fr = self.hp.rms(v);
        self.raw.push(raw);
        self.filtered.push(fr);
        let hp = self.hp_on || self.by_noise;
        self.hp_blocks.push(hp);
        let r = if hp { fr } else { raw };
        self.buf.push_slice(v);
        self.n += v.len() as i64;
        self.clock.push_back((self.n, arrival));
        if self.clock.len() > 2 * CLOCK_KEEP {
            let drop = self.clock.len() - CLOCK_KEEP;
            self.clock.drain(..drop);
        }
        self.rms.push(r);
        let own = self.is_own(self.rms.len() as i64 - 1);
        if raw > SILENT {
            // after SILENCE_RESET blocks of digital silence the stream starts again for the floor
            if self.live_from.is_none() || self.zero_run >= SILENCE_RESET {
                self.live_from = Some(self.rms.len() - 1);
            }
            self.zero_run = 0;
            self.run += 1;
        } else {
            // digital silence while the station transmits does not start the stream again
            if !own {
                self.zero_run += 1;
            }
            self.run = 0;
        }
        self.runs.push(self.run as u32);
        if self.rms.len() % 20 == 1 {
            let lf = self.live_from.unwrap_or(self.rms.len());
            let lo = floor_from(self.raw.len(), lf);
            let mask = self.own_mask(lo, self.raw.len() as i64);
            if mask.iter().all(|&o| o) {
                // nothing but the station's own transmissions: the floor and the noise stay as they
                // are
                return;
            }
            // the floors' ratio over the blocks with sound (a receiver muted to digital zero
            // while its station transmits takes its DC and hum with it)
            let (raw, filtered) = (self.raw.from(lo), self.filtered.from(lo));
            let (sr, sf): (Vec<f64>, Vec<f64>) = raw.iter().zip(&filtered).zip(&mask)
                .filter(|p| !*p.1 && *p.0 .0 > SILENT).map(|p| p.0).unzip();
            self.hp_on = !sr.is_empty() && percentile(&sr, FLOOR_PCT) > LF_RATIO * percentile(&sf, FLOOR_PCT);
            let lv = if self.hp_on { &filtered } else { &raw };
            let heard: Vec<f64> = lv.iter().zip(&mask).filter(|p| !*p.1).map(|p| *p.0).collect();
            self.floor = percentile(&heard, FLOOR_PCT);
            if self.by_noise {
                self.update_noise(lo);
            }
        }
    }

    /// The station's own transmission, the transmitter keyed from stream position `a` to `b`: its
    /// blocks from `OWN_LEAD` before it are left out of the floor and the noise, and those of the
    /// `OWN_GUARD` after it that are quieter than the noise held (also blocks already in: each
    /// floor update reads its whole window).
    pub fn mark_own(&mut self, a: i64, b: i64) {
        let r = RATE as f64;
        let bl = BLOCK as i64;
        let ba = (a - (OWN_LEAD * r) as i64).div_euclid(bl);
        let bt = b.div_euclid(bl) + 1;
        let bb = (b + (OWN_GUARD * r) as i64).div_euclid(bl) + 1;
        if bt <= ba {
            return;
        }
        let old = self.rms.len() as i64 - (KEEP_IN / BLOCK) as i64;
        merge_span(&mut self.own, (ba, bb), old);
        merge_span(&mut self.own_tx, (ba, bt), old);
    }

    /// Is block `b` in one of the station's own transmissions (with its guard)?
    pub fn is_own(&self, b: i64) -> bool {
        self.own.iter().rev().take_while(|s| s.1 > b).any(|s| s.0 <= b)
    }

    /// Per block of [lo, hi): left out of the floor and the noise as the station's own transmission
    /// (in its guard: under the noise held by more than `NOISE_NEAR_DB`).
    fn own_mask(&self, lo: i64, hi: i64) -> Vec<bool> {
        let mut m = vec![false; (hi - lo).max(0) as usize];
        if self.kept > 0.0 {
            let quiet = self.kept * 10f64.powf(-NOISE_NEAR_DB / 20.0);
            for &(a, b) in &self.own {
                for i in a.max(lo)..b.min(hi) {
                    m[(i - lo) as usize] = self.filtered.get(i) < quiet;
                }
            }
        }
        for &(a, b) in &self.own_tx {
            for i in a.max(lo)..b.min(hi) {
                m[(i - lo) as usize] = true;
            }
        }
        m
    }

    /// Forget the noise levels and loudest signals counted so far (the input's gain changed).
    pub fn reset_noise(&mut self) {
        self.louds.clear();
        self.noises.clear();
        self.kept = 0.0;
        self.prior = 0.0;
        self.prior_rose = None;
        self.noise_from = self.rms.len() as i64;
    }

    /// droidHPSDR: a level has looked like the risen noise (`NOISE_STEADY_UP` blocks of it); has it for `steady_up`? `n`: the
    /// blocks so far.
    fn risen(&mut self, n: i64) -> bool {
        n - *self.rising.get_or_insert(n) >= self.steady_up as i64 - NOISE_STEADY_UP as i64
    }

    /// The link input's noise over the floor window from block `lo`, the station's own
    /// transmissions left out.
    fn update_noise(&mut self, lo: i64) {
        let lo = lo.max(self.noise_from);
        let own = self.own_mask(lo, self.raw.len() as i64);
        if own.iter().all(|&o| o) {
            return;
        }
        let (raw, lv) = (self.raw.from(lo), self.filtered.from(lo));
        let heard = |i: usize| !own[i] && raw[i] > SILENT;
        let snd: Vec<f64> = (0..lv.len()).filter(|&i| heard(i)).map(|i| lv[i]).collect();
        if !snd.is_empty() {
            self.louds.push_back(percentile(&snd, 95.0));
            if self.louds.len() > NOISE_KEEP {
                self.louds.pop_front();
            }
        }
        let loud = self.louds.iter().copied().fold(0.0, f64::max);
        let k = 10f64.powf(NOISE_NEAR_DB / 20.0);
        let e = noise_level(&snd).map_or(0.0, |m| {
            let near: Vec<f64> = snd.iter().copied().filter(|&v| v >= m / k && v <= m * k).collect();
            percentile(&near, NOISE_PCT)
        });
        let counted = e > 0.0 && e <= NOISE_RATIO * loud;
        // a level more than NOISE_SPAN_DB over the noise held is a signal's (a frame quieter
        // than the loudest bursts filling the window); the noise rises that far only through
        // the steady run below
        let over = self.kept > 0.0 && e > self.kept * 10f64.powf(NOISE_SPAN_DB / 20.0);
        self.noises.push_back(if over { 0.0 } else { e });
        if self.noises.len() > NOISE_KEEP {
            self.noises.pop_front();
        }
        // the levels that count against the loudest signals of the last NOISE_KEEP updates
        // (levels from before the first signal count once it comes)
        let held = |noises: &VecDeque<f64>| {
            let cnt = noises.iter().copied().filter(|&v| v > 0.0 && v <= NOISE_RATIO * loud);
            let top = cnt.clone().fold(0.0, f64::max);
            let lo = top * 10f64.powf(-NOISE_SPAN_DB / 20.0);
            let near: Vec<f64> = cnt.filter(|&v| top > 0.0 && v >= lo).collect();
            percentile(&near, 50.0)
        };
        let mut n = held(&self.noises);
        if n == 0.0 {
            // no level of the last NOISE_KEEP updates counts (windows of signals only): the
            // noise held before
            n = self.kept;
        }
        let mut up_seen = false;
        if n > 0.0 && counted
            && (snd.iter().filter(|&&v| v >= n / k && v <= n * k).count() as f64) < NOISE_SEEN * snd.len() as f64
        {
            // the longest steady run at the update's level
            let (mut run, mut best) = (0usize, 0usize);
            for i in 0..lv.len() {
                if heard(i) && lv[i] >= e / k && lv[i] <= e * k {
                    run += 1;
                    best = best.max(run);
                } else {
                    run = 0;
                }
            }
            up_seen = e >= n && best >= NOISE_STEADY_UP;
            if if e < n { best >= NOISE_STEADY } else { up_seen && self.risen(lo + lv.len() as i64) } {
                self.noises.clear();
                self.noises.push_back(e);
                n = held(&self.noises);
            }
        }
        if n > 0.0 && self.prior > n * k {
            if let Some(up) = steady_tail(&lv, &heard, n * k, NOISE_BACK, BACK_SHARE)
                .filter(|&up| up >= self.prior / k && up <= self.prior * k)
            {
                // the input is back at the noise held before it fell: the fall was a quiet
                // stretch (the receiver muted by a transmission keyed elsewhere), not the noise
                self.noises.clear();
                self.noises.push_back(up);
                self.noise_from = lo + (lv.len() - NOISE_BACK) as i64;
                n = up;
            }
        }
        if n > 0.0 {
            let up = steady_tail(&lv, &heard, 0.0, NOISE_STEADY_UP, STEADY_SHARE).filter(|&up| up > n * 10f64.powf(NOISE_RISE_DB / 20.0));
            up_seen |= up.is_some();
            if let Some(up) = up.filter(|_| self.risen(lo + lv.len() as i64)) {
                // the last NOISE_STEADY_UP blocks are one steady level more than NOISE_RISE_DB
                // over the noise held: the noise has risen (it was taken from a quiet stretch,
                // such as the receiver muted by a transmission keyed elsewhere, or the
                // receiver's own noise came up a little once the signals that counted were
                // gone); the levels before that stretch are left out from now on
                self.noises.clear();
                self.noises.push_back(up);
                self.noise_from = lo + (lv.len() - NOISE_STEADY_UP) as i64;
                n = up;
            }
        }
        if !up_seen {
            self.rising = None;
        }
        if self.noise > 0.0 && n > 0.0 && n < self.noise / k {
            self.prior = self.prior.max(self.noise);
            self.prior_low = n;
            self.prior_rose = None;
        } else if n >= self.prior / k {
            self.prior = 0.0;
            self.prior_rose = None;
        } else if n > self.prior_low * k {
            // the noise has risen from where it fell to a level short of `prior`: held there for
            // PRIOR_DROP blocks, that level is the noise and the fall was not a quiet stretch, so
            // a later steady signal at `prior`'s level is not taken for the noise back
            let now = self.rms.len() as i64;
            if now - *self.prior_rose.get_or_insert(now) >= PRIOR_DROP as i64 {
                self.prior = 0.0;
                self.prior_rose = None;
            }
        } else {
            self.prior_rose = None;
        }
        self.kept = n;
        if n > 0.0 {
            self.noise = n;
            self.noise_own = true;
        } else {
            // under NOISE_MIN blocks with sound: their 5th percentile
            self.noise = if e > 0.0 { e } else { percentile(&snd, FLOOR_PCT) };
            let unbroken = self.runs.from(lo).into_iter().zip(&own).filter(|p| !*p.1).all(|p| p.0 > 0);
            self.noise_own = self.noise > 0.0 && (unbroken || self.noise_run(lo));
        }
    }

    /// The window from block `lo` holds a stretch of sound that is the receiver's noise by its
    /// length (`NOISE_RUN`): one ended by the station's own transmission, or the one going on at
    /// the window's end (`NOISE_RUN_GATED` while the window holds a stretch ended by digital
    /// silence); a stretch ended by digital silence outside the station's transmissions never
    /// counts.
    fn noise_run(&self, lo: i64) -> bool {
        let hi = self.runs.len() as i64;
        let (mut own_long, mut gated) = (false, false);
        for b in lo..hi - 1 {
            let r = self.runs.get(b) as usize;
            if r > 0 && self.runs.get(b + 1) == 0 {
                if self.in_own_tx(b + 1) {
                    own_long |= r >= NOISE_RUN;
                } else {
                    gated = true;
                }
            }
        }
        let open = if hi > lo { self.runs.get(hi - 1) as usize } else { 0 };
        own_long || open >= if gated { NOISE_RUN_GATED } else { NOISE_RUN }
    }

    /// Is block `b` in one of the station's own transmissions (from its keying, without the guard)?
    fn in_own_tx(&self, b: i64) -> bool {
        self.own_tx.iter().rev().take_while(|s| s.1 > b).any(|s| s.0 <= b)
    }

    /// The level over which a block is signal: `factor` times the floor, at least `on_rms`. On
    /// the link input: `factor` times its noise, at least `on_rms`; while the noise is not known
    /// to be its own, at most `GATE`.
    pub fn threshold(&self) -> f64 {
        if !self.by_noise {
            return self.on_rms.max(self.factor * self.floor);
        }
        if self.noise_own {
            self.on_rms.max(self.factor * self.noise)
        } else {
            self.on_rms.max(GATE.min(self.factor * self.noise))
        }
    }

    /// Samples fed so far (those waiting to fill a block included): the next sample's position.
    pub fn fed(&self) -> i64 {
        self.n + self.pending.len() as i64
    }

    /// The earliest arrival over the reads within CLOCK_SPAN of read `j`: least (t - n / RATE).
    fn offset(&self, j: usize) -> f64 {
        let lo = j.saturating_sub(CLOCK_SPAN);
        let hi = (j + CLOCK_SPAN + 1).min(self.clock.len());
        let mut best = f64::INFINITY;
        for k in lo..hi {
            let (n, t) = self.clock[k];
            best = best.min(t - n as f64 / RATE as f64);
        }
        best
    }

    /// Wall time stream sample `sample` reached the source (the earliest-arrival clock).
    pub fn time_of(&self, sample: i64) -> f64 {
        if self.clock.is_empty() {
            return now();
        }
        let j = self.clock.partition_point(|&(n, _)| n < sample);
        self.offset(j.min(self.clock.len() - 1)) + sample as f64 / RATE as f64
    }

    /// The stream index at the source at wall time `t` (0 before the first read).
    pub fn sample_at(&self, t: f64) -> i64 {
        let j = self.clock.partition_point(|&(_, tt)| tt <= t);
        if j == 0 {
            return 0;
        }
        ((t - self.offset(j - 1)) * RATE as f64) as i64
    }

    /// The first burst start at or after `since`: the first block over the threshold, refined
    /// to the first sample over half the block's level (both through the level filter when the
    /// block's level was).
    pub fn onset(&self, since: i64) -> Option<i64> {
        self.onset_where(since, false)
    }

    /// `onset` over the blocks of other stations only: the station's own transmissions and their
    /// guards (`OWN_GUARD`, the receiver's recovery) are passed over. A signal that starts inside a
    /// guard and goes on has its onset at the guard's end.
    pub fn onset_heard(&self, since: i64) -> Option<i64> {
        self.onset_where(since, true)
    }

    fn onset_where(&self, since: i64, heard: bool) -> Option<i64> {
        let nb = self.n.div_euclid(BLOCK as i64);
        let thr = self.threshold();
        // blocks older than the kept levels read as 0, under any positive threshold
        let b0 = since.div_euclid(BLOCK as i64);
        let b0 = if thr > 0.0 { b0.max(self.rms.base() as i64) } else { b0 };
        let bl = BLOCK as i64;
        for b in b0..nb {
            if self.rms.get(b) >= thr && !(heard && self.is_own(b)) {
                let since = if heard { since.max(b * bl) } else { since };
                let lo = ((b - 1) * bl).max(0);
                let seg: Vec<f64> = if self.hp_blocks.get(b) {
                    let warm = (lo - LEVEL_WARM as i64).max(0);
                    let mut hp = LevelFilter::default();
                    self.buf.slice(warm, (b + 1) * bl).iter().map(|&s| hp.step(s)).skip((lo - warm) as usize)
                        .collect()
                } else {
                    self.buf.slice(lo, (b + 1) * bl).iter().map(|&s| s as f64).collect()
                };
                let blk = &seg[seg.len().saturating_sub(BLOCK)..];
                let r = (blk.iter().map(|s| s.powi(2)).sum::<f64>() / blk.len().max(1) as f64).sqrt();
                let level = thr.max(0.5 * r);
                return Some(match seg.iter().position(|&s| s.abs() > level) {
                    Some(h) => since.max(lo + h as i64),
                    None => b * bl,
                });
            }
        }
        None
    }

    /// Block levels [b0, b1) with the station's own transmissions and their guards as 0.
    pub fn rms_heard(&self, b0: i64, b1: i64) -> Vec<f64> {
        self.rms.slice(b0, b1).into_iter().enumerate().map(|(i, r)| if self.is_own(b0 + i as i64) { 0.0 } else { r }).collect()
    }

    /// Is everything from `sample` to now below the threshold?
    pub fn quiet_since(&self, sample: i64) -> bool {
        let thr = self.threshold();
        let b0 = sample.div_euclid(BLOCK as i64) + 1;
        (b0.max(0)..self.rms.len() as i64).all(|b| self.rms.get(b) < thr)
    }

    /// Samples [a, b) (clipped to what has arrived; older than the kept part: zeros).
    pub fn audio(&self, a: i64, b: i64) -> Vec<f32> {
        self.buf.slice(a.max(0), b.min(self.n))
    }

    /// The last block's level as it came, dB full scale.
    pub fn level_db(&self) -> f64 {
        20.0 * self.raw.get(self.raw.len() as i64 - 1).max(1e-10).log10()
    }
}

/// The input stream shared between the reader (a backend's thread or callback) and its
/// consumers (receivers, the busy detector, the watchdog, the output's clock).
pub struct Input {
    core: Mutex<InputCore>,
    cond: Condvar,
    alive: AtomicBool,
    /// Notified on every change of `alive` (never by a feed): [`Input::wait_alive`].
    alive_m: Mutex<()>,
    alive_cv: Condvar,
    /// The gain applied to samples as they are fed (f32 bits; 1.0: fed unchanged).
    gain: AtomicU32,
    /// Where fed samples are also sent (a recording).
    tap: OnceLock<Arc<Tap>>,
    /// Samples fed at full scale (before the gain), and all samples fed.
    clipped: AtomicU64,
    total: AtomicU64,
    /// Times the device was lost (`set_alive(false)` while alive), since the start.
    lost: AtomicU64,
    /// droidHPSDR: `retuned` calls.
    retunes: AtomicU64,
    relearns: AtomicU64,
}

/// A sample at least this large (before the gain) is at the sound card's full scale.
pub const FULL_SCALE: f32 = 0.999;

/// The input gain limits, dB.
pub const GAIN_MIN_DB: f64 = -20.0;
pub const GAIN_MAX_DB: f64 = 20.0;

impl Input {
    pub fn new(on_rms: f64, factor: f64) -> Self {
        Self::with_core(InputCore::new(on_rms, factor))
    }
    fn with_core(core: InputCore) -> Self {
        Self { core: Mutex::new(core), cond: Condvar::new(),
               alive: AtomicBool::new(true), alive_m: Mutex::new(()), alive_cv: Condvar::new(), gain: AtomicU32::new(1f32.to_bits()), tap: OnceLock::new(),
               clipped: AtomicU64::new(0), total: AtomicU64::new(0), lost: AtomicU64::new(0), retunes: AtomicU64::new(0), relearns: AtomicU64::new(0) }
    }
    /// Set the gain applied to samples fed from now on, dB (clamped to -20..+20; 0: the
    /// samples are fed unchanged).
    pub fn set_gain_db(&self, db: f64) {
        let db = if db.is_finite() { db.clamp(GAIN_MIN_DB, GAIN_MAX_DB) } else { 0.0 };
        let g = if db == 0.0 { 1.0 } else { 10f64.powf(db / 20.0) as f32 };
        if self.gain.swap(g.to_bits(), Ordering::Relaxed) != g.to_bits() {
            self.lock().reset_noise();
        }
    }
    /// droidHPSDR: the receiver went to another frequency: the noise there is learnt afresh.
    /// `again`: the same move, a little later, when nothing of the old frequency comes in any more.
    pub fn retuned(&self, again: bool) {
        self.lock().reset_noise();
        if again { &self.relearns } else { &self.retunes }.fetch_add(1, Ordering::Relaxed);
    }
    /// droidHPSDR: how often it did, and again (the busy detector starts afresh too).
    pub fn retunes(&self) -> (u64, u64) {
        (self.retunes.load(Ordering::Relaxed), self.relearns.load(Ordering::Relaxed))
    }
    /// The gain applied to fed samples, dB.
    pub fn gain_db(&self) -> f64 {
        20.0 * (f32::from_bits(self.gain.load(Ordering::Relaxed)) as f64).log10()
    }
    /// The link input ([`InputCore::link`]).
    pub fn link() -> Self {
        Self::with_core(InputCore::link())
    }
    pub fn lock(&self) -> MutexGuard<'_, InputCore> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Reader side: samples that arrived now. While the input is dead (`set_alive(false)`) the
    /// samples go into the stream but not to the tap: a recording leaves the dead stretch out.
    pub fn feed(&self, x: &[f32]) {
        self.feed_at(x, now());
    }
    pub fn feed_at(&self, x: &[f32], arrival: f64) {
        let full = x.iter().filter(|v| v.abs() >= FULL_SCALE).count() as u64;
        if full > 0 {
            self.clipped.fetch_add(full, Ordering::Relaxed);
        }
        self.total.fetch_add(x.len() as u64, Ordering::Relaxed);
        let g = f32::from_bits(self.gain.load(Ordering::Relaxed));
        let tap = self.tap.get().filter(|_| self.alive());
        if g == 1.0 {
            let pos = {
                let mut c = self.lock();
                let pos = c.fed();
                c.feed(x, arrival);
                pos
            };
            if let Some(t) = tap {
                t.send(Event::Rx { pos, x: x.to_vec() });
            }
        } else {
            let y: Vec<f32> = x.iter().map(|&v| v * g).collect();
            let pos = {
                let mut c = self.lock();
                let pos = c.fed();
                c.feed(&y, arrival);
                pos
            };
            if let Some(t) = tap {
                t.send(Event::Rx { pos, x: y });
            }
        }
        self.cond.notify_all();
    }
    /// Send every sample fed from now on to `tap` too (once per input; false: one is set).
    pub fn set_tap(&self, tap: Arc<Tap>) -> bool {
        self.tap.set(tap).is_ok()
    }
    /// Reader side: the device is gone (the watchdog reports MISSING SOUNDCARD).
    pub fn set_alive(&self, alive: bool) {
        if self.alive.swap(alive, Ordering::SeqCst) && !alive {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
        self.cond.notify_all();
        let _g = self.alive_m.lock().unwrap_or_else(|e| e.into_inner());
        self.alive_cv.notify_all();
    }
    /// Block until the input is alive, or `timeout` s; whether it is alive. Feeding does not
    /// wake it: a consumer idling on a dead input sleeps until the device is back.
    pub fn wait_alive(&self, timeout: f64) -> bool {
        let end = now() + timeout.max(0.0);
        let mut g = self.alive_m.lock().unwrap_or_else(|e| e.into_inner());
        while !self.alive() {
            let left = end - now();
            if left <= 0.0 {
                return false;
            }
            g = self.alive_cv.wait_timeout(g, Duration::from_secs_f64(left)).unwrap_or_else(|e| e.into_inner()).0;
        }
        true
    }
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    /// Times the device was lost since the start.
    pub fn lost_count(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }
    /// (samples fed at full scale before the gain, samples fed) since the start.
    pub fn clip_count(&self) -> (u64, u64) {
        (self.clipped.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
    pub fn n(&self) -> i64 {
        self.lock().n
    }
    pub fn time_of(&self, sample: i64) -> f64 {
        self.lock().time_of(sample)
    }
    pub fn sample_at(&self, t: f64) -> i64 {
        self.lock().sample_at(t)
    }
    pub fn onset(&self, since: i64) -> Option<i64> {
        self.lock().onset(since)
    }
    pub fn onset_heard(&self, since: i64) -> Option<i64> {
        self.lock().onset_heard(since)
    }
    pub fn rms_heard(&self, b0: i64, b1: i64) -> Vec<f64> {
        self.lock().rms_heard(b0, b1)
    }
    /// Is stream sample `sample` in one of the station's own transmissions or its guard?
    pub fn is_own_at(&self, sample: i64) -> bool {
        self.lock().is_own(sample.div_euclid(BLOCK as i64))
    }
    pub fn quiet_since(&self, sample: i64) -> bool {
        self.lock().quiet_since(sample)
    }
    pub fn threshold(&self) -> f64 {
        self.lock().threshold()
    }
    pub fn audio(&self, a: i64, b: i64) -> Vec<f32> {
        self.lock().audio(a, b)
    }
    /// The station's own transmission, the transmitter keyed from wall time `t0` to `t1` (the times
    /// on the air): marked on the input's timeline ([`InputCore::mark_own`]).
    pub fn own_tx(&self, t0: f64, t1: f64) {
        let mut c = self.lock();
        let (a, b) = (c.sample_at(t0), c.sample_at(t1));
        c.mark_own(a, b);
    }
    /// Block until at least `n` samples are in, or `timeout` s.
    pub fn wait(&self, n: i64, timeout: f64) -> bool {
        let end = now() + timeout;
        let mut g = self.lock();
        while g.n < n {
            let left = end - now();
            if left <= 0.0 {
                return false;
            }
            g = self
                .cond
                .wait_timeout(g, Duration::from_secs_f64(left))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, amp: f32, seed: &mut u64) -> Vec<f32> {
        (0..n)
            .map(|_| {
                *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((*seed >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 2.0 * amp
            })
            .collect()
    }

    #[test]
    fn input_gain() {
        let inp = Input::new(0.02, 1.7);
        assert_eq!(inp.gain_db(), 0.0);
        inp.feed(&[0.25; BLOCK]);
        assert_eq!(inp.audio(0, 1), vec![0.25]);
        inp.set_gain_db(6.0);
        inp.feed(&[0.25; BLOCK]);
        let v = inp.audio(BLOCK as i64, BLOCK as i64 + 1)[0];
        assert!((v - 0.25 * 10f32.powf(0.3)).abs() < 1e-6, "{v}");
        assert!((inp.gain_db() - 6.0).abs() < 1e-5);
        inp.set_gain_db(99.0);
        assert!((inp.gain_db() - GAIN_MAX_DB).abs() < 1e-5);
        inp.set_gain_db(0.0);
        assert_eq!(inp.gain_db(), 0.0);
    }

    #[test]
    fn full_scale_samples_are_counted_before_the_gain() {
        let inp = Input::new(0.02, 1.7);
        inp.set_gain_db(-20.0);
        inp.feed(&[1.0, -1.0, 0.5, 0.999]);
        assert_eq!(inp.clip_count(), (3, 4));
    }

    #[test]
    fn the_tap_gets_fed_samples_at_their_positions() {
        let inp = Input::new(0.02, 1.7);
        inp.feed(&[0.1; 100]);
        let (tap, rx) = crate::record::Tap::new(10);
        assert!(inp.set_tap(tap));
        inp.feed(&[0.2; 500]);
        inp.set_gain_db(6.0);
        inp.feed(&[0.25; 3]);
        let ev: Vec<Event> = rx.try_iter().collect();
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0], Event::Rx { pos: 100, x: vec![0.2; 500] });
        match &ev[1] {
            Event::Rx { pos, x } => {
                assert_eq!(*pos, 600);
                assert!((x[0] - 0.25 * 10f32.powf(0.3)).abs() < 1e-6);
            }
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn a_dead_input_feeds_its_stream_but_not_the_tap() {
        let inp = Input::new(0.02, 1.7);
        let (tap, rx) = crate::record::Tap::new(10);
        assert!(inp.set_tap(tap));
        inp.set_alive(false);
        inp.feed(&[0.0; BLOCK]);
        assert_eq!(inp.n(), BLOCK as i64);
        assert_eq!(rx.try_iter().count(), 0);
        inp.set_alive(true);
        inp.feed(&[0.1; BLOCK]);
        let ev: Vec<Event> = rx.try_iter().collect();
        assert_eq!(ev, vec![Event::Rx { pos: BLOCK as i64, x: vec![0.1; BLOCK] }]);
    }

    #[test]
    fn wait_alive_sleeps_through_feeds_until_the_device_is_back() {
        let inp = Arc::new(Input::link());
        assert!(inp.wait_alive(0.0));
        inp.set_alive(false);
        let t = now();
        assert!(!inp.wait_alive(0.05));
        assert!(now() - t >= 0.05);
        let i2 = inp.clone();
        let h = std::thread::spawn(move || {
            for _ in 0..10 {
                i2.feed(&[0.0; BLOCK]);
                std::thread::sleep(Duration::from_millis(5));
            }
            i2.set_alive(true);
        });
        assert!(inp.wait_alive(5.0));
        assert_eq!(inp.n(), 10 * BLOCK as i64);
        h.join().unwrap();
    }

    #[test]
    fn onset_search_starts_at_the_kept_levels() {
        // an onset asked for from long before the kept levels: found in them all the same
        let mut c = InputCore::link();
        let keep = (KEEP_IN / BLOCK) as i64;
        for _ in 0..2 * keep + 10 {
            c.push_block(&[0.0; BLOCK], 0.0);
        }
        assert!(c.rms.base() > 0);
        assert_eq!(c.onset(0), None);
        c.push_block(&[0.5; BLOCK], 0.0);
        assert!(c.onset(0).is_some_and(|o| o >= (2 * keep + 10) * BLOCK as i64), "{:?}", c.onset(0));
    }

    #[test]
    fn tail_indexing() {
        let mut t: Tail<f32> = Tail::new(10);
        for i in 0..25 {
            t.push(i as f32);
        }
        assert_eq!(t.len(), 25);
        assert!(t.base() > 0 && t.base() <= 15);
        assert_eq!(t.get(24), 24.0);
        assert_eq!(t.get(0), 0.0);
        assert_eq!(t.slice(20, 23), vec![20.0, 21.0, 22.0]);
        let s = t.slice(0, 25);
        assert_eq!(s.len(), 25);
        assert_eq!(s[24], 24.0);
        assert_eq!(t.slice(23, 40), vec![23.0, 24.0]);
    }

    #[test]
    fn percentile_interpolates_linearly() {
        let x = [1.0, 2.0, 3.0, 4.0, 10.0];
        assert!((percentile(&x, 5.0) - 1.2).abs() < 1e-12);
        assert!((percentile(&x, 50.0) - 3.0).abs() < 1e-12);
        assert!((percentile(&x, 100.0) - 10.0).abs() < 1e-12);
    }

    #[test]
    fn earliest_arrival_clock() {
        // reads of 480 samples arrive in 1024-sample periods: late by 0-21 ms at random; the
        // clock is the earliest arrival, so time_of is exact to the true start
        let mut c = InputCore::new(0.02, 1.7);
        let t0 = 1000.0;
        let mut seed = 7u64;
        let mut delivered = 0i64;
        let total = 480 * 400;
        let mut period_end = 1024i64;
        while delivered < total {
            // the server releases everything up to period_end at that period's end
            while delivered + 480 <= period_end {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let jitter = (seed >> 40) as f64 / (1u64 << 24) as f64 * 0.002;
                let n_after = delivered + 480;
                let arrival = t0 + period_end as f64 / RATE as f64 + jitter;
                let _ = n_after;
                c.push_block(&vec![0.0; 480], arrival);
                delivered += 480;
            }
            period_end += 1024;
        }
        // sample s reaches the source at t0 + s/RATE (+ the earliest lateness, ~0)
        for s in [0i64, 48000, 96000, 150000] {
            let err = c.time_of(s) - (t0 + s as f64 / RATE as f64);
            assert!(err.abs() < 0.0021, "time_of({s}) off by {err}");
        }
        let s = c.sample_at(t0 + 2.0);
        assert!((s - 96000).abs() <= 30, "sample_at {s}");
    }

    #[test]
    fn floor_onset_quiet() {
        let mut c = InputCore::new(0.02, 1.7);
        let mut seed = 3u64;
        let mut t = 0.0;
        for _ in 0..600 {
            c.push_block(&noise(480, 0.05, &mut seed), t);
            t += 0.01;
        }
        let fl = c.floor;
        assert!(fl > 0.02 && fl < 0.03, "floor {fl}");
        assert!(!c.hp_on, "white noise: levels as they came");
        let thr = c.threshold();
        assert!((thr - 1.7 * fl).abs() < 1e-12);
        // a burst starting at sample 600*480 + 1000
        let start = 600 * 480 + 1000;
        let mut x = noise(480 * 50, 0.05, &mut seed);
        for (i, s) in x.iter_mut().enumerate().skip(1000) {
            *s += 0.4 * ((i as f32) * 0.3).sin();
        }
        for b in x.chunks(480) {
            c.push_block(b, t);
            t += 0.01;
        }
        let o = c.onset(500 * 480).unwrap();
        assert!((o - start).abs() < 10, "onset {o} vs {start}");
        assert!(!c.quiet_since(start));
        assert!(c.onset(c.n).is_none());
    }

    /// 10 s of a receiver's noise (`noise_rms`; None: near-silence at -95 dBFS, a closed
    /// squelch), then cycles as a half-duplex receiver hears them: digital zero while its
    /// station transmits (0.5 s), its noise for 0.3 s, the other station's 1500 Hz signal of RMS
    /// `signal` (2 s), then, with `agc`, 0.6 s 35 dB and 0.6 s 13 dB under its noise (its AGC
    /// held down), else 0.4 s of its noise. Returns the link input and each signal's start.
    fn half_duplex(noise_rms: Option<f32>, signal: f32, agc: bool, cycles: usize) -> (InputCore, Vec<i64>) {
        let mut c = InputCore::link();
        let mut seed = 5u64;
        let mut t = 0.0;
        let mut starts = Vec::new();
        let push = |c: &mut InputCore, x: Vec<f32>, t: &mut f64| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, *t);
                *t += 0.01;
            }
        };
        // uniform noise of amplitude a has RMS a / sqrt(3)
        let amp = noise_rms.map_or(1.8e-5, |n| n * 3f32.sqrt());
        push(&mut c, noise(BLOCK * 1000, amp, &mut seed), &mut t);
        for _ in 0..cycles {
            push(&mut c, vec![0.0; BLOCK * 50], &mut t);
            push(&mut c, noise(BLOCK * 30, amp, &mut seed), &mut t);
            starts.push(c.n);
            let mut x = noise(BLOCK * 200, amp, &mut seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += signal * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            push(&mut c, x, &mut t);
            if agc {
                push(&mut c, noise(BLOCK * 60, amp * 0.018, &mut seed), &mut t);
                push(&mut c, noise(BLOCK * 60, amp * 0.22, &mut seed), &mut t);
            } else {
                push(&mut c, noise(BLOCK * 40, amp, &mut seed), &mut t);
            }
        }
        (c, starts)
    }

    #[test]
    fn link_input_follows_the_noise() {
        assert!(Input::link().lock().by_noise);
        assert!(!Input::new(0.02, 1.7).lock().by_noise);
    }

    #[test]
    fn link_noise_follows_the_gain() {
        // 20 dB less gain: the noise of the new level once 3.4 s of it are in
        let (c, _) = half_duplex(Some(0.01), 0.04, false, 6);
        let mut c = c;
        c.reset_noise();
        let mut seed = 11u64;
        for b in noise(BLOCK * 340, 0.001 * 3f32.sqrt(), &mut seed).chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
        assert!(c.threshold() < 2.0 * 0.001, "threshold {}", c.threshold());
    }

    #[test]
    fn link_noise_follows_a_quieter_band() {
        // the noise 20 dB down (another band), signals as before: the new noise once the floor
        // window no longer holds the old one, and the signals heard over it
        let (mut c, _) = half_duplex(Some(0.01), 0.04, true, 6);
        let mut seed = 13u64;
        let mut t = 0.0;
        let mut starts = Vec::new();
        for _ in 0..8 {
            for b in noise(BLOCK * 200, 0.001 * 3f32.sqrt(), &mut seed).chunks(BLOCK) {
                c.push_block(b, t);
                t += 0.01;
            }
            starts.push(c.n);
            let mut x = noise(BLOCK * 200, 0.001 * 3f32.sqrt(), &mut seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += 0.004 * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            for b in x.chunks(BLOCK) {
                c.push_block(b, t);
                t += 0.01;
            }
        }
        assert!(c.threshold() < 2.0 * 0.001, "threshold {}", c.threshold());
        onsets_at(&c, &starts[6..]);
    }

    /// Every signal's onset where it starts, and no onset in the noise before it.
    fn onsets_at(c: &InputCore, starts: &[i64]) {
        for &st in starts {
            let o = c.onset(st - BLOCK as i64 * 28);
            assert!(o.is_some_and(|o| (o - st).abs() < BLOCK as i64), "onset {o:?} vs {st} (threshold {})", c.threshold());
        }
    }

    #[test]
    fn link_onset_over_the_noise_at_any_level() {
        // the signal 12 dB over the noise, the noise from -40 to -75 dBFS: the floor is 0
        // (digital zero while transmitting), the threshold over the noise, under the signal, also
        // where the AGC's quiet stretches outnumber the noise in the floor window
        for (agc, noise_db) in [(false, -40.0), (false, -55.0), (false, -75.0), (true, -40.0), (true, -55.0)] {
            let n = 10f32.powf(noise_db / 20.0);
            let (c, starts) = half_duplex(Some(n), 4.0 * n, agc, 12);
            assert!(c.floor < 1e-4, "floor {}", c.floor);
            assert!(c.noise_own && (c.noise / n as f64 - 1.0).abs() < 0.2, "noise {} vs {n}", c.noise);
            assert!(c.threshold() > 1.5 * n as f64 && c.threshold() < 2.0 * n as f64, "threshold {}", c.threshold());
            onsets_at(&c, &starts);
        }
    }

    /// 10 s of a receiver's noise of RMS `n`, then `cycles` turns of a busy half-duplex link as
    /// that receiver hears them: its station transmits for `tx` s (its audio at the codec's floor,
    /// -96 dBFS), its AGC recovers over 1.2 s (30 dB under the noise rising to 3 dB under it, never
    /// under -96 dBFS), the other station's 1500 Hz signal 12 dB over the noise follows at once
    /// (1.4 s), then 0.02 s of noise: the noise is under 1 % of the floor window. With `marked`
    /// each transmission is marked as the station's own. Returns the link input and each signal's
    /// start.
    fn busy_link(n: f32, tx: f64, marked: bool, cycles: usize) -> (InputCore, Vec<i64>) {
        let mut c = InputCore::link();
        let mut seed = 21u64;
        let mut t = 0.0;
        let mut starts = Vec::new();
        let push = |c: &mut InputCore, x: Vec<f32>, t: &mut f64| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, *t);
                *t += 0.01;
            }
        };
        let u = 3f32.sqrt();
        let floor = 1.6e-5f32;
        push(&mut c, noise(BLOCK * 1000, n * u, &mut seed), &mut t);
        for _ in 0..cycles {
            let len = (tx * 100.0) as usize * BLOCK;
            if marked {
                // the engine marks a transmission before its audio comes back
                c.mark_own(c.n, c.n + len as i64);
            }
            push(&mut c, noise(len, floor * u, &mut seed), &mut t);
            for k in 0..120 {
                let db = -30.0 + 27.0 * k as f32 / 119.0;
                let r = (n * 10f32.powf(db / 20.0)).max(floor);
                push(&mut c, noise(BLOCK, r * u, &mut seed), &mut t);
            }
            starts.push(c.n);
            let mut x = noise(BLOCK * 140, n * u, &mut seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += 4.0 * n * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            push(&mut c, x, &mut t);
            push(&mut c, noise(BLOCK * 2, n * u, &mut seed), &mut t);
        }
        (c, starts)
    }

    #[test]
    fn a_tone_taken_for_the_noise_does_not_hide_later_signals_at_its_level() {
        // receiver noise; another station's 5 s tune 14 dB over it (steady: taken for the noise
        // while it lasts); the receiver's AGC 12 dB under the noise for 1.5 s after it; the noise
        // again for 6 s; then a burst and a frame at the tune's level: the noise is back at the
        // receiver's, and the frame has an onset
        let mut c = InputCore::link();
        let mut seed = 7u64;
        let mut t = 0.0;
        let push = |c: &mut InputCore, x: Vec<f32>, t: &mut f64| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, *t);
                *t += 0.01;
            }
        };
        let u = 3f32.sqrt();
        let n = 0.035f32;
        let tone = |len: usize, seed: &mut u64| {
            let mut x = noise(BLOCK * len, n * u, seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += 5.0 * n * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            x
        };
        push(&mut c, noise(BLOCK * 3000, n * u, &mut seed), &mut t);
        push(&mut c, tone(504, &mut seed), &mut t);
        push(&mut c, noise(BLOCK * 150, n * 0.25 * u, &mut seed), &mut t);
        push(&mut c, noise(BLOCK * 600, n * u, &mut seed), &mut t);
        assert!((c.noise / n as f64 - 1.0).abs() < 0.25, "noise {} vs {n} before the signals", c.noise);
        push(&mut c, tone(140, &mut seed), &mut t);
        push(&mut c, noise(BLOCK * 50, n * u, &mut seed), &mut t);
        let start = c.n;
        push(&mut c, tone(440, &mut seed), &mut t);
        assert!((c.noise / n as f64 - 1.0).abs() < 0.25, "noise {} vs {n} after the signals", c.noise);
        let on = c.onset(start - BLOCK as i64);
        assert!(on.is_some_and(|o| (o - start).abs() <= 2 * BLOCK as i64), "onset {on:?} vs {start}");
    }

    #[test]
    fn the_noise_recovers_after_an_unmarked_quiet_stretch() {
        // receiver noise, 4 s of it 30 dB down (the receiver muted by a transmission keyed at
        // the radio, not marked as this station's), then the noise again: the threshold comes
        // back over the noise within 1.5 s and stays there
        let mut c = InputCore::link();
        let mut x = 1u32;
        let mut noise = |g: f32| -> Vec<f32> {
            (0..BLOCK).map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                g * (((x >> 9) & 0xffff) as f32 / 32768.0 - 1.0)
            }).collect()
        };
        let n = 0.003f32;
        let mut t = 0.0;
        let mut feed = |c: &mut InputCore, g: f32, secs: f64| {
            for _ in 0..(secs * 100.0) as usize {
                c.feed(&noise(g), t);
                t += 0.01;
            }
        };
        feed(&mut c, n, 20.0);
        let before = c.threshold();
        let level = c.rms.get(c.rms.len() as i64 - 1);
        assert!(before > level, "{before} {level}");
        feed(&mut c, n * 0.03, 4.0);
        assert!(c.threshold() < level, "the quiet stretch lowers the noise");
        feed(&mut c, n, 1.5);
        let after = c.threshold();
        assert!(after > 1.2 * level && (after / before - 1.0).abs() < 0.3, "{after} vs {before}, level {level}");
        let b0 = c.rms.len() as i64;
        feed(&mut c, n, 20.0);
        assert!((b0..c.rms.len() as i64).all(|b| c.rms.get(b) < c.threshold()), "no block over the threshold afterwards");
    }

    /// Noise of RMS `rms` in a receiver's passband (white noise through a 16-sample moving
    /// average: up to ~3 kHz at 48 kHz), so its 10 ms block levels spread as a receiver's do
    /// (about -2..+3 dB around their median).
    fn band_noise(len: usize, rms: f32, seed: &mut u64) -> Vec<f32> {
        let w = noise(len + 16, 1.0, seed);
        let y: Vec<f32> = (0..len).map(|i| w[i..i + 16].iter().sum::<f32>()).collect();
        let r = (y.iter().map(|v| v * v).sum::<f32>() / len as f32).sqrt();
        y.into_iter().map(|v| v * rms / r).collect()
    }

    /// `secs` of passband noise of RMS `rms` into `c`, a block at a time.
    fn feed_band(c: &mut InputCore, rms: f32, secs: f64, seed: &mut u64) {
        for b in band_noise((secs * 100.0) as usize * BLOCK, rms, seed).chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
    }

    #[test]
    fn the_noise_follows_a_small_rise_after_signals() {
        // a receiver's noise with signals over it (the noise held is counted), its noise alone
        // for 130 s (the signals no longer in the levels kept), then three minutes of it 1 to 3
        // dB higher (the receiver's AGC back after a
        // link, the band livelier): the noise follows within 10 s and no block of the plain
        // noise is an onset afterwards
        for rise_db in [1.0f32, 2.0, 3.0] {
            let mut c = InputCore::link();
            let mut seed = 17u64;
            let n = 0.01f32;
            for _ in 0..8 {
                feed_band(&mut c, n, 6.0, &mut seed);
                let mut x = band_noise(BLOCK * 150, n, &mut seed);
                for (i, s) in x.iter_mut().enumerate() {
                    *s += 4.0 * n * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
                }
                for b in x.chunks(BLOCK) {
                    c.push_block(b, 0.0);
                }
            }
            feed_band(&mut c, n, 130.0, &mut seed);
            assert!(c.noise_own && c.threshold() > n as f64, "{rise_db} dB: threshold {}", c.threshold());
            let up = n * 10f32.powf(rise_db / 20.0);
            feed_band(&mut c, up, 10.0, &mut seed);
            let b0 = c.rms.len() as i64;
            feed_band(&mut c, up, 170.0, &mut seed);
            let over = (b0..c.rms.len() as i64).filter(|&b| c.rms.get(b) >= c.threshold()).count();
            assert_eq!(over, 0, "{rise_db} dB: threshold {} noise {} level {}", c.threshold(), c.noise, up);
            assert!(c.onset(b0 * BLOCK as i64).is_none(), "{rise_db} dB: an onset in plain noise (threshold {})", c.threshold());
        }
    }

    #[test]
    fn link_noise_held_through_a_busy_link() {
        // own transmissions at the codec's floor and the AGC's recovery after each, the noise under
        // 1 % of the window for 80 s: the noise heard before is kept, every signal heard (a reply
        // inside the guard after the station's transmission too); short transmissions with or
        // without the marker, long ones (4 s, a steady -96 dBFS) with it
        for noise_db in [-40.0f32, -55.0, -68.0, -75.0] {
            let n = 10f32.powf(noise_db / 20.0);
            for (tx, marked) in [(0.6, false), (0.6, true), (4.0, true)] {
                let (c, starts) = busy_link(n, tx, marked, if tx > 1.0 { 14 } else { 25 });
                assert!(c.noise_own && (c.noise / n as f64 - 1.0).abs() < 0.2,
                        "{noise_db} dBFS tx {tx} marked {marked}: noise {} vs {n}", c.noise);
                assert!(c.threshold() > 1.5 * n as f64 && c.threshold() < 2.0 * n as f64,
                        "{noise_db} dBFS tx {tx} marked {marked}: threshold {}", c.threshold());
                onsets_at(&c, &starts);
            }
        }
    }

    #[test]
    fn link_noise_not_taken_from_a_quieter_signal() {
        // a busy link whose noise is under 5 % of the floor window: per cycle the station's
        // transmission (marked), the AGC's recovery, the other station's short burst 29 dB over the
        // noise, the station's transmission again, its recovery, then its 4 s frame 22 dB over the
        // noise (6 dB under the burst, the window's lowest steady band): the noise held stays, the
        // threshold under the frame and the burst, every burst's onset found
        let n = 10f32.powf(-42.0 / 20.0);
        let u = 3f32.sqrt();
        let mut c = InputCore::link();
        let mut seed = 31u64;
        let push = |c: &mut InputCore, x: Vec<f32>| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
        };
        let tone = |len: usize, amp: f32, seed: &mut u64| -> Vec<f32> {
            let mut x = noise(len, n * u, seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += amp * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            x
        };
        let own = |c: &mut InputCore, seed: &mut u64| {
            let len = BLOCK * 50;
            c.mark_own(c.n, c.n + len as i64);
            push(c, noise(len, 1.6e-5 * u, seed));
            for k in 0..30 {
                let db = -24.0 + 21.0 * k as f32 / 29.0;
                push(c, noise(BLOCK, n * 10f32.powf(db / 20.0) * u, seed));
            }
        };
        push(&mut c, noise(BLOCK * 1000, n * u, &mut seed));
        let mut starts = Vec::new();
        for _ in 0..20 {
            own(&mut c, &mut seed);
            starts.push(c.n);
            push(&mut c, tone(BLOCK * 40, 28.0 * n, &mut seed));
            own(&mut c, &mut seed);
            push(&mut c, tone(BLOCK * 400, 12.6 * n, &mut seed));
        }
        assert!(c.threshold() < 2.0 * n as f64, "threshold {} noise {} vs {n}", c.threshold(), c.noise);
        onsets_at(&c, &starts[10..]);
    }

    #[test]
    fn heard_onsets_leave_out_own_transmissions_and_recovery() {
        // noise at -58 dBFS; the station's transmission comes back loud (the radio's monitor of it)
        // or at the codec's floor, then the receiver's recovery overshoots 6 dB over the noise for
        // 0.3 s and ramps back: no onset of another station from the keying to the guard's end, the
        // plain onset at the keying; another station's burst after it: its onset
        let n = 10f32.powf(-58.0 / 20.0);
        let u = 3f32.sqrt();
        for own_amp in [0.3f32, 1.6e-5] {
            let mut c = InputCore::link();
            let mut seed = 41u64;
            let push = |c: &mut InputCore, x: Vec<f32>| {
                for b in x.chunks(BLOCK) {
                    c.push_block(b, 0.0);
                }
            };
            push(&mut c, noise(BLOCK * 1500, n * u, &mut seed));
            let key = c.n;
            let tx = BLOCK * 300;
            c.mark_own(key, key + tx as i64);
            push(&mut c, noise(tx, own_amp * u, &mut seed));
            push(&mut c, noise(BLOCK * 30, 2.0 * n * u, &mut seed));
            for k in 0..90 {
                let db = -30.0 + 30.0 * k as f32 / 89.0;
                push(&mut c, noise(BLOCK, n * 10f32.powf(db / 20.0) * u, &mut seed));
            }
            push(&mut c, noise(BLOCK * 300, n * u, &mut seed));
            assert!(c.onset(key - BLOCK as i64).is_some_and(|o| o < key + (tx + BLOCK * 30) as i64), "{own_amp}: plain onset");
            assert_eq!(c.onset_heard(key - BLOCK as i64), None, "{own_amp}: threshold {} noise {}", c.threshold(), c.noise);
            assert!(c.rms_heard(key / BLOCK as i64, c.n / BLOCK as i64).iter().take(300 + 120).all(|&r| r == 0.0));
            let start = c.n;
            let mut x = noise(BLOCK * 140, n * u, &mut seed);
            for (i, s) in x.iter_mut().enumerate() {
                *s += 4.0 * n * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin();
            }
            push(&mut c, x);
            let o = c.onset_heard(key).expect("the other station's onset");
            assert!((o - start).abs() < BLOCK as i64, "{own_amp}: onset {} vs {start}", o);
            // a signal starting inside the guard and going on: its onset at the guard's end
            c.mark_own(c.n - BLOCK as i64 * 200, c.n - BLOCK as i64 * 180);
            let g = c.own.back().unwrap().1;
            assert_eq!(c.onset_heard(c.n - BLOCK as i64 * 210).map(|o| o.div_euclid(BLOCK as i64)), Some(g));
        }
    }

    #[test]
    fn own_transmissions_leave_the_floor_and_noise() {
        // a receiver whose audio while its station transmits is digital zero: marked, the floor
        // is the noise's (not 0) and the zeros never start the stream again
        let n = 0.003f32;
        let mut c = InputCore::link();
        let mut seed = 31u64;
        let u = 3f32.sqrt();
        for _ in 0..8 {
            for b in noise(BLOCK * 300, n * u, &mut seed).chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
            c.mark_own(c.n, c.n + (BLOCK * 400) as i64);
            for b in vec![0.0f32; BLOCK * 400].chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
        }
        for b in noise(BLOCK * 200, n * u, &mut seed).chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
        assert!((c.floor / n as f64) > 0.7, "floor {}", c.floor);
        assert_eq!(c.live_from, Some(0));
        assert!(c.noise_own && (c.noise / n as f64 - 1.0).abs() < 0.2, "noise {}", c.noise);
        assert!(c.is_own(c.rms.len() as i64 - 200 - 400) && !c.is_own(c.rms.len() as i64 - 1));
    }

    #[test]
    fn own_marks_merge_and_reach_back() {
        let mut c = InputCore::link();
        c.mark_own(48000, 96000);
        c.mark_own(96000 + 10, 120000);
        c.mark_own(10 * 48000, 11 * 48000);
        let g = (OWN_GUARD * RATE as f64) as i64 / BLOCK as i64;
        assert_eq!(c.own.len(), 2);
        assert!(c.is_own(100 - 5) && c.is_own(250 + g) && !c.is_own(250 + g + 2));
        assert!(c.is_own(1000) && !c.is_own(990));
    }

    #[test]
    fn link_onset_near_the_old_gate() {
        // noise at -37 dBFS, the signal at -24: the threshold over the noise, not at the gate
        let (c, starts) = half_duplex(Some(0.014), 0.06, true, 12);
        assert!(c.threshold() > 1.5 * 0.014, "threshold {}", c.threshold());
        onsets_at(&c, &starts);
    }

    #[test]
    fn link_onset_on_a_closed_squelch() {
        // near-silence between signals: the signals heard over it
        let (c, starts) = half_duplex(None, 0.003, false, 12);
        assert!(c.threshold() < 1e-4, "threshold {}", c.threshold());
        onsets_at(&c, &starts);
    }

    #[test]
    fn link_onset_on_a_gated_input() {
        // digital zero between signals of one level, no noise: the threshold at most the gate
        let mut c = InputCore::link();
        let mut seed = 3u64;
        for _ in 0..12 {
            for b in vec![0.0f32; BLOCK * 100].chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
            for b in noise(BLOCK * 200, 0.05, &mut seed).chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
        }
        assert!(!c.noise_own && c.threshold() <= GATE, "threshold {} noise {}", c.threshold(), c.noise);
    }

    /// A gated input (digital zero between transmissions, no noise) as a caller on a sound
    /// loopback sends its setup: request, 4.4 s handshake frame, the handshake again 5.0 s long
    /// (one level down), each 0.2-1.2 s after the one before; then, after `gap` s of zeros,
    /// `tail` s of signal at the same level. Every signal a 1500 Hz tone of RMS 0.27. With
    /// `dropout`, 513 samples of digital zero (10.7 ms) 0.98 s into the first handshake.
    fn gated_setup(long: f64, gap: f64, tail: f64, dropout: bool) -> (InputCore, i64) {
        let mut c = InputCore::link();
        let push = |c: &mut InputCore, x: Vec<f32>| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
        };
        let tone = |secs: f64| -> Vec<f32> {
            (0..(secs * RATE as f64) as usize)
                .map(|i| 0.27 * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin()).collect()
        };
        let zeros = |secs: f64| vec![0.0f32; (secs * RATE as f64) as usize];
        let mut x = zeros(1.0);
        for (on, off) in [(1.75, 1.25), (4.36, 1.0), (long, gap)] {
            let mut t = tone(on);
            if dropout && on == 4.36 {
                let at = (0.98 * RATE as f64) as usize;
                t.splice(at..at, vec![0.0; 513]);
            }
            x.extend(t);
            x.extend(zeros(off));
        }
        push(&mut c, x);
        let start = c.n;
        push(&mut c, tone(tail));
        (c, start)
    }

    #[test]
    fn link_gated_long_transmission_is_not_noise() {
        // the 5.0 s handshake and a 7.5 s two-frame transmission are signals, not the input's
        // noise: the next signal, 0.2 s after, has its onset; the threshold stays at the gate
        for (long, dropout) in [(5.0, false), (5.0, true), (7.5, false)] {
            let (c, start) = gated_setup(long, 0.2, 1.4, dropout);
            let ctx = format!("{long} s, dropout {dropout}");
            assert!(!c.noise_own && c.threshold() <= GATE, "{ctx}: threshold {} noise {}", c.threshold(), c.noise);
            let o = c.onset(start - BLOCK as i64 * 10);
            assert!(o.is_some_and(|o| (o - start).abs() < BLOCK as i64), "{ctx}: onset {o:?} vs {start}");
        }
        // while a long transmission goes on its level is not taken for the noise either
        let (c, _) = gated_setup(4.36, 1.0, 9.0, false);
        assert!(!c.noise_own && c.threshold() <= GATE, "threshold {} noise {}", c.threshold(), c.noise);
    }

    #[test]
    fn link_noise_ended_by_own_transmissions_and_a_dropout() {
        // a receiver muted to digital zero while its station transmits (marked), 6 s of its
        // noise between, one 40 ms dropout of digital zero in it: its noise, its own
        let n = 0.003f32;
        let u = 3f32.sqrt();
        let mut c = InputCore::link();
        let mut seed = 17u64;
        let push = |c: &mut InputCore, x: Vec<f32>| {
            for b in x.chunks(BLOCK) {
                c.push_block(b, 0.0);
            }
        };
        for k in 0..4 {
            push(&mut c, noise(BLOCK * 600, n * u, &mut seed));
            if k == 2 {
                push(&mut c, vec![0.0; BLOCK * 4]);
            }
            c.mark_own(c.n, c.n + (BLOCK * 200) as i64);
            push(&mut c, vec![0.0; BLOCK * 200]);
        }
        push(&mut c, noise(BLOCK * 100, n * u, &mut seed));
        assert!(c.noise_own && (c.noise / n as f64 - 1.0).abs() < 0.2, "noise {} own {}", c.noise, c.noise_own);
    }

    #[test]
    fn link_noise_after_digital_silence() {
        // 2 s of digital silence, then noise at -50 dBFS: no onset in the noise once the floor
        // window has 0.2 s of it
        let mut c = InputCore::link();
        let mut seed = 9u64;
        for b in vec![0.0f32; BLOCK * 200].chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
        for b in noise(BLOCK * 1000, 0.0055, &mut seed).chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
        assert_eq!(c.onset(BLOCK as i64 * 230), None, "threshold {}", c.threshold());
    }

    #[test]
    fn dc_and_hum_are_not_level() {
        // noise of 0.005 RMS with a DC of 0.05 and a 50 Hz hum of 0.05 (and its 3rd harmonic),
        // then a 1500 Hz burst of 0.05: floor and onset as without the DC and hum
        let mut c = InputCore::new(0.02, 1.7);
        let mut seed = 9u64;
        let mut i = 0usize;
        let blk = |amp: f32, seed: &mut u64, i: &mut usize| -> Vec<f32> {
            noise(480, 0.0087, seed).into_iter().map(|v| {
                let t = *i as f32 / RATE as f32;
                *i += 1;
                v + 0.05 + 0.05 * (2.0 * std::f32::consts::PI * 50.0 * t).sin()
                    + 0.01 * (2.0 * std::f32::consts::PI * 150.0 * t).sin()
                    + amp * (2.0 * std::f32::consts::PI * 1500.0 * t).sin()
            }).collect()
        };
        // the receiver muted to digital zero (DC and hum too) for 1.8 s of every 6 s
        for k in 0..1200 {
            let x = if k % 600 < 180 { vec![0.0; 480] } else { blk(0.0, &mut seed, &mut i) };
            c.push_block(&x, k as f64 * 0.01);
        }
        assert!(c.hp_on && c.floor < 0.007, "floor {}", c.floor);
        assert!(c.level_db() > 20.0 * c.floor.log10() + 10.0, "level as it came {}", c.level_db());
        assert!(c.onset(1000 * 480).is_none());
        let start = 1200 * 480;
        for k in 0..20 {
            c.push_block(&blk(0.05, &mut seed, &mut i), (1200 + k) as f64 * 0.01);
        }
        let o = c.onset(1100 * 480).unwrap();
        assert!((o - start).abs() < 40, "onset {o} vs {start}");
    }

    #[test]
    fn floor_starts_at_first_sound_and_restarts_after_silence() {
        let mut c = InputCore::new(0.02, 1.7);
        let mut seed = 5u64;
        // 1.35 s of exact zeros, then noise: the floor follows the noise once FLOOR_MIN blocks
        // of it are in (not 0 until the zeros are under 5 % of the window)
        for _ in 0..135 {
            c.push_block(&[0.0; 480], 0.0);
        }
        for _ in 0..320 {
            c.push_block(&noise(480, 0.05, &mut seed), 0.0);
        }
        assert!(c.floor > 0.02, "floor after first sound {}", c.floor);
        // 2 s of zeros (the source stopped), then noise again: the window restarts there
        for _ in 0..SILENCE_RESET {
            c.push_block(&[0.0; 480], 0.0);
        }
        let restart = c.rms.len();
        c.push_block(&noise(480, 0.05, &mut seed), 0.0);
        assert_eq!(c.live_from, Some(restart));
        for _ in 0..FLOOR_MIN + 20 {
            c.push_block(&noise(480, 0.05, &mut seed), 0.0);
        }
        assert!(c.floor > 0.02, "floor after the restart {}", c.floor);
    }

    #[test]
    fn keeps_120_s_to_240_s() {
        let mut c = InputCore::new(0.02, 1.7);
        let blk = vec![0.1f32; 480];
        for i in 0..(250 * 100) {
            c.push_block(&blk, i as f64 * 0.01);
        }
        assert_eq!(c.n, 250 * 48000);
        assert!(c.buf.base() as i64 >= c.n - 2 * KEEP_IN as i64);
        assert_eq!(c.audio(0, 10), vec![0.0; 10]); // gone: silence
        assert_eq!(c.audio(c.n - 5, c.n + 5), vec![0.1; 5]);
    }

    /// droidHPSDR: a packet of 32 s isn't the noise; a noise that has risen is, after `steady_up`.
    #[test]
    fn a_long_packet_is_not_the_noise() {
        for (over, secs) in [(6.0, 18), (6.0, 32), (9.0, 18), (9.0, 32), (12.0, 32), (20.0, 32)] {
            let (n, mut seed, mut t) = (0.001f32, 7u64, 0.0);
            let mut noise = |len: usize, rms: f32| -> Vec<f32> {
                (0..len).map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ((seed >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 2.0 * 3f32.sqrt() * rms
                }).collect()
            };
            let input = Input::link();
            input.lock().steady_up = 4000;
            let mut feed = |secs: usize, rms: f32| for _ in 0..secs * 10 {
                input.feed_at(&noise(4800, rms), t);
                t += 0.1;
            };
            let up = n * 10f32.powf(over / 20.0);
            let near = |want: f32| (input.lock().noise / want as f64 - 1.0).abs() < 0.35;
            feed(20, n);
            assert!(near(n), "the noise at first: {}", input.lock().noise);
            for _ in 0..3 {
                feed(secs, up);
                assert!(near(n), "{over} dB, {secs} s: {}", input.lock().noise);
                feed(4, n);
                assert!(near(n), "{over} dB, {secs} s, after it: {}", input.lock().noise);
            }
            feed(130, up);
            assert!(near(up), "{over} dB, the noise has risen: {}", input.lock().noise);
        }
    }
}
