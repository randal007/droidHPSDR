//! A speed test's own measurements: the input audio in 10 ms blocks (level, peaks, digital
//! silence; FM: whether the channel sense heard VARA FM in it), this station's transmissions
//! (PTT ON/OFF), the frames received (S/N, constellation error), and the audio devices' and
//! receiver's health. Each way's receiver figures ([`RxStats`]) and each station's own
//! ([`Own`]) go to the other station in the test's `GOT` and `END` lines as `key=value` words.
//!
//! Words (format 1; unknown keys are ignored, a missing key is unknown):
//! * receiver (`GOT`): `sn=min,median,max,n` (dB), `snt=t:dB;t:dB;..` (S/N of each good
//!   frame, `t` s after the first payload byte), `lvl` (the other station's signal at the
//!   input, RMS dBFS), `pk` (its block peaks, 99th percentile, dBFS), `cr` (crest: median
//!   block peak over the RMS, dB), `clip` (% of input samples at full scale before the
//!   input gain), `mer` (median constellation error ratio of its frames, dB), `merhi` (the
//!   same over the frames at the highest level heard), `fr` / `bad` (data frames heard /
//!   failed), `sil` (% of the time between signals that is digital silence), `flo` (the
//!   level between signals, RMS dBFS), `gaps` / `gapms` (dropouts: digital-silence runs of
//!   40 ms to 1 s with sound on both sides, outside this station's transmissions and the
//!   2.5 s after each; their count and the longest, ms), `in` (s of input analysed),
//!   `off=median,spread,n` (HF: the sender's frequency offset at the receiver, Hz: the
//!   weighted median of the data frames' corrections and control bursts' offsets the
//!   receiver heard from it since the link's setup, frames weighing most; their median
//!   absolute deviation, and their count)
//! * station (`GOT` and `END`): `drv` (FM drive level, dB; HF transmit amplitude, dBFS),
//!   `gain` (input gain, dB), `ur` / `late` / `olost` / `ilost` (output underruns, late
//!   bursts, output and input device losses during the test), `lag` (the receiver's largest
//!   lag behind the input, s), `deaf=median,n` (digital silence at the input after this
//!   station's transmissions: the median over `n` transmissions of the end of the last run
//!   of 20 ms or more within 2.5 s of the PTT release, s), `qe` (sender: % of its sending
//!   time with nothing queued), `reg` (1: a registered call)

use std::collections::BTreeMap;
use std::sync::Arc;

use verityrf_audio::output::PTT_OFF_LAG;
use verityrf_audio::{Input, RATE};

use crate::engine::HostEngine;

/// Samples per analysis block (10 ms).
pub const BLOCK: usize = 480;
const BLOCK_S: f64 = BLOCK as f64 / RATE as f64;
/// Blocks kept (400 s: the longest test and its handshakes).
const KEEP: usize = 40_000;
/// The window after a PTT release where the receiver's silence is its recovery, s.
pub const POST_TX: f64 = 2.5;
/// Around each transmission the input is not the other station's, s.
const TX_GUARD: f64 = 0.05;
/// A block with no sample above this is digital silence.
const ZERO: f32 = 1e-7;
/// The channel sense's VARA FM metric over which a block is the other station's signal.
const SENSE_ON: f64 = 0.4;
/// A dropout: digital silence of at least this many blocks, at most `GAP_MAX`.
const GAP_MIN: usize = 4;
const GAP_MAX: usize = 100;
/// The input's first seconds are left out of the dropouts (the link's own first
/// transmissions were before the test began), s.
const SETTLE: f64 = 3.0;
/// The silence after a transmission starts within this of the end of its audio and runs on
/// over gaps up to `DEAF_GAP`, s.
const DEAF_START: f64 = 0.15;
const DEAF_GAP: f64 = 0.12;
/// A receiver's silence after its transmission counts from this many blocks.
const DEAF_MIN: usize = 2;
/// A block whose mean is over this (and 4 times the input's usual) is a low-frequency thump.
const THUMP: f64 = 0.03;
/// A sample at least this large is at full scale.
const FULL: f32 = 0.999;

#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub t: f64,
    /// Mean square.
    pub ms: f32,
    pub max: f32,
    /// Mean (the block's content under ~50 Hz).
    pub mean: f32,
    pub zero: bool,
    /// FM: the channel sense heard VARA FM (None: HF, or no reading).
    pub sense: Option<bool>,
}

impl Block {
    fn db(&self) -> f64 {
        10.0 * (self.ms as f64).max(1e-20).log10()
    }
}

