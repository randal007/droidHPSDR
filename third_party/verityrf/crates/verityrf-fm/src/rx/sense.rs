//! Channel sensing on the receiver's 6 kHz stream: is another station on the air?
//!
//! Two detectors run side by side:
//!
//! * **OFDM**: a VARA FM transmission repeats each symbol's last [`CP`] samples in its cyclic
//!   prefix, so the product `z(m) z*(m - NF)` has a non-zero mean at one phase of the
//!   [`SYMLEN`]-sample symbol period. The products are folded by phase over the last
//!   [`CP_SYMBOLS`] symbols and summed over a prefix-long window; the metric is the largest
//!   window's magnitude less the median window's, over the window's sample count. The stream
//!   is first whitened by a linear predictor of its running autocorrelation (coloured noise
//!   would otherwise correlate over short lags), and each product is divided by its samples'
//!   power so a click or a loud stretch weighs as one sample; windows less than half sound
//!   (digital silence) give 0. Noise, tones, hum and voice have no peak at one phase.
//! * **Energy**: the in-band spectrum (the bandwidth's carrier bins) of each 128-sample frame
//!   is compared bin by bin with a learned reference: the 30th percentile of each bin's power
//!   over the last [`HIST_FRAMES`] frames that were not digital silence. With `g` the median
//!   of the bins' ratios to the reference, a frame is hot when at least `min_bins` bins are
//!   `bin_ratio` times `g` or more in it and, at the same bin or a neighbour, in the frame
//!   before (a spectrum unlike the noise's that holds: tones, voice, modems; a receiver's noise whose bins swing widely
//!   from frame to frame puts its peaks in different bins each frame) or when `g` itself is
//!   `level` over the reference (a much louder in-band sound). Slow level
//!   changes of the noise move every bin alike and only move `g`; a click lasts a frame or
//!   two; digital silence and dropouts (frames 20 dB under the reference) are neither hot
//!   nor learned. A frame with less in-band power than [`QUIET_DB`] is never hot: a closed
//!   squelch's near-silence, hiss and small clicks are not a station. The energy detector is
//!   busy when `sustain` of the last `window` frames were hot; while the reference itself is
//!   under [`QUIET_DB`] (a closed squelch) it takes `closed_sustain` of `closed_window`, so
//!   squelch tails and short openings on noise under ~0.3 s are not busy while a station that
//!   opens the squelch is.

use std::collections::VecDeque;
use std::sync::Arc;

use num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use super::{Track, CP, NF, SYMLEN};
use crate::level::{Bandwidth, Record, RECORDS};

/// Symbols the prefix correlation is folded over.
pub const CP_SYMBOLS: usize = 10;
/// Frames (128 samples, 21.3 ms) in the energy reference's history (15 s).
pub const HIST_FRAMES: usize = 704;
/// Frames of history before the energy detector decides.
pub const MIN_HIST: usize = 48;
/// The reference percentile of each bin.
const REF_PCT: f64 = 0.30;
/// Frames between recomputations of the reference.
const REF_EVERY: usize = 8;
/// A frame with less power than this (mean |z|^2) is digital silence.
const SILENCE: f64 = 1e-11;
/// In-band power (dBFS) under which a frame is never hot, and under which the reference is a
/// closed squelch.
pub const QUIET_DB: f64 = -80.0;
/// A frame this far under the reference's in-band power is a dropout.
const DROPOUT: f64 = 0.01;
/// A bin's reference is at least this fraction of the median bin's.
const REF_CLAMP: f64 = 1e-3;
/// Consecutive symbol evaluations over the threshold before the OFDM detector is busy.
const CP_CONSECUTIVE: u32 = 2;
/// Order of the whitening predictor.
const LPC_ORDER: usize = 4;
/// Per-sample weight of the predictor's running autocorrelation (time constant ~2 s).
const ACF_RATE: f64 = 1.0 / 12_000.0;
/// Frames the in-band level readout is averaged over (~250 ms).
const LEVEL_FRAMES: usize = 12;

