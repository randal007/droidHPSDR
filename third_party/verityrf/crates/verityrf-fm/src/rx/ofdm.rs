//! OFDM frame search and decoding at 6 kHz.
//!
//! [`Stft`] keeps, every 4 samples, the 128-point spectrum and its unit-magnitude product with
//! the spectrum one symbol earlier. A record's [`OfdmEngine`] scores each position by the
//! coherent sum of those products over the frame's marker cells (turned by the known phase
//! scrambling) plus, for differential records, the fourth power over a sample of data cells;
//! peaks are frame starts. Decoding takes the frame's cells at the best of seven nearby timings,
//! removes the common rotation (differential) or the pilot-measured drift and channel (QAM), and
//! demaps to LLRs for the turbo decoder.

use std::sync::{Arc, OnceLock};

use num_complex::{Complex32, Complex64};
use rustfft::{Fft, FftPlanner};

use super::demap::{soft_bits, Equaliser};
use super::{argmax, median, plateau_mid, to48, unit, PeakHold, Track, Window, FS6, NF, SYMLEN};
use crate::codec;
use crate::level::{qam_pilot, Params, Record, PILOT_PERIOD};
use crate::qam::constellation;
use vara_dsp::table_set::TableSet;

use crate::tables::{record_tables_in, Phasors};

/// Search step (samples at 6 kHz).
pub const HOP: i64 = 4;
/// Search steps per symbol.
pub const SYM: i64 = SYMLEN / HOP;
/// A detection needs this fraction of the marker cells' full score.
pub const MARKER_FRACTION: f64 = 0.25;
/// Least summed score of a detection.
pub const SCORE_MIN: f64 = 20.0;
/// Frames whose marker coherence is under this are dropped unless their CRC is good.
pub const MIN_COHERENCE: f64 = 0.45;
/// A frame's end is its start plus its symbols, less this.
pub const CP_MID: i64 = 10;
const MAX_DATA_CELLS: usize = 600;
const REFINE: i64 = 3;
const SN_BW_HZ: f64 = 2500.0;
/// Added to the S/N of QAM records: their noise is measured on equalised cells, whose error
/// also holds the noise of the pilot-interpolated channel estimate, so on one channel they read
/// 4-6 dB (5.0 typical) under the DPSK records' marker-based S/N, the scale of the level
/// thresholds.
const QAM_SNR_DB: f64 = 5.0;
/// Least noise variance of a frame (bounds the S/N a clean channel reads at about 45 dB).
const NVAR_FLOOR: f64 = 1e-5;
/// Edges of a differential frame: a symbol step's phase quality (the fourth-power phasors of
/// its cells summed over the carriers, 1 = clean) under this fraction of the frame's median
/// is noise; measured only on frames whose median quality is at least `EDGE_CLEAN` and that
/// have at least `EDGE_ROWS` steps.
const EDGE_BAD: f64 = 0.5;
const EDGE_CLEAN: f64 = 0.6;
const EDGE_ROWS: usize = 8;

fn fft128() -> &'static Arc<dyn Fft<f64>> {
    static F: OnceLock<Arc<dyn Fft<f64>>> = OnceLock::new();
    F.get_or_init(|| FftPlanner::new().plan_fft_forward(NF))
}

/// Spectra every [`HOP`] samples and their symbol-to-symbol phase differences.
pub struct Stft {
    win: Window,
    spectra: Track<Vec<Complex32>>,
    pub diff: Track<Vec<Complex32>>,
    next: i64,
}

impl Stft {
    pub fn new(max_spf: usize) -> Self {
        Self {
            win: Window::new(NF),
            spectra: Track::new(2 * SYM as usize + 8),
            diff: Track::new(SYM as usize * max_spf + 64),
            next: 0,
        }
    }