/// The input audio and transmissions of one test.
#[derive(Default)]
pub struct Meter {
    next: Option<i64>,
    pub blocks: Vec<Block>,
    /// This station's transmissions: (keyed, released (None: still on), its audio's end).
    pub tx: Vec<(f64, Option<f64>, f64)>,
    /// The hardware PTT's (lead + latency, tail), s (None: no device: VOX or the radio's own).
    pub ptt_timing: Option<(f64, f64)>,
    /// Good frames' constellation error ratio: (t, level, dB).
    pub mer: Vec<(f64, u32, f64)>,
    /// Frames heard on the link with the time at their start and end that carried no signal:
    /// (t, head s, tail s).
    pub edges: Vec<(f64, f64, f64)>,
    /// Bursts heard on the link: their frequency offsets (HF).
    pub offsets: Vec<crate::offset::Sample>,
    clip0: Option<(u64, u64)>,
    dev0: Option<Health>,
    /// The input's clip counter at each read: (t, at full scale, fed).
    clips: Vec<(f64, u64, u64)>,
}

/// The audio devices' counters (since the engine started).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Health {
    pub underruns: u64,
    pub late: u64,
    pub out_lost: u64,
    pub in_lost: u64,
}

pub fn health(e: &Arc<dyn HostEngine>) -> Health {
    let c = e.output().shared.counts();
    Health { underruns: c.underruns, late: c.late, out_lost: c.lost, in_lost: e.input().lost_count() }
}

impl Meter {
    /// Start counting from now.
    pub fn begin(&mut self, e: &Arc<dyn HostEngine>) {
        self.ptt_timing = e.output().ptt_timing();
        self.next = Some(e.input().n());
        self.clip0 = Some(e.input().clip_count());
        self.dev0 = Some(health(e));
    }

    /// Take the input that came since the last read (FM: `sense` the channel sense's VARA FM
    /// metric now, which covers it).
    pub fn read(&mut self, input: &Input, sense: Option<f64>) {
        let Some(from) = self.next else { return };
        let n = input.n();
        let whole = (n - from).max(0) as usize / BLOCK * BLOCK;
        if whole == 0 {
            return;
        }
        let x = input.audio(from, from + whole as i64);
        let t0 = input.time_of(from);
        let (c, f) = input.clip_count();
        self.clips.push((t0 + whole as f64 / RATE as f64, c, f));
        self.next = Some(from + whole as i64);
        let on = sense.map(|v| v >= SENSE_ON);
        for (k, c) in x.chunks_exact(BLOCK).enumerate() {
            let mut ss = 0.0f64;
            let mut sum = 0.0f64;
            let mut mx = 0.0f32;
            for &v in c {
                ss += (v as f64) * (v as f64);
                sum += v as f64;
                mx = mx.max(v.abs());
            }
            self.blocks.push(Block { t: t0 + k as f64 * BLOCK_S, ms: (ss / BLOCK as f64) as f32, max: mx,
                                     mean: (sum / BLOCK as f64) as f32, zero: mx < ZERO, sense: on });
        }
        if self.blocks.len() > KEEP {
            let d = self.blocks.len() - KEEP;
            self.blocks.drain(..d);
        }
    }

    /// The host's `PTT ON` / `PTT OFF` at `t` (the burst's first sample on the air / its last
    /// `PTT_OFF_LAG` ago): the transmitter keyed and released around them by the hardware PTT's
    /// lead and tail.
    pub fn ptt(&mut self, t: f64, on: bool) {
        let (lead, tail) = self.ptt_timing.unwrap_or((0.0, 0.0));
        if on {
            if self.tx.last().is_none_or(|w| w.1.is_some()) {
                self.tx.push((t - lead, None, f64::INFINITY));
            }
        } else if let Some(w) = self.tx.last_mut() {
            if w.1.is_none() {
                let end = t - PTT_OFF_LAG;
                w.1 = Some(end + tail);
                w.2 = end;
            }
        }
    }

    /// A good frame's constellation (points and the ideal set, OFDM/PSK).
    pub fn frame(&mut self, t: f64, level: u32, points: &[[f32; 2]], ideal: &[[f32; 2]]) {
        if let Some(m) = mer_db(points, ideal) {
            self.mer.push((t, level, m));
        }
    }