/// How readily the energy detector calls the channel busy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sensitivity {
    /// The energy detector never calls it busy; VARA FM transmissions still do.
    Off,
    /// A stronger and longer signal is needed.
    Low,
    #[default]
    Normal,
    /// A weaker and shorter signal is enough.
    High,
}

impl Sensitivity {
    pub const NAMES: [&'static str; 4] = ["off", "low", "normal", "high"];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "low" => Some(Self::Low),
            "normal" => Some(Self::Normal),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    fn tuning(self) -> Tuning {
        match self {
            Self::Off | Self::Normal => Tuning { bin_ratio: 10.0, min_bins: 3, level_db: 14.0, sustain: 8, window: 15,
                                                 closed_sustain: 16, closed_window: 18, cp: 0.30 },
            Self::Low => Tuning { bin_ratio: 16.0, min_bins: 4, level_db: 20.0, sustain: 14, window: 24,
                                  closed_sustain: 22, closed_window: 24, cp: 0.38 },
            Self::High => Tuning { bin_ratio: 8.0, min_bins: 3, level_db: 10.0, sustain: 6, window: 12,
                                   closed_sustain: 13, closed_window: 15, cp: 0.25 },
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Tuning {
    /// A bin is hot at this many times the median bin ratio.
    bin_ratio: f64,
    /// Hot bins that make a hot frame (one more per 50 bins of the band).
    min_bins: usize,
    /// The median bin ratio that makes a hot frame by itself, dB.
    level_db: f64,
    /// Hot frames of the last `window` for busy.
    sustain: usize,
    window: usize,
    /// Hot frames of the last `closed_window` for busy while the reference is under
    /// [`QUIET_DB`].
    closed_sustain: usize,
    closed_window: usize,
    /// OFDM metric threshold.
    cp: f64,
}

/// What the detectors see now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SenseView {
    /// In-band level over the last ~250 ms, dBFS (None: digital silence).
    pub level_db: Option<f64>,
    /// The learned reference's in-band level, dBFS (None: not learned yet).
    pub floor_db: Option<f64>,
    /// The OFDM metric (0..1).
    pub ofdm: f64,
    /// The OFDM detector is busy.
    pub ofdm_busy: bool,
    /// Hot frames of the energy detector's window.
    pub hot: usize,
    /// The energy detector is busy (whatever the sensitivity: Off still reports it).
    pub energy_busy: bool,
    /// Either detector calls the channel busy under the sensitivity.
    pub busy: bool,
}

pub struct ChannelSense {
    bw: Bandwidth,
    sens: Sensitivity,
    tune: Tuning,
    next: i64,
    // OFDM
    acf: [Complex64; LPC_ORDER + 1],
    lpc: Vec<Complex64>,
    ring_e: Vec<Complex64>,
    ring_q: Vec<Complex64>,
    ring_p: Vec<f64>,
    filled: usize,
    cp_metric: f64,
    cp_over: u32,
    // energy
    lo: usize,
    hi: usize,
    fft: Arc<dyn Fft<f64>>,
    hann: Vec<f64>,
    win_power: f64,
    frame: Vec<Complex64>,
    scratch: Vec<Complex64>,
    hist: VecDeque<Vec<f32>>,
    since_ref: usize,
    reference: Option<Vec<f64>>,
    /// The reference's in-band power.
    floor: Option<f64>,
    /// The bins over the bin rule's threshold in the last judged frame.
    prev_bins: Vec<bool>,
    hot: VecDeque<bool>,
    levels: VecDeque<Option<f64>>,
}

/// The prediction-error filter's taps (after the leading 1) of the autocorrelation `r`
/// (Levinson-Durbin, the zero lag raised by 3 % so the whitening gain stays bounded).
fn levinson(r: &[Complex64]) -> Vec<Complex64> {
    let mut e = r[0].re * 1.03;
    if e <= 1e-30 {
        return Vec::new();
    }
    let mut a: Vec<Complex64> = Vec::with_capacity(r.len() - 1);
    for k in 1..r.len() {
        let mut acc = r[k];
        for j in 1..k {
            acc += a[j - 1] * r[k - j];
        }
        let kk = -acc / e;
        let prev = a.clone();
        for j in 1..k {
            a[j - 1] = prev[j - 1] + kk * prev[k - j - 1].conj();
        }
        a.push(kk);
        e *= 1.0 - kk.norm_sqr();
        if e <= 1e-30 {
            break;
        }
    }
    a
}

fn quiet() -> f64 {
    10f64.powf(QUIET_DB / 10.0)
}

fn band(bw: Bandwidth) -> (usize, usize) {
    let (mut lo, mut hi) = (usize::MAX, 0);
    for i in 0..RECORDS {
        let Some(r) = Record::new(i) else { continue };
        let p = bw.params(r);
        for b in p.bins() {
            lo = lo.min(b);
            hi = hi.max(b);
        }
    }
    (lo.min(NF - 1), hi.min(NF - 1))
}

impl ChannelSense {
    pub fn new(bw: Bandwidth) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(NF);
        let scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        let hann: Vec<f64> = (0..NF).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / NF as f64).cos()).collect();
        let win_power = NF as f64 * hann.iter().map(|w| w * w).sum::<f64>();
        let (lo, hi) = band(bw);
        let n = CP_SYMBOLS * SYMLEN as usize;
        let sens = Sensitivity::default();
        Self {
            bw,
            sens,
            tune: sens.tuning(),
            next: i64::MIN,
            acf: [Complex64::default(); LPC_ORDER + 1],
            lpc: Vec::new(),
            ring_e: vec![Complex64::default(); NF],
            ring_q: vec![Complex64::default(); n],
            ring_p: vec![0.0; n],
            filled: 0,
            cp_metric: 0.0,
            cp_over: 0,
            lo,
            hi,
            fft,
            hann,
            win_power,
            frame: Vec::with_capacity(NF),
            scratch,
            hist: VecDeque::new(),
            since_ref: 0,
            reference: None,
            floor: None,
            prev_bins: Vec::new(),
            hot: VecDeque::new(),
            levels: VecDeque::new(),
        }
    }