    pub fn update(&mut self, buf: &Track<Complex64>) {
        let hi = (buf.end() - NF as i64).div_euclid(HOP);
        let j0 = self.next.max((buf.base + HOP - 1).div_euclid(HOP));
        for j in j0..=hi {
            let seg = self.win.at(buf, j * HOP, NF);
            let row: Vec<Complex32> = seg.iter().map(|z| Complex32::new(z.re as f32, z.im as f32)).collect();
            let d: Vec<Complex32> = if self.spectra.has(j - SYM) {
                row.iter()
                    .zip(self.spectra.at(j - SYM))
                    .map(|(&a, &b)| {
                        let p = a * b.conj();
                        p / (p.norm() + 1e-30)
                    })
                    .collect()
            } else {
                vec![Complex32::default(); NF]
            };
            self.spectra.append(j, [row]);
            self.diff.append(j, [d]);
        }
        self.next = self.next.max(hi + 1);
    }
}

#[derive(Clone, Copy)]
struct Cell {
    row: usize,
    carrier: usize,
    bin: usize,
    reference: Complex32,
}

/// A frame start found by the search.
#[derive(Clone, Copy, Debug)]
pub struct Detection {
    pub record: Record,
    pub t: i64,
    pub score: f64,
}

/// A decoded (or lost) frame.
#[derive(Clone, Debug, Default)]
pub struct FrameRx {
    pub record: Record,
    /// 0 or 1: the frame's place in its transmission.
    pub index: usize,
    /// Start and end, 6 kHz samples.
    pub t: i64,
    pub t_end: i64,
    pub ok: bool,
    /// A frame inferred from its partner, never decoded.
    pub missing: bool,
    pub bytes: Vec<u8>,
    pub esn0_db: f64,
    pub snr_db: f64,
    pub iterations: usize,
    pub coherence: f64,
    /// Equalised cells (for a constellation display).
    pub cells: Vec<Complex64>,
    /// Differential records: the time at the frame's start and at its end whose symbols carry
    /// no signal while the rest are clean (the transmission keyed late or released early), s;
    /// None: not measured (QAM, or no clean part to compare with).
    pub edges: Option<(f64, f64)>,
}

impl FrameRx {
    pub fn t_end48(&self) -> i64 {
        to48(self.t_end)
    }
}

/// Search and decoding of one record.
pub struct OfdmEngine {
    pub record: Record,
    pub p: Params,
    set: TableSet,
    markers_map: Vec<Vec<bool>>,
    phasors: Vec<Vec<Complex64>>,
    markers: Vec<Cell>,
    data: Vec<Cell>,
    /// Frame length, 6 kHz samples.
    pub span: i64,
    next: Option<i64>,
    hold: PeakHold,
}

impl OfdmEngine {
    pub fn new(p: Params, ph: &Phasors) -> Self {
        Self::with_set(p, ph, TableSet::Pre2027)
    }

    /// An engine for the records of table set `set`.
    pub fn with_set(p: Params, ph: &Phasors, set: TableSet) -> Self {
        let map = record_tables_in(p.bw, p.record, set).markers.clone();
        let bins: Vec<usize> = p.bins().collect();
        let rot: Vec<Vec<Complex64>> = (0..p.nsym()).map(|r| bins.iter().map(|&b| ph[b][r]).collect()).collect();
        let c32 = |z: Complex64| Complex32::new(z.re as f32, z.im as f32);
        let (mut markers, mut data) = (Vec::new(), Vec::new());
        for (c, &bin) in bins.iter().enumerate() {
            for r in 1..p.nsym() {
                let q = rot[r][c] * rot[r - 1][c].conj();
                if map[c][r] {
                    markers.push(Cell { row: r, carrier: c, bin, reference: c32(q) });
                } else if !p.is_qam() {
                    data.push(Cell { row: r, carrier: c, bin, reference: c32(q.powi(4)) });
                }
            }
        }
        if data.len() > MAX_DATA_CELLS {
            let n = data.len();
            data = (0..MAX_DATA_CELLS).map(|i| data[i * n / MAX_DATA_CELLS]).collect();
        }
        Self {
            record: p.record,
            p,
            set,
            markers_map: map,
            phasors: rot,
            markers,
            data,
            span: p.nsym() as i64 * SYMLEN,
            next: None,
            hold: PeakHold::new(SYM / 2, SYM * (p.nsym() as i64 - 2)),
        }
    }