    /// Input samples at full scale over `[t_a, t_b]`, % of those fed (None: not read then).
    pub fn clip_pct(&self, t_a: f64, t_b: f64) -> Option<f64> {
        let a = self.clips.iter().rev().find(|c| c.0 <= t_a).or(self.clips.first())?;
        let b = self.clips.iter().rev().find(|c| c.0 <= t_b)?;
        let n = b.2.saturating_sub(a.2);
        (n > 0).then(|| b.1.saturating_sub(a.1) as f64 * 100.0 / n as f64)
    }

    /// Input samples at full scale and fed since `begin`.
    pub fn clip_since(&self, input: &Input) -> (u64, u64) {
        let (c, n) = input.clip_count();
        let (c0, n0) = self.clip0.unwrap_or((c, n));
        (c.saturating_sub(c0), n.saturating_sub(n0))
    }

    pub fn health_since(&self, e: &Arc<dyn HostEngine>) -> Health {
        let h = health(e);
        let h0 = self.dev0.unwrap_or(h);
        Health { underruns: h.underruns.saturating_sub(h0.underruns), late: h.late.saturating_sub(h0.late),
                 out_lost: h.out_lost.saturating_sub(h0.out_lost), in_lost: h.in_lost.saturating_sub(h0.in_lost) }
    }

    /// Where each block is: in or around a transmission, in the window after one, or neither.
    fn places(&self, a: usize, b: usize) -> Vec<Place> {
        let bl = &self.blocks[a..b];
        let mut out = vec![Place::Free; b - a];
        for (i, w) in self.tx.iter().enumerate() {
            let on = w.0 - TX_GUARD;
            let off = w.1.unwrap_or(f64::INFINITY) + TX_GUARD;
            let next = self.tx.get(i + 1).map_or(f64::INFINITY, |n| n.0 - TX_GUARD);
            let post = (w.2 + POST_TX).min(next).max(off);
            let k0 = bl.partition_point(|x| x.t + BLOCK_S <= on);
            let k1 = bl.partition_point(|x| x.t < off);
            let k2 = bl.partition_point(|x| x.t < post).max(k1);
            for o in &mut out[k0..k1.max(k0)] {
                *o = Place::Tx;
            }
            for o in &mut out[k1.max(k0)..k2] {
                if *o == Place::Free {
                    *o = Place::Post;
                }
            }
        }
        out
    }

    fn range(&self, t_a: f64, t_b: f64) -> (usize, usize) {
        let a = self.blocks.partition_point(|b| b.t < t_a);
        let b = self.blocks.partition_point(|b| b.t < t_b);
        (a, b.max(a))
    }

