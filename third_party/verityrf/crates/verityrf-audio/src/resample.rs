//! Sample-rate conversion between any two rates, a piece at a time: a Kaiser-windowed sinc
//! interpolator, zero-phase (output sample k is the input at time k / rate_out), its kernel
//! tabulated as a bank of filters at evenly spaced fractional positions (single precision);
//! an output sample is the two neighbouring filters' outputs interpolated linearly. Positions are exact rationals, so a long
//! stream does not drift; [`Resampler::set_rates`] takes rates that are not whole numbers
//! (a device's measured rate), positions then counted from the last change.

/// Zero crossings of the sinc on each side of the centre.
const ZEROS: usize = 16;
/// Kernel table points per zero crossing.
const RES: usize = 512;
/// Bank filters per kernel zero crossing (the bank's fractional positions per input sample are
/// this over the kernel's stretch, at least `MIN_PHASES`).
const PHASE_RES: f64 = 256.0;
const MIN_PHASES: usize = 16;
/// Kaiser window parameter (stop band near -80 dB).
const BETA: f64 = 8.0;
/// The pass band's upper edge, Hz, when both rates allow it (VARA HF signals end below 3 kHz,
/// the VARA FM wide mode's below 6 kHz).
pub const CUTOFF: f64 = 5000.0;

/// The zeroth-order modified Bessel function of the first kind.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// Rate conversion from `rate_in` to `rate_out`.
pub struct Resampler {
    rate_in: u64,
    rate_out: u64,
    /// Input samples per kernel zero crossing (rate_in / (2 cutoff)).
    stretch: f64,
    /// Kernel half-width in input samples.
    half: i64,
    /// Kernel gain (2 cutoff / rate_in).
    gain: f64,
    /// The kernel at `RES` points per zero crossing, 0..=ZEROS.
    table: Vec<f64>,
    /// Fractional positions per input sample in `bank`, and taps per filter (2 half).
    phases: usize,
    taps: usize,
    /// `phases + 1` filters of `taps` taps (gain included): filter p for an output at input
    /// position i + p / phases weighs inputs i - half + 1 ..= i + half.
    bank: Vec<f32>,
    /// Input held, from absolute input index `base`.
    buf: Vec<f32>,
    base: i64,
    /// Input samples received.
    n_in: i64,
    /// The next output sample's index.
    k: u64,
    /// Set by `set_rates`: input samples per output sample, and output `k0` at input position
    /// `pos0`.
    step: Option<f64>,
    k0: u64,
    pos0: f64,
    /// The input rate now, S/s.
    rin: f64,
}

impl Resampler {
    pub fn new(rate_in: u32, rate_out: u32) -> Resampler {
        Resampler::with_cutoff(rate_in, rate_out, CUTOFF.min(0.45 * rate_in.min(rate_out) as f64))
    }

    /// Rate conversion with the pass band's upper edge (the kernel's half-amplitude point) at
    /// `cutoff` Hz, at most half the lower rate.
    pub fn with_cutoff(rate_in: u32, rate_out: u32, cutoff: f64) -> Resampler {
        assert!(rate_in > 0 && rate_out > 0, "sample rates must be positive");
        let cutoff = cutoff.min(0.5 * rate_in.min(rate_out) as f64);
        let stretch = rate_in as f64 / (2.0 * cutoff);
        let half = (ZEROS as f64 * stretch).ceil() as i64;
        let i0b = bessel_i0(BETA);
        let table = (0..=ZEROS * RES + 1)
            .map(|i| {
                let u = i as f64 / RES as f64;
                if u >= ZEROS as f64 {
                    return 0.0;
                }
                let sinc = if i == 0 { 1.0 } else { (std::f64::consts::PI * u).sin() / (std::f64::consts::PI * u) };
                let r = u / ZEROS as f64;
                sinc * bessel_i0(BETA * (1.0 - r * r).max(0.0).sqrt()) / i0b
            })
            .collect();
        let phases = ((PHASE_RES / stretch).ceil() as usize).max(MIN_PHASES);
        let taps = 2 * half as usize;
        let mut r = Resampler { rate_in: rate_in as u64, rate_out: rate_out as u64, stretch, half, gain: 1.0 / stretch, table,
                                phases, taps, bank: Vec::with_capacity((phases + 1) * taps), buf: Vec::new(), base: 0,
                                n_in: 0, k: 0, step: None, k0: 0, pos0: 0.0, rin: rate_in as f64 };
        for p in 0..=phases {
            let frac = p as f64 / phases as f64;
            for t in 0..taps {
                let w = r.kernel(t as f64 - half as f64 + 1.0 - frac) * r.gain;
                r.bank.push(w as f32);
            }
        }
        r
    }