    /// Search from hop `j` on.
    pub fn start_at(&mut self, j: i64) {
        self.next = Some(self.next.unwrap_or(j).max(j));
    }

    fn scores(&self, st: &Stft, j: i64) -> (f64, f64) {
        let mut a = Complex32::default();
        for m in &self.markers {
            a += st.diff.at(j + SYM * m.row as i64)[m.bin] * m.reference;
        }
        let mut b = Complex32::default();
        for d in &self.data {
            b += st.diff.at(j + SYM * d.row as i64)[d.bin].powi(4) * d.reference;
        }
        let marker = a.norm_sqr() as f64 / self.markers.len() as f64;
        let data = if self.data.is_empty() { 0.0 } else { b.norm_sqr() as f64 / self.data.len() as f64 };
        (marker, data)
    }

    /// Frame starts found in the spectra added since the last call.
    pub fn step(&mut self, st: &Stft) -> Vec<Detection> {
        let need = SYM * (self.p.nsym() as i64 - 1);
        let hi = st.diff.end() - 1 - need - 2 * REFINE;
        let lo = self.next.unwrap_or(st.diff.base).max(st.diff.base);
        let mut out = Vec::new();
        if hi < lo {
            return out;
        }
        let marker_min = (MARKER_FRACTION * self.markers.len() as f64).max(6.0);
        for j in lo..=hi {
            let (m, d) = self.scores(st, j);
            let s = m + d;
            let cand = (m >= marker_min && s >= SCORE_MIN).then_some(s);
            if let Some((j, score)) = self.hold.offer(j, cand) {
                out.push(Detection { record: self.record, t: j * HOP, score });
            }
        }
        self.next = Some(hi + 1);
        out
    }

    /// The scrambling-removed cells of `rows` symbols from `t` (per symbol, per carrier).
    fn cells(&self, buf: &Track<Complex64>, t: i64, rows: usize) -> Vec<Vec<Complex64>> {
        let fft = fft128();
        let seg = buf.get(t, t + rows as i64 * SYMLEN);
        let bins: Vec<usize> = self.p.bins().collect();
        let mut w = vec![Complex64::default(); NF];
        let mut scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
        seg.chunks(SYMLEN as usize)
            .enumerate()
            .map(|(r, ch)| {
                w.copy_from_slice(&ch[..NF]);
                fft.process_with_scratch(&mut w, &mut scratch);
                bins.iter().zip(&self.phasors[r]).map(|(&b, &p)| w[b] * p).collect()
            })
            .collect()
    }

    fn coherence(&self, c: &[Vec<Complex64>]) -> (f64, Complex64) {
        let s: Complex64 =
            self.markers.iter().map(|m| unit(c[m.row - 1][m.carrier].conj() * c[m.row][m.carrier])).sum();
        (s.norm() / self.markers.len() as f64, s)
    }

    /// The best coherence of a frame's first symbols near `t0` (None: not yet heard): for a
    /// differential record the fourth-power symbol steps of every cell of the first `rows`
    /// symbols; for a QAM record each carrier's first two pilots, `PILOT_PERIOD` symbols apart
    /// (one pair per carrier: the few marker cells of the first symbols read noise as coherent).
    pub fn early_coherence(&self, buf: &Track<Complex64>, t0: i64, rows: usize) -> Option<f64> {
        let qam = self.p.is_qam();
        let rows = if qam { PILOT_PERIOD + 2 } else { rows }.min(self.p.nsym());
        if t0 + rows as i64 * SYMLEN + REFINE > buf.end() || t0 - REFINE < buf.base {
            return None;
        }
        let pairs: Vec<(usize, usize, usize)> = if qam {
            self.p.bins().enumerate()
                .filter_map(|(k, bin)| {
                    let r0 = (0..rows).find(|&r| qam_pilot(bin, r + 2))?;
                    (r0 + PILOT_PERIOD < rows).then_some((r0, r0 + PILOT_PERIOD, k))
                })
                .collect()
        } else {
            (1..rows).flat_map(|r| (0..self.p.nc()).map(move |k| (r - 1, r, k))).collect()
        };
        (t0 - REFINE..=t0 + REFINE)
            .map(|t| {
                let c = self.cells(buf, t, rows);
                let s: Complex64 = pairs
                    .iter()
                    .map(|&(a, b, k)| {
                        let d = c[a][k].conj() * c[b][k];
                        unit(if qam { d } else { d.powi(4) })
                    })
                    .sum();
                s.norm() / pairs.len().max(1) as f64
            })
            .max_by(f64::total_cmp)
    }