    pub fn sensitivity(&self) -> Sensitivity {
        self.sens
    }

    pub fn set_sensitivity(&mut self, s: Sensitivity) {
        self.sens = s;
        self.tune = s.tuning();
        self.cp_over = 0;
    }

    /// The carrier band changes (the learned reference starts again).
    pub fn set_bandwidth(&mut self, bw: Bandwidth) {
        if bw == self.bw {
            return;
        }
        self.bw = bw;
        let b = band(bw);
        if b != (self.lo, self.hi) {
            (self.lo, self.hi) = b;
            self.hist.clear();
            self.reference = None;
            self.floor = None;
            self.since_ref = 0;
            self.hot.clear();
        }
    }

    /// Take the stream's samples added since the last call.
    pub fn update(&mut self, buf: &Track<Complex64>) {
        if self.next < buf.base || self.next > buf.end() {
            self.next = buf.base.max(buf.end() - NF as i64);
        }
        while self.next < buf.end() {
            let m = self.next;
            self.cp_step(buf, m);
            if (m + 1).rem_euclid(NF as i64) == 0 && m + 1 - NF as i64 >= buf.base {
                self.frame_step(buf, m + 1 - NF as i64);
            }
            self.next += 1;
        }
    }

    fn cp_step(&mut self, buf: &Track<Complex64>, m: i64) {
        let z = *buf.at(m);
        // whitening: the prediction error of the noise's learned linear predictor
        let mut e = z;
        for (i, a) in self.lpc.iter().enumerate() {
            let back = m - 1 - i as i64;
            if buf.has(back) {
                e += a * buf.at(back);
            }
        }
        for l in 0..=LPC_ORDER {
            let back = m - l as i64;
            let zb = if buf.has(back) { *buf.at(back) } else { Complex64::default() };
            self.acf[l] += ACF_RATE * (z * zb.conj() - self.acf[l]);
        }
        let ei = m.rem_euclid(NF as i64) as usize;
        let eb = std::mem::replace(&mut self.ring_e[ei], e);
        let n = self.ring_q.len();
        let i = m.rem_euclid(n as i64) as usize;
        // each product at unit weight (a click or a loud stretch counts as one sample)
        let p = 0.5 * (e.norm_sqr() + eb.norm_sqr());
        let live = z.norm_sqr() > SILENCE && p > 0.0;
        self.ring_q[i] = if live { e * eb.conj() / p } else { Complex64::default() };
        self.ring_p[i] = if live { 1.0 } else { 0.0 };
        self.filled = (self.filled + 1).min(n);
        if m.rem_euclid(SYMLEN) == SYMLEN - 1 {
            self.cp_metric = if self.filled == n { self.cp_eval(m) } else { 0.0 };
            if self.cp_metric > self.tune.cp {
                self.cp_over = self.cp_over.saturating_add(1);
            } else {
                self.cp_over = 0;
            }
            self.lpc = levinson(&self.acf);
        }
    }

