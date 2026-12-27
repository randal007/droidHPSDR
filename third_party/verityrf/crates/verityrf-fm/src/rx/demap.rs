//! Soft demapping (max-log LLRs, positive for bit 0) and the per-carrier equaliser of the QAM
//! records.

use std::sync::{Arc, Mutex};

use num_complex::Complex64;

/// Points compared per bit for the large constellations.
const CAND: usize = 4;

/// Max-log demapper of a large constellation: per point and bit, the nearest points with
/// the other bit value.
pub struct Demapper {
    cst: Vec<Complex64>,
    bps: u32,
    cand: Vec<[u8; CAND]>,
}

impl Demapper {
    fn new(cst: &[Complex64]) -> Self {
        let bps = cst.len().trailing_zeros();
        let mut cand = Vec::with_capacity(cst.len() * bps as usize);
        for h in 0..cst.len() {
            for b in 0..bps {
                let sh = bps - 1 - b;
                let mut c: Vec<usize> = (0..cst.len()).filter(|&j| ((j ^ h) >> sh) & 1 == 1).collect();
                c.sort_by(|&x, &y| (cst[x] - cst[h]).norm_sqr().total_cmp(&(cst[y] - cst[h]).norm_sqr()));
                cand.push(std::array::from_fn(|i| c[i.min(c.len() - 1)] as u8));
            }
        }
        Self { cst: cst.to_vec(), bps, cand }
    }

    /// The nearest point and its squared distance.
    pub fn nearest(&self, z: Complex64) -> (usize, f64) {
        let mut best = (0, f64::INFINITY);
        for (i, &c) in self.cst.iter().enumerate() {
            let d = (z - c).norm_sqr();
            if d < best.1 {
                best = (i, d);
            }
        }
        best
    }

    pub fn soft_bits(&self, z: &[Complex64], nvar: f64, w: Option<&[f64]>, out: &mut Vec<f64>) {
        let bps = self.bps as usize;
        for (i, &zi) in z.iter().enumerate() {
            let (h, dh) = self.nearest(zi);
            let s = w.map_or(1.0, |w| w[i]) / nvar;
            for (b, cand) in self.cand[h * bps..(h + 1) * bps].iter().enumerate() {
                let dalt = cand.iter().map(|&j| (zi - self.cst[j as usize]).norm_sqr()).fold(f64::INFINITY, f64::min);
                let v = (dalt - dh) * s;
                out.push(if (h >> (bps - 1 - b)) & 1 == 0 { v } else { -v });
            }
        }
    }
}

/// The demapper of `cst` (cached).
pub fn demapper(cst: &[Complex64]) -> Arc<Demapper> {
    static CACHE: Mutex<Vec<Arc<Demapper>>> = Mutex::new(Vec::new());
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = c.iter().find(|d| d.cst == cst) {
        return d.clone();
    }
    let d = Arc::new(Demapper::new(cst));
    c.push(d.clone());
    d
}

/// LLRs of `z` against `cst` with noise variance `nvar`.
pub fn soft_bits(z: &[Complex64], cst: &[Complex64], nvar: f64, out: &mut Vec<f64>) {
    if cst.len() > 2 * CAND {
        return demapper(cst).soft_bits(z, nvar, None, out);
    }
    let bps = cst.len().trailing_zeros();
    let mut d = vec![0.0; cst.len()];
    for &zi in z {
        for (dv, &c) in d.iter_mut().zip(cst) {
            *dv = -(zi - c).norm_sqr() / nvar;
        }
        for k in 0..bps {
            let sh = bps - 1 - k;
            let (mut m0, mut m1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (idx, &v) in d.iter().enumerate() {
                if (idx >> sh) & 1 == 0 {
                    m0 = m0.max(v);
                } else {
                    m1 = m1.max(v);
                }
            }
            out.push(m0 - m1);
        }
    }
}

/// Zero-forcing equaliser over a carrier's known cells, linear in time between them;
/// demaps with each cell weighted by its channel power.
#[derive(Default)]
pub struct Equaliser {
    zs: Vec<Complex64>,
    ws: Vec<f64>,
}

impl Equaliser {
    /// Received `y` at symbol `x`, the carrier's known cells at symbols `xs` with values `ys`.
    pub fn push(&mut self, y: Complex64, x: f64, xs: &[usize], ys: &[Complex64]) {
        let h = interp(x, xs, ys);
        let z = y / h;
        self.zs.push(if z.re.is_finite() && z.im.is_finite() { z } else { Complex64::default() });
        self.ws.push(h.norm_sqr());
    }

    /// The equalised cells so far.
    pub fn cells(&self) -> &[Complex64] {
        &self.zs
    }

    /// Append the LLRs; returns the noise variance used.
    pub fn llrs(&self, cst: &[Complex64], floor: f64, llr: &mut Vec<f64>) -> f64 {
        let mw = self.ws.iter().sum::<f64>() / self.ws.len().max(1) as f64 + 1e-30;
        let wn: Vec<f64> = self.ws.iter().map(|w| w / mw).collect();
        let dm = demapper(cst);
        let err: f64 = self.zs.iter().zip(&wn).map(|(&z, &w)| w * dm.nearest(z).1).sum();
        let nvar = (err / self.zs.len().max(1) as f64).max(floor);
        dm.soft_bits(&self.zs, nvar, Some(&wn), llr);
        nvar
    }
}

fn interp(x: f64, xs: &[usize], ys: &[Complex64]) -> Complex64 {
    if xs.is_empty() {
        return Complex64::new(1.0, 0.0);
    }
    if x <= xs[0] as f64 {
        return ys[0];
    }
    if x >= xs[xs.len() - 1] as f64 {
        return ys[ys.len() - 1];
    }
    let i = xs.partition_point(|&v| (v as f64) <= x) - 1;
    let (x0, x1) = (xs[i] as f64, xs[i + 1] as f64);
    let f = (x - x0) / (x1 - x0);
    ys[i] * (1.0 - f) + ys[i + 1] * f
}
