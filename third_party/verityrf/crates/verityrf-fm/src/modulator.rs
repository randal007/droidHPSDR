//! The FM OFDM transmitter: 1024-point symbols at 48 kHz with a 128-sample cyclic prefix,
//! 32-sample raised-cosine overlap between symbols; a transmission is random lead-in symbols
//! of the record's constellation, then each frame's symbols (differential QPSK with repeated
//! marker cells, or QAM with pilots and markers), every cell turned by the record's phase
//! scrambling.

use std::f64::consts::{PI, SQRT_2};
use std::sync::{Arc, OnceLock};

use num_complex::Complex64;
use rustfft::{Fft, FftPlanner};

use crate::codec;
use crate::control::data_lead_in;
use crate::level::{db_amp, qam_pilot, Bandwidth, Params, Record, NCP, NFFT};
use crate::qam::{constellation, take_bits};
use vara_dsp::table_set::TableSet;

use crate::tables::{phasors, record_key, record_tables_in, Phasors, BINS};

/// Samples of the overlap window.
pub const NWIN: usize = 32;
/// Samples per symbol.
pub const SYMBOL: usize = NFFT + NCP;
/// TUNE: a 1500 Hz tone (bin 32), 5.007 dB under the drive level.
pub const TUNE_BIN: usize = 32;
pub const TUNE_BACKOFF_DB: f64 = 5.007;
/// Lead-in symbols of a connect request.
pub const CONNECT_LEAD_IN: usize = data_lead_in(23);
/// Lead-in symbols of a broadcast frame.
pub const BROADCAST_LEAD_IN: usize = 9;

/// One symbol's cells, by FFT bin (0-127).
pub type Row = [Complex64; BINS];

/// The falling half of the overlap window.
pub fn fall(n: usize) -> Vec<f64> {
    (1..=n).map(|k| 0.5 * (1.0 + ((k as f64 - 0.5) * PI / n as f64).cos())).collect()
}

fn ifft() -> &'static Arc<dyn Fft<f64>> {
    static F: OnceLock<Arc<dyn Fft<f64>>> = OnceLock::new();
    F.get_or_init(|| FftPlanner::new().plan_fft_inverse(NFFT))
}

/// The audio of `rows`, each symbol scaled by `scale` (2 Re of the unnormalised inverse FFT).
pub fn synth(rows: &[Row], scale: f64) -> Vec<f64> {
    let fall = fall(NWIN);
    let fft = ifft();
    let mut out = Vec::with_capacity(rows.len() * SYMBOL);
    let mut prev_tail = [0.0; NWIN];
    let mut buf = vec![Complex64::default(); NFFT];
    let mut scratch = vec![Complex64::default(); fft.get_inplace_scratch_len()];
    for row in rows {
        buf.fill(Complex64::default());
        buf[..BINS].copy_from_slice(row);
        fft.process_with_scratch(&mut buf, &mut scratch);
        let start = out.len();
        out.extend(buf[NFFT - NCP..].iter().chain(&buf).map(|z| 2.0 * z.re * scale));
        for k in 0..NWIN {
            out[start + k] = fall[NWIN - 1 - k] * out[start + k] + fall[k] * prev_tail[k];
        }
        prev_tail.copy_from_slice(&out[start + NCP..start + NCP + NWIN]);
    }
    if let Some(tail) = out.len().checked_sub(NWIN) {
        for (v, f) in out[tail..].iter_mut().zip(&fall) {
            *v *= f;
        }
    }
    out
}

