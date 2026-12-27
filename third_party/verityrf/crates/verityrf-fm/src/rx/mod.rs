//! The streaming FM receiver. 48 kHz audio is filtered to the 0-6 kHz band as a complex
//! signal and decimated to 6 kHz, where a 128-point FFT has the transmitter's carrier spacing
//! and bin numbers. On that stream run a control-frame detector per link side and a frame
//! search per expected record; detected frames are decoded and grouped into transmissions
//! (one frame, or two of the same record back to back). Channel sensing ([`sense`]) runs on
//! the same stream.

pub mod ctrl;
pub mod demap;
pub mod front;
pub mod ofdm;
pub mod receiver;
pub mod sense;

use num_complex::Complex64;
use rustfft::{Fft, FftPlanner};
use std::sync::Arc;

use crate::level::{NCP, NFFT};

/// The receiver's sample rate.
pub const FS6: f64 = 6000.0;
/// Decimation from 48 kHz.
pub const DEC: i64 = 8;
/// FFT length at 6 kHz.
pub const NF: usize = NFFT / DEC as usize;
/// Cyclic prefix at 6 kHz.
pub const CP: i64 = NCP as i64 / DEC;
/// Symbol length at 6 kHz.
pub const SYMLEN: i64 = NF as i64 + CP;

/// A 6 kHz sample index as a 48 kHz one.
pub const fn to48(m: i64) -> i64 {
    m * DEC
}

/// A window on an unbounded stream: values at absolute indices `base..end()`, keeping at
/// least the last `keep` (reads outside give the default value).
#[derive(Clone, Debug)]
pub struct Track<T> {
    pub base: i64,
    pub buf: Vec<T>,
    keep: usize,
}

impl<T: Clone + Default> Track<T> {
    pub fn new(keep: usize) -> Self {
        Self { base: 0, buf: Vec::new(), keep }
    }

    pub fn end(&self) -> i64 {
        self.base + self.buf.len() as i64
    }

    /// Append values starting at index `m0` (a gap restarts the window there).
    pub fn append(&mut self, m0: i64, v: impl IntoIterator<Item = T>) {
        if m0 != self.end() {
            self.base = m0;
            self.buf.clear();
        }
        self.buf.extend(v);
        if self.buf.len() > 2 * self.keep {
            let drop = self.buf.len() - self.keep;
            self.buf.drain(..drop);
            self.base += drop as i64;
        }
    }

    pub fn at(&self, i: i64) -> &T {
        &self.buf[(i - self.base) as usize]
    }

    pub fn has(&self, i: i64) -> bool {
        i >= self.base && i < self.end()
    }

    pub fn get(&self, a: i64, b: i64) -> Vec<T> {
        let mut v = Vec::new();
        self.fill(a, b, &mut v);
        v
    }

    pub fn fill(&self, a: i64, b: i64, out: &mut Vec<T>) {
        out.clear();
        out.extend((a..b.max(a)).map(|i| if self.has(i) { self.buf[(i - self.base) as usize].clone() } else { T::default() }));
    }
}

/// A forward FFT of `n` points over a stretch of a complex track.
pub struct Window {
    fft: Arc<dyn Fft<f64>>,
    buf: Vec<Complex64>,
    scratch: Vec<Complex64>,
}

impl Window {
    pub fn new(n: usize) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(n);
        let scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        Self { fft, buf: Vec::with_capacity(n), scratch }
    }

    pub fn at(&mut self, track: &Track<Complex64>, a: i64, len: usize) -> &[Complex64] {
        track.fill(a, a + len as i64, &mut self.buf);
        self.buf.resize(self.fft.len(), Complex64::default());
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        &self.buf
    }
}

pub fn unit(z: Complex64) -> Complex64 {
    z / (z.norm() + 1e-30)
}

pub fn argmax(v: &[f64]) -> usize {
    let mut b = 0;
    for (i, &x) in v.iter().enumerate() {
        if x > v[b] {
            b = i;
        }
    }
    b
}

pub fn median(v: &[f64]) -> f64 {
    let mut a = v.to_vec();
    a.sort_by(f64::total_cmp);
    let n = a.len();
    if n % 2 == 1 { a[n / 2] } else { 0.5 * (a[n / 2 - 1] + a[n / 2]) }
}

/// The middle of the plateau around the maximum `i` (values within `rel` of the peak's
/// height above the median).
pub fn plateau_mid(vals: &[f64], i: usize, rel: f64) -> usize {
    let tol = if vals.len() > 2 { rel * (vals[i] - median(vals)) } else { 0.0 };
    let (mut a, mut b) = (i, i);
    while a > 0 && vals[a - 1] >= vals[i] - tol {
        a -= 1;
    }
    while b + 1 < vals.len() && vals[b + 1] >= vals[i] - tol {
        b += 1;
    }
    (a + b) / 2
}

/// Peak picking along a stream: the best candidate is reported once the position has moved
/// `hold` past it, and nothing is taken within `dead` after a report.
pub struct PeakHold {
    hold: i64,
    dead: i64,
    best: Option<(i64, f64)>,
    block: i64,
}

impl PeakHold {
    pub fn new(hold: i64, dead: i64) -> Self {
        Self { hold, dead, best: None, block: i64::MIN / 2 }
    }

    /// Offer position `pos` with a metric (None: no candidate there); returns a reported peak.
    pub fn offer(&mut self, pos: i64, metric: Option<f64>) -> Option<(i64, f64)> {
        let out = self.best.take_if(|b| pos - b.0 > self.hold);
        if let (None, Some(m)) = (out, metric) {
            if pos >= self.block && self.best.is_none_or(|b| m > b.1) {
                self.best = Some((pos, m));
            }
        }
        if let Some(b) = out {
            self.block = b.0 + self.dead;
        }
        out
    }
}