    /// The other station's signal and the input between signals over `[t_a, t_b)` (FM: by the
    /// channel sense; HF: blocks 10 dB over the quiet ones).
    pub fn audio(&self, t_a: f64, t_b: f64, fm: bool) -> AudioStats {
        let (a, b) = self.range(t_a, t_b);
        let bl = &self.blocks[a..b];
        let pl = self.places(a, b);
        let free: Vec<usize> = (0..bl.len()).filter(|&k| pl[k] == Place::Free).collect();
        let mut s = AudioStats { secs: free.len() as f64 * BLOCK_S, ..Default::default() };
        if free.is_empty() {
            return s;
        }
        let sensed: Vec<bool> = (0..bl.len()).map(|k| bl[k].sense == Some(true) && !bl[k].zero).collect();
        let sig: Vec<bool> = if fm && free.iter().filter(|&&k| sensed[k]).count() >= 50 {
            sensed
        } else {
            // the other station transmits most of the time this one does not: its signal is
            // the louder mode of the free blocks (all of them when there is no quieter one)
            let mut q: Vec<f64> = free.iter().filter(|&&k| !bl[k].zero).map(|&k| bl[k].db()).collect();
            q.sort_by(f64::total_cmp);
            let p = |f: f64| q.get(((q.len() as f64 * f) as usize).min(q.len().saturating_sub(1))).copied().unwrap_or(-200.0);
            let (lo, hi) = (p(0.2), p(0.8));
            let cut = if hi - lo >= 10.0 { lo + 10.0 } else { hi - 10.0 };
            (0..bl.len()).map(|k| !bl[k].zero && bl[k].db() > cut).collect()
        };
        let on: Vec<usize> = free.iter().copied().filter(|&k| sig[k]).collect();
        if on.len() >= 20 {
            let ms = on.iter().map(|&k| bl[k].ms as f64).sum::<f64>() / on.len() as f64;
            let rms = ms.sqrt();
            let mut mx: Vec<f64> = on.iter().map(|&k| bl[k].max as f64).collect();
            mx.sort_by(f64::total_cmp);
            s.level_db = Some(db20(rms));
            s.peak_db = Some(db20(mx[(mx.len() * 99 / 100).min(mx.len() - 1)]));
            s.crest_db = Some(db20(mx[mx.len() / 2]) - db20(rms));
            s.full_pct = Some(on.iter().filter(|&&k| bl[k].max >= FULL).count() as f64 * 100.0 / on.len() as f64);
        }
        s.sig_secs = on.len() as f64 * BLOCK_S;
        // between signals: away from transmissions and their windows
        // runs of silence up to `GAP_MAX` are dropouts, not the input between signals
        let mut short = vec![false; bl.len()];
        let mut k = 0;
        while k < bl.len() {
            if bl[k].zero {
                let st = k;
                while k < bl.len() && bl[k].zero {
                    k += 1;
                }
                if k - st <= GAP_MAX {
                    short[st..k].iter_mut().for_each(|x| *x = true);
                }
            } else {
                k += 1;
            }
        }
        let off: Vec<usize> = free.iter().copied().filter(|&k| !sig[k] && !short[k]).collect();
        if off.len() >= 50 {
            s.silent_pct = Some(off.iter().filter(|&&k| bl[k].zero).count() as f64 * 100.0 / off.len() as f64);
            let mut q: Vec<f64> = off.iter().filter(|&&k| !bl[k].zero).map(|&k| bl[k].db()).collect();
            q.sort_by(f64::total_cmp);
            s.floor_db = q.get(q.len() / 2).map(|v| (v * 10.0).round() / 10.0);
        }
        // dropouts: runs of silence with sound either side, in the free blocks
        let mut k = 0;
        while k < bl.len() {
            if bl[k].zero && pl[k] == Place::Free {
                let st = k;
                while k < bl.len() && bl[k].zero && pl[k] == Place::Free {
                    k += 1;
                }
                let len = k - st;
                let before = st > 0 && !bl[st - 1].zero;
                let after = k < bl.len() && !bl[k].zero;
                let settled = bl[st].t - self.blocks[0].t >= SETTLE;
                if (GAP_MIN..=GAP_MAX).contains(&len) && before && after && settled {
                    s.gaps += 1;
                    s.gap_ms = s.gap_ms.max(len as f64 * BLOCK_S * 1e3);
                }
            } else {
                k += 1;
            }
        }
        s
    }

    /// The input's silence after this station's transmissions: (median over its transmissions
    /// of the end of the last run of `DEAF_MIN` blocks or more, within `POST_TX` s of the end of
    /// its audio (before the next transmission), that is digital silence or a low-frequency
    /// thump (a block mean well over the input's usual), s after the audio's end; transmissions
    /// counted).
    pub fn deaf(&self) -> Option<(f64, usize)> {
        let all = self.places(0, self.blocks.len());
        let mut means: Vec<f64> = self.blocks.iter().zip(&all).filter(|(b, p)| **p == Place::Free && !b.zero)
            .map(|(b, _)| b.mean.abs() as f64).collect();
        means.sort_by(f64::total_cmp);
        let thump = (4.0 * means.get(means.len() / 2).copied().unwrap_or(0.0)).max(THUMP);
        let mut v = Vec::new();
        for (i, w) in self.tx.iter().enumerate() {
            let Some(off) = w.1 else { continue };
            let end_audio = w.2;
            let next = self.tx.get(i + 1).map_or(f64::INFINITY, |n| n.0 - TX_GUARD);
            let end = (end_audio + POST_TX).min(next);
            if self.blocks.last().is_none_or(|l| l.t < end.min(off + 0.5)) {
                continue;
            }
            let (a, b) = self.range(end_audio - 0.05, end);
            if b - a < 10 {
                continue;
            }
            let bl = &self.blocks[a..b];
            let deafb = |x: &Block| x.zero || x.mean.abs() as f64 > thump;
            // runs of DEAF_MIN blocks or more: the first within DEAF_START of the audio's end,
            // each next one within DEAF_GAP of the last
            let mut runs: Vec<(f64, f64)> = Vec::new();
            let mut k = 0;
            while k < bl.len() {
                if deafb(&bl[k]) {
                    let st = k;
                    while k < bl.len() && deafb(&bl[k]) {
                        k += 1;
                    }
                    if k - st >= DEAF_MIN {
                        runs.push((bl[st].t, bl[k - 1].t + BLOCK_S));
                    }
                } else {
                    k += 1;
                }
            }
            let mut last = 0.0f64;
            let mut at = end_audio + DEAF_START;
            for (a, b) in runs {
                if a > at {
                    break;
                }
                last = last.max(b - end_audio);
                at = b + DEAF_GAP;
            }
            v.push(last.max(0.0));
        }
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some((v[v.len() / 2], v.len()))
    }

