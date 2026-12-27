//! The FM tables, all drawn from the protocol's 24-bit LCG ([`Lcg24`]): per record the channel
//! interleaver, the turbo interleaver and the marker cells (after a restart from -1 and a seed
//! mix of 43, the broadcast record after a seed mix of 77), the whitening sequence (seed mix 43)
//! and the per-cell phase scrambling (seed mix 43, or reseeded from the link key).

use std::f64::consts::PI;
use std::sync::{Arc, Mutex, OnceLock};

use num_complex::Complex64;
use vara_dsp::table_set::TableSet;
use vara_dsp::lcg24::{seeded_state, Lcg24};

use crate::level::{Bandwidth, Layout, Record, PILOT_PERIOD, RECORDS};

pub const TABLE_SEED: i64 = 43;
pub const BROADCAST_SEED: i64 = 77;
pub const WHITENING_LEN: usize = 150_000;
/// Rows of the phase table per bin (the longest frame's symbols).
pub const PHASE_ROWS: usize = 201;
/// Bins of the phase table.
pub const BINS: usize = 128;

/// One record's tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordTables {
    /// Channel interleaver: coded bit `chan[i]` goes out as the i-th bit on the air.
    pub chan: Vec<usize>,
    /// Turbo interleaver (encoder 2 reads info bit `turbo[i]`).
    pub turbo: Vec<usize>,
    /// Per carrier, per symbol after the first: a marker cell.
    pub markers: Vec<Vec<bool>>,
}

fn stream(seed: i64) -> Lcg24 {
    Lcg24::with_state(seeded_state(seed))
}

/// `floor(u * n)` for the next drawn value `u`.
fn draw(r: &mut Lcg24, n: u32) -> u32 {
    r.int_below(n as i64) as u32
}

fn permutation(r: &mut Lcg24, n: u32) -> Vec<usize> {
    let mut seen = vec![false; n as usize];
    let mut out = Vec::with_capacity(n as usize);
    while out.len() < n as usize {
        let v = draw(r, n) as usize;
        if !seen[v] {
            seen[v] = true;
            out.push(v);
        }
    }
    out
}

fn marker_cells(r: &mut Lcg24, l: &Layout) -> Vec<Vec<bool>> {
    let gap = if l.spf < 50 { 0 } else { 2 };
    let rows: Vec<Vec<u32>> = (0..l.nc)
        .map(|c| {
            let mut row: Vec<u32> = Vec::with_capacity(l.markers as usize);
            while row.len() < l.markers as usize {
                let v = if l.bps > 2 {
                    3 + (l.first + l.step * c) % 2 + PILOT_PERIOD as u32 * draw(r, (l.spf - 3) / PILOT_PERIOD as u32)
                } else {
                    3 + draw(r, l.spf - 2)
                };
                if row.iter().all(|&w| v.abs_diff(w) > gap) {
                    row.push(v);
                }
            }
            row
        })
        .collect();
    rows.iter()
        .map(|row| {
            let mut m = vec![false; (l.spf - 1) as usize];
            for &v in row {
                m[(v - 2) as usize] = true;
            }
            m
        })
        .collect()
}

fn build(bw: Bandwidth) -> Vec<RecordTables> {
    let mut r = stream(TABLE_SEED);
    bw.layouts()
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if i == Record::BROADCAST.index() {
                r = stream(BROADCAST_SEED);
            }
            let chan = permutation(&mut r, l.n());
            let turbo = permutation(&mut r, l.k);
            let markers = marker_cells(&mut r, l);
            RecordTables { chan, turbo, markers }
        })
        .collect()
}

/// The tables of every record of `bw` (built once).
pub fn tables(bw: Bandwidth) -> &'static [RecordTables] {
    static NARROW: OnceLock<Vec<RecordTables>> = OnceLock::new();
    static WIDE: OnceLock<Vec<RecordTables>> = OnceLock::new();
    let t = match bw {
        Bandwidth::Narrow => NARROW.get_or_init(|| build(bw)),
        Bandwidth::Wide => WIDE.get_or_init(|| build(bw)),
    };
    debug_assert_eq!(t.len(), RECORDS);
    t
}

/// Values over this count are stored in 3 bytes in the 2027 record data.
const WIDE_COUNT: u32 = 65_000;

/// The record tables of `bw` read from `data`: records stored 16 down to 0, each the channel
/// interleaver (n values), the turbo interleaver (k values), the marker positions (nc x markers)
/// and the marker rows (nc x (spf - 1) values 0/1); big-endian values of 2 bytes, 3 when the
/// count is over 65 000. A 2-byte check word (CRC-16/GENIBUS of all but the last three bytes)
/// ends the data.
pub fn parse_records(bw: Bandwidth, data: &[u8]) -> Result<Vec<RecordTables>, String> {
    let mut pos = 0usize;
    let mut rd = |count: usize, width: usize| -> Result<Vec<usize>, String> {
        let end = pos + count * width;
        let b = data.get(pos..end).ok_or_else(|| format!("record data ends at {} of {end} bytes", data.len()))?;
        pos = end;
        Ok(b.chunks_exact(width).map(|c| c.iter().fold(0usize, |a, &x| (a << 8) | x as usize)).collect())
    };
    let layouts = bw.layouts();
    let mut out: Vec<Option<RecordTables>> = vec![None; layouts.len()];
    for i in (0..layouts.len()).rev() {
        let l = &layouts[i];
        let width = |n: u32| if n > WIDE_COUNT { 3 } else { 2 };
        let chan = rd(l.n() as usize, width(l.n()))?;
        let turbo = rd(l.k as usize, width(l.k))?;
        rd((l.nc * l.markers) as usize, 2)?;
        let rows = rd((l.nc * (l.spf - 1)) as usize, 2)?;
        let markers = rows.chunks((l.spf - 1) as usize).map(|r| r.iter().map(|&v| v != 0).collect()).collect();
        out[i] = Some(RecordTables { chan, turbo, markers });
    }
    if pos + 2 != data.len() {
        return Err(format!("record data: the records end at {pos}, the data at {} (want 2 more)", data.len()));
    }
    Ok(out.into_iter().map(|r| r.unwrap()).collect())
}