    fn cp_eval(&mut self, m: i64) -> f64 {
        let l = SYMLEN as usize;
        let w = CP as usize;
        let n = self.ring_q.len();
        let mut fold_q = vec![Complex64::default(); l];
        let mut total = 0.0;
        for k in 0..n as i64 {
            let mm = m - k;
            let i = mm.rem_euclid(n as i64) as usize;
            fold_q[mm.rem_euclid(SYMLEN) as usize] += self.ring_q[i];
            total += self.ring_p[i];
        }
        if total < 0.5 * n as f64 {
            return 0.0;
        }
        let mut acc: Complex64 = fold_q[..w].iter().sum();
        let mut mags = Vec::with_capacity(l);
        for s in 0..l {
            mags.push(acc.norm());
            acc += fold_q[(s + w) % l] - fold_q[s];
        }
        let max = mags.iter().cloned().fold(0.0, f64::max);
        mags.sort_by(f64::total_cmp);
        let med = mags[l / 2];
        ((max - med) / (total * w as f64 / l as f64)).max(0.0)
    }

    fn frame_step(&mut self, buf: &Track<Complex64>, a: i64) {
        buf.fill(a, a + NF as i64, &mut self.frame);
        let mean: f64 = self.frame.iter().map(|z| z.norm_sqr()).sum::<f64>() / NF as f64;
        let silent = mean < SILENCE;
        for (z, w) in self.frame.iter_mut().zip(&self.hann) {
            *z *= *w;
        }
        self.fft.process_with_scratch(&mut self.frame, &mut self.scratch);
        let pw: Vec<f64> = self.frame[self.lo..=self.hi].iter().map(|z| z.norm_sqr() / self.win_power).collect();
        let inband = 2.0 * pw.iter().sum::<f64>();
        // a dropout: far under the learned floor (not learned, never hot)
        let silent = silent || self.floor.is_some_and(|f| inband < f * DROPOUT);
        self.levels.push_back((!silent).then_some(inband));
        if self.levels.len() > LEVEL_FRAMES {
            self.levels.pop_front();
        }
        let judged = !silent && inband >= quiet();
        let hot = judged && self.judge(&pw);
        if !judged {
            self.prev_bins.clear();
        }
        self.hot.push_back(hot);
        while self.hot.len() > 24 {
            self.hot.pop_front();
        }
        if !silent {
            self.hist.push_back(pw.iter().map(|&v| v as f32).collect());
            if self.hist.len() > HIST_FRAMES {
                self.hist.pop_front();
            }
            self.since_ref += 1;
            if self.hist.len() >= MIN_HIST && (self.reference.is_none() || self.since_ref >= REF_EVERY) {
                self.since_ref = 0;
                self.relearn();
            }
        }
    }