/// Visit every cell of a frame in carrier-major order: `put(carrier, bin, row, cell)`.
pub fn frame_cells(p: &Params, markers: &[Vec<bool>], coded: &[u8], mut put: impl FnMut(usize, usize, usize, Complex64)) {
    let cst = constellation(p.layout.bps);
    let one = Complex64::new(1.0, 0.0);
    let qam = p.is_qam();
    let bps = p.layout.bps;
    let mut pos = 0;
    for (c, b) in p.bins().enumerate() {
        let mut cell = one;
        for s in 2..=p.spf() {
            let marker = markers[c][s - 2];
            if qam {
                cell = if qam_pilot(b, s) {
                    one
                } else if marker {
                    if cell.norm() > 0.0 { cell / cell.norm() } else { one }
                } else {
                    cst[take_bits(coded, &mut pos, bps)]
                };
            } else if s > 2 {
                if marker {
                    cell /= cell.norm();
                } else {
                    cell *= cst[take_bits(coded, &mut pos, bps)];
                }
            }
            put(c, b, s - 2, cell);
        }
    }
    debug_assert_eq!(pos, p.n());
}

/// A frame's symbols from its coded bits.
pub fn frame_rows(p: &Params, markers: &[Vec<bool>], ph: &Phasors, coded: &[u8]) -> Vec<Row> {
    let mut rows = vec![[Complex64::default(); BINS]; p.nsym()];
    frame_cells(p, markers, coded, |_, b, r, cell| rows[r][b] = cell * ph[b][r].conj());
    rows
}

/// `n` lead-in symbols: random points of the record's constellation per carrier.
pub fn lead_rows(p: &Params, n: usize, rand: &mut dyn FnMut(u32) -> u32) -> Vec<Row> {
    let cst = constellation(p.layout.bps);
    let mut rows = vec![[Complex64::default(); BINS]; n];
    for b in p.bins() {
        for row in rows.iter_mut() {
            row[b] = cst[rand(cst.len() as u32) as usize];
        }
    }
    rows
}

/// One TUNE block: 1024 samples of the 1500 Hz tone.
pub fn tune_block(drive_db: f64) -> Vec<f64> {
    let a = SQRT_2 * db_amp(drive_db - TUNE_BACKOFF_DB);
    (0..NFFT).map(|n| a * (2.0 * PI * (TUNE_BIN * n) as f64 / NFFT as f64).cos()).collect()
}

/// The transmitter of one bandwidth.
#[derive(Clone, Copy, Debug)]
pub struct Modulator {
    pub bw: Bandwidth,
    /// The table set the records are interleaved and marked with.
    pub set: TableSet,
}

impl Modulator {
    pub fn new(bw: Bandwidth) -> Self {
        Self::with_set(bw, TableSet::Pre2027)
    }

    pub fn with_set(bw: Bandwidth, set: TableSet) -> Self {
        Self { bw, set }
    }

    /// The symbols of `frames` of record `r` under link key `key`.
    pub fn rows(&self, r: Record, key: u32, frames: &[&[u8]]) -> Vec<Row> {
        let p = self.bw.params(r);
        let ph = phasors(record_key(r, key));
        let t = record_tables_in(self.bw, r, self.set);
        frames.iter().flat_map(|f| frame_rows(&p, &t.markers, &ph, &codec::encode_in(self.bw, r, f, self.set))).collect()
    }

    /// The audio of one transmission: `lead` lead-in symbols, then `frames`, at `drive_db`.
    pub fn transmission(&self, r: Record, key: u32, frames: &[&[u8]], lead: usize, drive_db: f64,
                        rand: &mut dyn FnMut(u32) -> u32) -> Vec<f64> {
        let p = self.bw.params(r);
        let mut rows = lead_rows(&p, lead, rand);
        rows.extend(self.rows(r, key, frames));
        let g = p.gain(drive_db) / p.amp_norm as f64;
        let mut x = synth(&rows, g);
        x.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
        x
    }
}

/// Round to the 16-bit grid (what the sound card gets).
pub fn quantise(x: f64) -> f64 {
    (x.clamp(-1.0, 1.0) * 32767.0).round_ties_even() / 32767.0
}

pub fn to_i16(x: &[f64]) -> Vec<i16> {
    x.iter().map(|&v| (v * 32767.0).round_ties_even() as i16).collect()
}