/// The 2027 record data of `bw`, unpacked from its base64 text.
pub fn y2027_record_data(bw: Bandwidth) -> &'static [u8] {
    static N: OnceLock<Vec<u8>> = OnceLock::new();
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    let (cell, packed): (&OnceLock<Vec<u8>>, &str) = match bw {
        Bandwidth::Narrow => (&N, include_str!("../data/y2027/records_narrow.deflate.b64")),
        Bandwidth::Wide => (&W, include_str!("../data/y2027/records_wide.deflate.b64")),
    };
    cell.get_or_init(|| vara_dsp::table_set::unpack_text(packed).expect("2027 record data"))
}

/// The tables of every record of `bw` in table set `set` (built or read once).
pub fn tables_in(bw: Bandwidth, set: TableSet) -> &'static [RecordTables] {
    if set == TableSet::Pre2027 {
        return tables(bw);
    }
    static NARROW: OnceLock<Vec<RecordTables>> = OnceLock::new();
    static WIDE: OnceLock<Vec<RecordTables>> = OnceLock::new();
    let cell = match bw {
        Bandwidth::Narrow => &NARROW,
        Bandwidth::Wide => &WIDE,
    };
    cell.get_or_init(|| parse_records(bw, y2027_record_data(bw)).expect("2027 record data"))
}

/// One record's tables in table set `set`.
pub fn record_tables_in(bw: Bandwidth, r: Record, set: TableSet) -> &'static RecordTables {
    &tables_in(bw, set)[r.index()]
}

pub fn record_tables(bw: Bandwidth, r: Record) -> &'static RecordTables {
    &tables(bw)[r.index()]
}

/// The whitening bits XORed onto a frame's info bits.
pub fn whitening() -> &'static [u8] {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    W.get_or_init(|| {
        let mut r = stream(TABLE_SEED);
        (0..WHITENING_LEN).map(|_| r.int_below(2) as u8).collect()
    })
}

/// Build every table now (a session must not stall on its first frame).
pub fn warm() {
    tables(Bandwidth::Narrow);
    tables(Bandwidth::Wide);
    whitening();
}

/// Phase steps (0-32, of pi/15) per bin and symbol: the table stream for `None`, the link
/// key's reseeded stream otherwise.
pub fn phase_steps(key: Option<u32>) -> Vec<[u8; PHASE_ROWS]> {
    let mut r = match key {
        None => stream(TABLE_SEED),
        Some(k) => {
            let mut r = Lcg24::new();
            r.reseed(k as i64);
            r
        }
    };
    (0..BINS).map(|_| std::array::from_fn(|_| r.int_below(33) as u8)).collect()
}

/// Per bin and symbol, the unit phasor a cell is multiplied by on the air.
pub type Phasors = Vec<[Complex64; PHASE_ROWS]>;

/// The phasors of a link key (`None`: unkeyed records), cached for the last few keys.
pub fn phasors(key: Option<u32>) -> Arc<Phasors> {
    static CACHE: Mutex<Vec<(Option<u32>, Arc<Phasors>)>> = Mutex::new(Vec::new());
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = c.iter().find(|(k, _)| *k == key) {
        return p.clone();
    }
    let p: Arc<Phasors> = Arc::new(
        phase_steps(key)
            .iter()
            .map(|row| row.map(|d| Complex64::from_polar(1.0, PI * d as f64 / 15.0)))
            .collect(),
    );
    if c.len() >= 8 {
        c.remove(0);
    }
    c.push((key, p.clone()));
    p
}

/// The key a record is scrambled with.
pub const fn record_key(r: Record, key: u32) -> Option<u32> {
    if r.keyed() { Some(key) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_2027() {
        for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
            let b = y2027_record_data(bw);
            let n = b.len();
            assert_eq!(vara_dsp::fec::crc16_genibus(&b[..n - 3]), u16::from_be_bytes([b[n - 2], b[n - 1]]));
            let (old, new) = (tables(bw), tables_in(bw, TableSet::Y2027));
            for (i, (o, t)) in old.iter().zip(new).enumerate() {
                let l = bw.layouts()[i];
                assert_eq!((t.chan.len(), t.turbo.len(), t.markers.len()), (l.n() as usize, l.k as usize, l.nc as usize));
                for il in [&t.chan, &t.turbo] {
                    let mut s = il.clone();
                    s.sort();
                    assert!(s.iter().enumerate().all(|(i, &v)| i == v), "{bw:?} record {i}: not a permutation");
                }
                for row in &t.markers {
                    assert_eq!(row.iter().filter(|&&m| m).count(), l.markers as usize);
                }
                assert_ne!(o.chan, t.chan, "{bw:?} record {i}");
            }
        }
    }

    #[test]
    fn shapes() {
        for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
            for (i, t) in tables(bw).iter().enumerate() {
                let l = bw.layouts()[i];
                assert_eq!(t.chan.len(), l.n() as usize);
                assert_eq!(t.turbo.len(), l.k as usize);
                assert_eq!(t.markers.len(), l.nc as usize);
                for row in &t.markers {
                    assert_eq!(row.iter().filter(|&&m| m).count(), l.markers as usize);
                }
            }
        }
    }
}