    /// MER of the frames over `[t_a, t_b)`: (median, median at the highest level heard).
    /// A frame heard with `head` / `tail` s of its start / end without signal.
    pub fn edge(&mut self, t: f64, head: f64, tail: f64) {
        self.edges.push((t, head, tail));
    }

    /// The other station's frequency offset over `[t_a, t_b)` and `before` (control bursts
    /// heard before the test): (Hz, spread Hz, samples) of the frames and control bursts, the
    /// frames checked against the control bursts ([`crate::offset::estimate`]).
    pub fn offset_in(&self, t_a: f64, t_b: f64, before: &[crate::offset::Sample]) -> Option<(f64, f64, u32)> {
        use crate::offset::{control_ref, estimate, r1};
        let v: Vec<_> = before.iter().copied().chain(self.offsets.iter().copied().filter(|o| o.t >= t_a && o.t < t_b)).collect();
        let e = estimate(&v, control_ref(&v))?;
        Some((r1(e.hz), r1(e.spread), e.n as u32))
    }

    /// Frames over `[t_a, t_b)` measured for their edges, and of them those whose start (end)
    /// carried no signal with the median time missing: (frames, head, tail).
    pub fn edges_in(&self, t_a: f64, t_b: f64) -> (u32, Option<(u32, f64)>, Option<(u32, f64)>) {
        let e: Vec<&(f64, f64, f64)> = self.edges.iter().filter(|x| x.0 >= t_a && x.0 < t_b).collect();
        let cut = |f: fn(&(f64, f64, f64)) -> f64| {
            let v: Vec<f64> = e.iter().map(|x| f(x)).filter(|&v| v > 0.0).collect();
            median(&v).map(|m| (v.len() as u32, m))
        };
        (e.len() as u32, cut(|x| x.1), cut(|x| x.2))
    }

    pub fn mer_in(&self, t_a: f64, t_b: f64) -> (Option<f64>, Option<f64>) {
        let m: Vec<&(f64, u32, f64)> = self.mer.iter().filter(|x| x.0 >= t_a && x.0 < t_b).collect();
        let top = m.iter().map(|x| x.1).max();
        let all: Vec<f64> = m.iter().map(|x| x.2).collect();
        let hi: Vec<f64> = m.iter().filter(|x| Some(x.1) == top).map(|x| x.2).collect();
        (median(&all), median(&hi))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Free,
    Tx,
    Post,
}

/// The input over part of a test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStats {
    /// Input analysed (away from this station's transmissions), s.
    pub secs: f64,
    /// Of it, the other station's signal, s.
    pub sig_secs: f64,
    pub level_db: Option<f64>,
    pub peak_db: Option<f64>,
    pub crest_db: Option<f64>,
    /// Signal blocks with a sample at full scale, %.
    pub full_pct: Option<f64>,
    pub silent_pct: Option<f64>,
    pub floor_db: Option<f64>,
    pub gaps: u32,
    pub gap_ms: f64,
}

pub fn db20(v: f64) -> f64 {
    20.0 * v.max(1e-10).log10()
}

pub fn median(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    Some(if s.len() % 2 == 1 { s[s.len() / 2] } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0 })
}