    fn relearn(&mut self) {
        let nb = self.hi - self.lo + 1;
        let k = ((self.hist.len() - 1) as f64 * REF_PCT) as usize;
        let mut col: Vec<f32> = Vec::with_capacity(self.hist.len());
        let mut r: Vec<f64> = (0..nb)
            .map(|b| {
                col.clear();
                col.extend(self.hist.iter().map(|h| h[b]));
                *col.select_nth_unstable_by(k, f32::total_cmp).1 as f64
            })
            .collect();
        let mut sorted = r.clone();
        sorted.sort_by(f64::total_cmp);
        let least = (sorted[nb / 2] * REF_CLAMP).max(1e-30);
        r.iter_mut().for_each(|v| *v = v.max(least));
        self.floor = Some(2.0 * r.iter().sum::<f64>());
        self.reference = Some(r);
    }

    fn judge(&mut self, pw: &[f64]) -> bool {
        let Some(re) = &self.reference else {
            self.prev_bins.clear();
            return false;
        };
        let ratio: Vec<f64> = pw.iter().zip(re).map(|(p, n)| p / n).collect();
        let mut sorted = ratio.clone();
        sorted.sort_by(f64::total_cmp);
        let g = sorted[sorted.len() / 2].max(1e-30);
        let t = self.tune.bin_ratio * g;
        let bins: Vec<bool> = ratio.iter().map(|&r| r >= t).collect();
        // bins over the threshold here and, at the same bin or a neighbour (a voice's harmonics
        // drift a bin with its pitch), in the frame before
        let p = &self.prev_bins;
        let held = if p.len() == bins.len() {
            (0..bins.len())
                .filter(|&i| bins[i] && (p[i] || (i > 0 && p[i - 1]) || p.get(i + 1).copied().unwrap_or(false)))
                .count()
        } else {
            0
        };
        self.prev_bins = bins;
        10.0 * g.log10() >= self.tune.level_db || held >= self.tune.min_bins + pw.len() / 50
    }

    /// The reference is a closed squelch's near-silence.
    pub fn closed(&self) -> bool {
        self.floor.is_some_and(|f| f < quiet())
    }

    /// (sustain, window) of the energy detector now.
    fn rule(&self) -> (usize, usize) {
        if self.closed() {
            (self.tune.closed_sustain, self.tune.closed_window)
        } else {
            (self.tune.sustain, self.tune.window)
        }
    }

    fn hot_count(&self) -> usize {
        self.hot.iter().rev().take(self.rule().1).filter(|&&h| h).count()
    }

    pub fn ofdm_busy(&self) -> bool {
        self.cp_over >= CP_CONSECUTIVE
    }

    pub fn energy_busy(&self) -> bool {
        self.hot_count() >= self.rule().0
    }

    /// The channel is busy under the sensitivity.
    pub fn busy(&self) -> bool {
        self.ofdm_busy() || (self.sens != Sensitivity::Off && self.energy_busy())
    }

    pub fn view(&self) -> SenseView {
        let lv: Vec<f64> = self.levels.iter().flatten().copied().collect();
        let level_db = (!lv.is_empty()).then(|| 10.0 * (lv.iter().sum::<f64>() / lv.len() as f64).max(1e-14).log10());
        let floor_db = self.floor.map(|f| 10.0 * f.max(1e-14).log10());
        SenseView {
            level_db,
            floor_db,
            ofdm: self.cp_metric,
            ofdm_busy: self.ofdm_busy(),
            hot: self.hot_count(),
            energy_busy: self.energy_busy(),
            busy: self.busy(),
        }
    }
}
