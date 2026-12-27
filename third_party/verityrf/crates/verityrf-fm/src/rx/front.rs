//! 48 kHz real audio to the 6 kHz complex stream: a 481-tap Kaiser low-pass (3 kHz, beta
//! 6.76) shifted up to pass 0-6 kHz as positive frequencies, evaluated at every 8th sample.
//! Output `m` is centred on input sample `8 m`.

use std::f64::consts::PI;

use num_complex::Complex64;

use super::DEC;
use crate::level::FS;

pub const TAPS: usize = 481;
const MID: i64 = (TAPS as i64 - 1) / 2;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > 1e-17 * sum {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

/// A unit-DC-gain Kaiser-windowed sinc low-pass.
pub fn kaiser_lowpass(n: usize, cutoff: f64, fs: f64, beta: f64) -> Vec<f64> {
    let fc = cutoff / (fs / 2.0);
    let mid = (n - 1) as f64 / 2.0;
    let h: Vec<f64> = (0..n)
        .map(|i| {
            let m = i as f64 - mid;
            let sinc = if m == 0.0 { 1.0 } else { (PI * fc * m).sin() / (PI * fc * m) };
            let r = 2.0 * i as f64 / (n - 1) as f64 - 1.0;
            fc * sinc * bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel_i0(beta)
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.iter().map(|v| v / s).collect()
}

pub struct FrontEnd {
    taps: Vec<Complex64>,
    /// Input samples from index `base`.
    x: Vec<f64>,
    base: i64,
    next: i64,
}

impl Default for FrontEnd {
    fn default() -> Self {
        Self::new()
    }
}

impl FrontEnd {
    pub fn new() -> Self {
        let lp = kaiser_lowpass(TAPS, 3000.0, FS, 6.76);
        let taps = lp
            .iter()
            .enumerate()
            .map(|(i, &v)| v * Complex64::from_polar(1.0, 2.0 * PI * 3000.0 * (i as f64 - MID as f64) / FS))
            .collect();
        Self { taps, x: Vec::new(), base: 0, next: 0 }
    }

    /// Feed audio; returns the first output index and the outputs now complete.
    pub fn process(&mut self, x: &[f64]) -> (i64, Vec<Complex64>) {
        self.x.extend_from_slice(x);
        let end = self.base + self.x.len() as i64;
        let m0 = self.next;
        let hi = (end - 1 - MID).div_euclid(DEC);
        let base = self.base;
        let out: Vec<Complex64> = (m0..=hi)
            .map(|m| {
                let c = DEC * m + MID;
                let mut acc = Complex64::default();
                for (i, &h) in self.taps.iter().enumerate() {
                    let n = c - i as i64;
                    if n >= base {
                        acc += h * self.x[(n - base) as usize];
                    }
                }
                acc
            })
            .collect();
        self.next = m0 + out.len() as i64;
        // keep what the next output still needs
        let need = (DEC * self.next + MID - TAPS as i64 + 1).max(self.base);
        let drop = (need - self.base) as usize;
        if drop > 0 {
            self.x.drain(..drop.min(self.x.len()));
            self.base += drop as i64;
        }
        (m0, out)
    }
}