/// Modulation error ratio of constellation points against their nearest ideal point, dB
/// (None: too few points or no ideal set).
pub fn mer_db(points: &[[f32; 2]], ideal: &[[f32; 2]]) -> Option<f64> {
    if points.len() < 16 || ideal.len() < 2 {
        return None;
    }
    let (mut sig, mut err) = (0.0f64, 0.0f64);
    for p in points {
        let mut best = (f64::INFINITY, 0.0f64);
        for q in ideal {
            let d = (p[0] - q[0]) as f64 * (p[0] - q[0]) as f64 + (p[1] - q[1]) as f64 * (p[1] - q[1]) as f64;
            if d < best.0 {
                best = (d, (q[0] as f64).powi(2) + (q[1] as f64).powi(2));
            }
        }
        err += best.0;
        sig += best.1;
    }
    (err > 0.0 && sig > 0.0).then(|| 10.0 * (sig / err).log10())
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// What the receiving station measured of one way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RxStats {
    /// S/N of each good frame: (s after the first payload byte, dB).
    pub snt: Vec<(f64, f64)>,
    /// HF: the same frames' readings on the channel's scale (`linkinsight::channel_snr`).
    pub snc: Vec<(f64, f64)>,
    /// (min, median, max, n) of the S/N; with `snt` empty this is all there is.
    pub sn: Option<(f64, f64, f64, u32)>,
    pub level_db: Option<f64>,
    pub peak_db: Option<f64>,
    pub crest_db: Option<f64>,
    pub clip_pct: Option<f64>,
    /// Signal blocks with a sample at full scale, %.
    pub full_pct: Option<f64>,
    pub mer_db: Option<f64>,
    pub mer_hi_db: Option<f64>,
    pub frames: u32,
    pub bad: u32,
    /// Frames measured for their edges; of them those whose start / end carried no signal,
    /// with the median time missing, s (`Meter::edges_in`).
    pub edged: u32,
    pub cut_head: Option<(u32, f64)>,
    pub cut_tail: Option<(u32, f64)>,
    pub silent_pct: Option<f64>,
    pub floor_db: Option<f64>,
    pub gaps: u32,
    pub gap_ms: f64,
    /// Input analysed, s.
    pub secs: f64,
    /// The sender's frequency offset at the receiver: (median, spread, samples), Hz (HF).
    pub offset: Option<(f64, f64, u32)>,
}

impl RxStats {
    pub fn sn_summary(v: &[f64]) -> Option<(f64, f64, f64, u32)> {
        let m = median(v)?;
        Some((v.iter().cloned().fold(f64::INFINITY, f64::min), m, v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
              v.len() as u32))
    }

    pub fn words(&self) -> String {
        let mut w: Vec<String> = Vec::new();
        if let Some((a, m, b, n)) = self.sn {
            w.push(format!("sn={},{},{},{n}", r1(a), r1(m), r1(b)));
        }
        if !self.snt.is_empty() {
            w.push(format!("snt={}", self.snt.iter().map(|(t, v)| format!("{}:{}", r1(*t), r1(*v))).collect::<Vec<_>>().join(";")));
        }
        if !self.snc.is_empty() {
            w.push(format!("snc={}", self.snc.iter().map(|(t, v)| format!("{}:{}", r1(*t), r1(*v))).collect::<Vec<_>>().join(";")));
        }
        for (k, v) in [("lvl", self.level_db), ("pk", self.peak_db), ("cr", self.crest_db), ("mer", self.mer_db),
                       ("merhi", self.mer_hi_db), ("sil", self.silent_pct), ("flo", self.floor_db), ("fs", self.full_pct)] {
            if let Some(v) = v {
                w.push(format!("{k}={}", r1(v)));
            }
        }
        if let Some(c) = self.clip_pct {
            w.push(format!("clip={}", (c * 1000.0).round() / 1000.0));
        }
        w.push(format!("fr={} bad={} gaps={} gapms={} in={}", self.frames, self.bad, self.gaps, self.gap_ms.round(), r1(self.secs)));
        if self.edged > 0 {
            w.push(format!("edg={}", self.edged));
        }
        for (k, c) in [("cuth", self.cut_head), ("cutt", self.cut_tail)] {
            if let Some((n, s)) = c {
                w.push(format!("{k}={n},{}", (s * 1000.0).round()));
            }
        }
        if let Some((m, s, n)) = self.offset {
            w.push(format!("off={},{},{n}", r1(m), r1(s)));
        }
        w.join(" ")
    }

    pub fn parse(kv: &BTreeMap<String, String>) -> Self {
        let f = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let u = |k: &str| kv.get(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let sn = kv.get("sn").and_then(|v| {
            let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
            (p.len() == 4).then(|| (p[0], p[1], p[2], p[3] as u32))
        });
        let series = |k: &str| kv.get(k).map(|v| v.split(';').filter_map(|p| {
            let (a, b) = p.split_once(':')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        }).collect()).unwrap_or_default();
        let (snt, snc) = (series("snt"), series("snc"));
        let cut = |k: &str| kv.get(k).and_then(|v| {
            let (n, ms) = v.split_once(',')?;
            Some((n.parse::<u32>().ok()?, ms.parse::<f64>().ok().filter(|m| m.is_finite())? / 1000.0))
        });
        let offset = kv.get("off").and_then(|v| {
            let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).filter(|x: &f64| x.is_finite()).collect();
            (p.len() == 3).then(|| (p[0], p[1], p[2] as u32))
        });
        RxStats { offset, snt, snc, sn, level_db: f("lvl"), peak_db: f("pk"), crest_db: f("cr"), clip_pct: f("clip"), full_pct: f("fs"),
                  mer_db: f("mer"), mer_hi_db: f("merhi"), frames: u("fr"), bad: u("bad"), edged: u("edg"),
                  cut_head: cut("cuth"), cut_tail: cut("cutt"), silent_pct: f("sil"),
                  floor_db: f("flo"), gaps: u("gaps"), gap_ms: f("gapms").unwrap_or(0.0), secs: f("in").unwrap_or(0.0) }
    }
}