    /// Decode the frame starting near `t0`.
    pub fn decode(&self, buf: &Track<Complex64>, t0: i64, index: usize) -> Option<FrameRx> {
        if t0 + self.span + REFINE > buf.end() || t0 - REFINE < buf.base {
            return None;
        }
        let cand: Vec<(Vec<Vec<Complex64>>, f64, Complex64)> = (t0 - REFINE..=t0 + REFINE)
            .map(|t| {
                let c = self.cells(buf, t, self.p.nsym());
                let (m, s) = self.coherence(&c);
                (c, m, s)
            })
            .collect();
        let vals: Vec<f64> = cand.iter().map(|x| x.1).collect();
        let i = plateau_mid(&vals, argmax(&vals), 0.02);
        let t = t0 - REFINE + i as i64;
        let (c, coh, s) = &cand[i];
        let (llr, esn0, cells) = if self.p.is_qam() { self.qam_llr(c) } else { self.dpsk_llr(c, *s) };
        let out = codec::decode_in(self.p.bw, self.record, &llr, self.set);
        let esn0_db = 10.0 * esn0.max(1e-6).log10();
        let nc = self.p.nc() as f64;
        Some(FrameRx {
            record: self.record,
            index,
            t,
            t_end: t - CP_MID + self.span,
            ok: out.ok,
            missing: false,
            bytes: out.bytes,
            esn0_db,
            snr_db: esn0_db + 10.0 * (nc * FS6 / NF as f64 / SN_BW_HZ).log10() + if self.p.is_qam() { QAM_SNR_DB } else { 0.0 },
            iterations: out.iterations,
            coherence: *coh,
            cells,
            edges: if self.p.is_qam() { None } else { edges(c) },
        })
    }

    fn dpsk_llr(&self, c: &[Vec<Complex64>], s: Complex64) -> (Vec<f64>, f64, Vec<Complex64>) {
        let nc = self.p.nc();
        let rot = unit(s.conj());
        let mut d: Vec<Vec<Complex64>> =
            (1..c.len()).map(|r| (0..nc).map(|b| c[r][b] * c[r - 1][b].conj() * rot).collect()).collect();
        let n: usize = d.iter().map(Vec::len).sum();
        let g = d.iter().flatten().map(|v| v.norm()).sum::<f64>() / n as f64 + 1e-30;
        d.iter_mut().flatten().for_each(|v| *v /= g);
        let mk: Vec<f64> = self.markers.iter().map(|m| {
            let v = d[m.row - 1][m.carrier];
            (v - v.norm()).norm_sqr()
        }).collect();
        let nvar = (mk.iter().sum::<f64>() / mk.len() as f64).max(NVAR_FLOOR);
        let cst = constellation(2);
        let mut llr = Vec::with_capacity(self.p.n());
        let mut shown = Vec::new();
        for b in 0..nc {
            let obs: Vec<Complex64> =
                (1..c.len()).filter(|&r| !self.markers_map[b][r]).map(|r| d[r - 1][b]).collect();
            soft_bits(&obs, cst, nvar, &mut llr);
            shown.extend(obs.iter().step_by(4).copied());
        }
        (llr, 2.0 / nvar, shown)
    }