    /// The kernel at `d` input samples from the centre.
    fn kernel(&self, d: f64) -> f64 {
        let u = d.abs() / self.stretch * RES as f64;
        let i = u as usize;
        if i >= ZEROS * RES {
            return 0.0;
        }
        let f = u - i as f64;
        self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// The input position of output `k`: its whole part and fraction.
    fn position(&self, k: u64) -> (i64, f64) {
        match self.step {
            None => {
                let num = k as u128 * self.rate_in as u128;
                let ip = (num / self.rate_out as u128) as i64;
                (ip, (num % self.rate_out as u128) as f64 / self.rate_out as f64)
            }
            Some(step) => {
                let p = self.pos0 + (k - self.k0) as f64 * step;
                let ip = p.floor();
                (ip as i64, p - ip)
            }
        }
    }

    /// The output sample `k` (all of its input is in, or past the end).
    fn output(&self, k: u64) -> f64 {
        let (ip, frac) = self.position(k);
        let pf = frac * self.phases as f64;
        let p = (pf as usize).min(self.phases - 1);
        let a = (pf - p as f64) as f32;
        let n = self.taps;
        let (f0, f1) = (&self.bank[p * n..(p + 1) * n], &self.bank[(p + 1) * n..(p + 2) * n]);
        let lo = ip - self.half + 1;
        let (mut s0, mut s1) = (0f32, 0f32);
        if lo >= self.base && lo - self.base + n as i64 <= self.buf.len() as i64 {
            let x = &self.buf[(lo - self.base) as usize..][..n];
            for ((&v, &w0), &w1) in x.iter().zip(f0).zip(f1) {
                s0 += v * w0;
                s1 += v * w1;
            }
        } else {
            for t in 0..n {
                let j = lo + t as i64;
                if j < self.base || j - self.base >= self.buf.len() as i64 {
                    continue;
                }
                let v = self.buf[(j - self.base) as usize];
                s0 += v * f0[t];
                s1 += v * f1[t];
            }
        }
        (s0 + a * (s1 - s0)) as f64
    }

    /// Take the input as `rate_in` S/s and make the output at `rate_out` S/s from the next
    /// output sample on (the kernel stays the one made for the rates given at the start, so
    /// these stay near them). The output continues where it was: a change moves no sample.
    pub fn set_rates(&mut self, rate_in: f64, rate_out: f64) {
        assert!(rate_in > 0.0 && rate_out > 0.0, "sample rates must be positive");
        let (ip, frac) = self.position(self.k);
        self.pos0 = ip as f64 + frac;
        self.k0 = self.k;
        self.step = Some(rate_in / rate_out);
        self.rin = rate_in;
    }

    /// Input samples per second of output (the input rate over the output rate).
    pub fn ratio(&self) -> f64 {
        self.step.unwrap_or(self.rate_in as f64 / self.rate_out as f64)
    }

    /// How far the output trails the input, s: an output sample is made once the input reaches
    /// this far past it.
    pub fn delay(&self) -> f64 {
        self.half as f64 / self.rin
    }

    /// The input position (integer part) of output `k`.
    fn centre(&self, k: u64) -> i64 {
        self.position(k).0
    }

    /// Take the next input samples: the output samples they complete.
    pub fn process(&mut self, x: &[f64]) -> Vec<f64> {
        self.buf.extend(x.iter().map(|&v| v as f32));
        self.n_in += x.len() as i64;
        let mut out = Vec::with_capacity((x.len() as f64 / self.ratio()) as usize + 2);
        while self.centre(self.k) + self.half < self.n_in {
            out.push(self.output(self.k));
            self.k += 1;
        }
        self.trim();
        out
    }

    /// The end of the input: the remaining output samples (the input followed by silence), up
    /// to the input's length at the output rate.
    pub fn flush(&mut self) -> Vec<f64> {
        let mut out = Vec::new();
        while self.flush_more() {
            out.push(self.output(self.k));
            self.k += 1;
        }
        self.buf.clear();
        self.base = self.n_in;
        out
    }

    /// Whether output `k` is still within the input (for `flush`).
    fn flush_more(&self) -> bool {
        match self.step {
            None => self.k < (self.n_in as u128 * self.rate_out as u128).div_ceil(self.rate_in as u128) as u64,
            Some(_) => {
                let (ip, frac) = self.position(self.k);
                (ip as f64 + frac) < self.n_in as f64
            }
        }
    }

    fn trim(&mut self) {
        let keep_from = self.centre(self.k) - self.half;
        if keep_from > self.base + 4096 {
            let drop = (keep_from - self.base) as usize;
            self.buf.drain(..drop);
            self.base += drop as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, f: f64, secs: f64) -> Vec<f64> {
        (0..(rate as f64 * secs) as usize).map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin() * 0.5).collect()
    }

    /// Error of `y` (at `rate`) against the ideal tone, dB below it, away from the ends.
    fn error_db(y: &[f64], rate: u32, f: f64) -> f64 {
        let ideal = tone(rate, f, y.len() as f64 / rate as f64 + 1.0);
        let skip = rate as usize / 10;
        let (mut e, mut s) = (0.0, 0.0);
        for i in skip..y.len() - skip {
            e += (y[i] - ideal[i]).powi(2);
            s += ideal[i].powi(2);
        }
        10.0 * (s / e).log10()
    }

    #[test]
    fn tones_through_any_ratio() {
        for &(rin, rout) in &[(44100, 12000), (8000, 12000), (11025, 12000), (96000, 12000), (12000, 48000), (22050, 12000), (16000, 12000)] {
            let x = tone(rin, 1500.0, 2.0);
            let mut r = Resampler::new(rin, rout);
            // in uneven pieces
            let mut y = Vec::new();
            for c in x.chunks(977) {
                y.extend(r.process(c));
            }
            y.extend(r.flush());
            assert_eq!(y.len(), (x.len() as u64 * rout as u64).div_ceil(rin as u64) as usize, "{rin}->{rout} length");
            let db = error_db(&y, rout, 1500.0);
            assert!(db > 70.0, "{rin}->{rout}: {db:.1} dB");
        }
    }

    #[test]
    fn rates_set_on_the_way() {
        // a tone sampled at 7801.5 S/s, read as that rate: the tone at 48 kHz
        let rin = 7801.5;
        let x: Vec<f64> = (0..(2.0 * rin) as usize).map(|i| 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / rin).sin()).collect();
        let mut r = Resampler::with_cutoff(7825, 48000, 3700.0);
        r.set_rates(rin, 48000.0);
        let mut y = Vec::new();
        for c in x.chunks(331) {
            y.extend(r.process(c));
        }
        y.extend(r.flush());
        assert!((y.len() as f64 - x.len() as f64 * 48000.0 / rin).abs() <= 1.0, "{} samples", y.len());
        let db = error_db(&y, 48000, 1000.0);
        assert!(db > 60.0, "{db:.1} dB");
        // the rate moved a little at a time while a tone plays: the output stays the tone, its
        // phase continuous (no step larger than the tone's own)
        let x = tone(8000, 500.0, 3.0);
        let mut r = Resampler::new(8000, 48000);
        let mut y = Vec::new();
        for (i, c) in x.chunks(80).enumerate() {
            r.set_rates(8000.0 * (1.0 + 2e-5 * i as f64), 48000.0);
            y.extend(r.process(c));
        }
        let max_step = y[4800..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
        let tone_step = 0.5 * 2.0 * std::f64::consts::PI * 500.0 / 48000.0;
        assert!(max_step < tone_step * 1.05, "step {max_step} > {tone_step}");
        assert!((r.ratio() - 8000.0 * (1.0 + 2e-5 * 299.0) / 48000.0).abs() < 1e-12);
    }

    #[test]
    fn stop_band() {
        // 7 kHz at 44.1 kHz is out of the 12 kHz output's band: it must be gone
        let x = tone(44100, 7000.0, 1.0);
        let mut r = Resampler::new(44100, 12000);
        let mut y = r.process(&x);
        y.extend(r.flush());
        let p: f64 = y[1200..y.len() - 1200].iter().map(|v| v * v).sum::<f64>() / (y.len() - 2400) as f64;
        assert!(10.0 * (p / 0.125).log10() < -60.0, "leak {:.1} dB", 10.0 * (p / 0.125).log10());
    }
}