/// A station's own figures over the test.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub drive_db: Option<f64>,
    pub gain_db: Option<f64>,
    pub health: Option<Health>,
    pub lag_s: Option<f64>,
    /// Over the second the largest lag was noted in: the engine's CPU (% of one core) and the
    /// machine's (% of all its cores), and the cores the engine's decoding can use.
    pub lag_cpu: Option<f64>,
    pub lag_sys: Option<f64>,
    pub lag_cores: Option<u32>,
    /// (median, transmissions)
    pub deaf: Option<(f64, usize)>,
    pub queue_empty_pct: Option<f64>,
    pub registered: Option<bool>,
    /// The transmitter is keyed by a hardware PTT (else VOX or the radio's own).
    pub hw_ptt: Option<bool>,
    /// The station's input over the whole test (dropouts, silence between signals).
    pub gaps: u32,
    pub gap_ms: f64,
}

impl Own {
    pub fn words(&self) -> String {
        let mut w: Vec<String> = Vec::new();
        if let Some(v) = self.drive_db {
            w.push(format!("drv={}", r1(v)));
        }
        if let Some(v) = self.gain_db {
            w.push(format!("gain={}", r1(v)));
        }
        if let Some(h) = self.health {
            w.push(format!("ur={} late={} olost={} ilost={}", h.underruns, h.late, h.out_lost, h.in_lost));
        }
        if let Some(v) = self.lag_s {
            w.push(format!("lag={}", (v * 100.0).round() / 100.0));
        }
        if let Some(v) = self.lag_cpu {
            w.push(format!("lcpu={}", r1(v)));
        }
        if let Some(v) = self.lag_sys {
            w.push(format!("lsys={}", r1(v)));
        }
        if let Some(v) = self.lag_cores {
            w.push(format!("lcores={v}"));
        }
        if let Some((m, n)) = self.deaf {
            w.push(format!("deaf={},{n}", (m * 100.0).round() / 100.0));
        }
        if let Some(v) = self.queue_empty_pct {
            w.push(format!("qe={}", r1(v)));
        }
        if let Some(r) = self.registered {
            w.push(format!("reg={}", r as u8));
        }
        if let Some(r) = self.hw_ptt {
            w.push(format!("hw={}", r as u8));
        }
        w.push(format!("tgaps={} tgapms={}", self.gaps, self.gap_ms.round()));
        w.join(" ")
    }

    pub fn parse(kv: &BTreeMap<String, String>) -> Self {
        let f = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let u = |k: &str| kv.get(k).and_then(|v| v.parse::<u64>().ok());
        let health = match (u("ur"), u("late"), u("olost"), u("ilost")) {
            (Some(a), Some(b), Some(c), Some(d)) => Some(Health { underruns: a, late: b, out_lost: c, in_lost: d }),
            _ => None,
        };
        let deaf = kv.get("deaf").and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        });
        Own { drive_db: f("drv"), gain_db: f("gain"), health, lag_s: f("lag"), lag_cpu: f("lcpu"), lag_sys: f("lsys"),
              lag_cores: u("lcores").map(|v| v as u32), deaf, queue_empty_pct: f("qe"),
              registered: kv.get("reg").map(|v| v == "1"), hw_ptt: kv.get("hw").map(|v| v == "1"), gaps: u("tgaps").unwrap_or(0) as u32,
              gap_ms: f("tgapms").unwrap_or(0.0) }
    }
}