    fn qam_llr(&self, c: &[Vec<Complex64>]) -> (Vec<f64>, f64, Vec<Complex64>) {
        let (nc, nsym) = (self.p.nc(), self.p.nsym());
        let bins: Vec<usize> = self.p.bins().collect();
        let known = |b: usize, r: usize| qam_pilot(bins[b], r + 2) || self.markers_map[b][r];
        let mut v = Complex64::default();
        for b in 0..nc {
            for r in 0..nsym.saturating_sub(PILOT_PERIOD) {
                if qam_pilot(bins[b], r + 2) {
                    v += c[r][b].conj() * c[r + PILOT_PERIOD][b];
                }
            }
        }
        let drift = v.arg() / PILOT_PERIOD as f64;
        let c: Vec<Vec<Complex64>> = c
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let k = Complex64::from_polar(1.0, -drift * r as f64);
                row.iter().map(|&z| z * k).collect()
            })
            .collect();
        let cst = constellation(self.p.layout.bps);
        let es = cst.iter().map(|z| z.norm_sqr()).sum::<f64>() / cst.len() as f64;
        let mut eq = Equaliser::default();
        for b in 0..nc {
            let ks: Vec<usize> = (0..nsym).filter(|&r| known(b, r)).collect();
            let hs: Vec<Complex64> = ks.iter().map(|&r| c[r][b]).collect();
            for r in (0..nsym).filter(|&r| !known(b, r)) {
                eq.push(c[r][b], r as f64, &ks, &hs);
            }
        }
        let mut llr = Vec::with_capacity(self.p.n());
        let nvar = eq.llrs(cst, NVAR_FLOOR, &mut llr);
        let shown = eq.cells().iter().step_by(4).copied().collect();
        (llr, es / nvar, shown)
    }
}

/// The time at the start and at the end of a differential frame (its cells per symbol, per
/// carrier) whose symbol steps are noise while the frame's middle is clean, s.
fn edges(c: &[Vec<Complex64>]) -> Option<(f64, f64)> {
    let q: Vec<f64> = (1..c.len())
        .map(|r| {
            let s: Complex64 = c[r].iter().zip(&c[r - 1]).map(|(&a, &b)| unit((a * b.conj()).powi(4))).sum();
            s.norm() / c[r].len().max(1) as f64
        })
        .collect();
    if q.len() < EDGE_ROWS {
        return None;
    }
    let m = median(&q);
    if m < EDGE_CLEAN {
        return None;
    }
    let bad = |v: &f64| *v < EDGE_BAD * m;
    let head = q.iter().take_while(|v| bad(v)).count().min(q.len() / 3);
    let tail = q.iter().rev().take_while(|v| bad(v)).count().min(q.len() / 3);
    let sym = SYMLEN as f64 / FS6;
    Some((head as f64 * sym, tail as f64 * sym))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells of `rows` clean differential symbols on 14 carriers, the last `cut` replaced by
    /// noise.
    fn frame(rows: usize, head: usize, cut: usize) -> Vec<Vec<Complex64>> {
        let mut x = 12345u64;
        let mut rnd = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        (0..rows)
            .map(|r| {
                (0..14)
                    .map(|_| {
                        if r < head || r >= rows - cut {
                            Complex64::from_polar(0.1 * rnd(), std::f64::consts::TAU * rnd())
                        } else {
                            Complex64::from_polar(1.0, std::f64::consts::FRAC_PI_2 * (rnd() * 4.0).floor())
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn edges_without_signal() {
        let sym = SYMLEN as f64 / FS6;
        assert_eq!(edges(&frame(18, 0, 0)), Some((0.0, 0.0)));
        // the last three symbols cut: their three steps are noise
        let (h, t) = edges(&frame(18, 0, 3)).unwrap();
        assert_eq!(h, 0.0);
        assert!((t - 3.0 * sym).abs() < 1e-9, "{t}");
        // the first symbol late: one step
        let (h, t) = edges(&frame(200, 1, 2)).unwrap();
        assert!((h - sym).abs() < 1e-9 && (t - 2.0 * sym).abs() < 1e-9, "{h} {t}");
        // too short, or no clean part
        assert_eq!(edges(&frame(6, 0, 1)), None);
        assert_eq!(edges(&frame(18, 0, 18)), None);
    }
}