/// `key=value` words of a line (others skipped).
pub fn words(line: &str) -> BTreeMap<String, String> {
    line.split(' ').filter_map(|w| w.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(m: &mut Meter, t0: f64, secs: f64, f: impl Fn(f64) -> f32) {
        let n = (secs / BLOCK_S) as usize;
        for k in 0..n {
            let t = t0 + k as f64 * BLOCK_S;
            let x: Vec<f32> = (0..BLOCK).map(|i| f(t + i as f64 / RATE as f64)).collect();
            let ms = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / BLOCK as f64;
            let mx = x.iter().fold(0f32, |a, v| a.max(v.abs()));
            let mean = x.iter().map(|v| *v as f64).sum::<f64>() / BLOCK as f64;
            m.blocks.push(Block { t, ms: ms as f32, max: mx, mean: mean as f32, zero: mx < ZERO, sense: None });
        }
    }

    #[test]
    fn deaf_and_gaps() {
        let mut m = Meter::default();
        // transmissions at 0-1 s and 3-4 s; silent 0.3 s after each; a dropout at 7.0-7.1 s
        m.ptt(0.0, true);
        m.ptt(1.0, false);
        m.ptt(3.0, true);
        m.ptt(4.0, false);
        feed(&mut m, 0.0, 9.0, |t| {
            let tx = (0.0..1.3).contains(&t) || (3.0..4.3).contains(&t) || (7.0..7.1).contains(&t);
            if tx { 0.0 } else { 0.1 * (t * 6000.0).sin() as f32 }
        });
        let (d, n) = m.deaf().unwrap();
        assert_eq!(n, 2);
        assert!((d - 0.345).abs() < 0.02, "{d}");
        let a = m.audio(0.0, 9.0, false);
        assert_eq!(a.gaps, 1);
        assert!((a.gap_ms - 100.0).abs() < 11.0, "{}", a.gap_ms);
    }

    #[test]
    fn levels_and_crest() {
        let mut m = Meter::default();
        // a sine at 0.1 peak between quiet: crest 3 dB
        feed(&mut m, 0.0, 6.0, |t| if (1.0..5.0).contains(&t) { 0.1 * (t * 6283.0).sin() as f32 } else { 1e-4 * (t * 7000.0).sin() as f32 });
        let a = m.audio(0.0, 6.0, false);
        assert!((a.level_db.unwrap() + 23.0).abs() < 0.2, "{:?}", a.level_db);
        assert!((a.crest_db.unwrap() - 3.0).abs() < 0.2, "{:?}", a.crest_db);
        assert_eq!(a.silent_pct, Some(0.0));
        assert_eq!(a.gaps, 0);
    }

    #[test]
    fn mer() {
        let ideal = [[1.0f32, 0.0], [-1.0, 0.0]];
        let pts: Vec<[f32; 2]> = (0..100).map(|i| [if i % 2 == 0 { 1.1 } else { -0.9 }, 0.0]).collect();
        assert!((mer_db(&pts, &ideal).unwrap() - 20.0).abs() < 1e-3);
    }

    #[test]
    fn words_round_trip() {
        let r = RxStats { snt: vec![(1.5, 20.1), (6.2, 22.0)], snc: vec![(1.5, 31.4)], sn: Some((20.1, 21.0, 22.0, 2)), level_db: Some(-16.2),
                          peak_db: Some(-5.0), crest_db: Some(8.1), clip_pct: Some(0.0), full_pct: Some(0.0), mer_db: Some(19.3),
                          mer_hi_db: Some(18.0), frames: 4, bad: 1, edged: 6, cut_head: None, cut_tail: Some((3, 0.048)),
                          silent_pct: Some(0.0), floor_db: Some(-70.1), gaps: 0, gap_ms: 0.0, secs: 10.0,
                          offset: Some((-58.3, 1.2, 14)) };
        assert_eq!(RxStats::parse(&words(&format!("VRFTEST/1 GOT 1 2.0 {}", r.words()))), r);
        let o = Own { drive_db: Some(-5.0), gain_db: Some(0.0), health: Some(Health { underruns: 1, late: 0, out_lost: 0, in_lost: 2 }),
                      lag_s: Some(0.05), lag_cpu: Some(44.6), lag_sys: Some(16.2), lag_cores: Some(8),
                      deaf: Some((0.03, 7)), queue_empty_pct: Some(2.5), registered: Some(true),
                      hw_ptt: Some(true), gaps: 1, gap_ms: 80.0 };
        assert_eq!(Own::parse(&words(&o.words())), o);
        let mut m = Meter::default();
        for (t, h, tl) in [(1.0, 0.0, 0.048), (2.0, 0.0, 0.0), (3.0, 0.024, 0.072), (4.0, 0.0, 0.048), (9.0, 0.0, 0.5)] {
            m.edge(t, h, tl);
        }
        assert_eq!(m.edges_in(0.0, 5.0), (4, Some((1, 0.024)), Some((3, 0.048))));
        assert_eq!(Own::parse(&words("VRFTEST/1 GOT 1 2.0")), Own::default());
    }
}
