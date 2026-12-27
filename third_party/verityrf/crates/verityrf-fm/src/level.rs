//! The FM frame records: the connect request (0), data levels 1-13, the short and start
//! frames of a turn (14, 15) and the broadcast frame (16), each with its OFDM layout
//! (carriers, bits per cell, symbols per frame, marker cells, info bits) and its link
//! parameters (code rate, PAPR, amplitude norm, S/N threshold, decode allowance).

use std::fmt;

/// Records per bandwidth.
pub const RECORDS: usize = 17;
/// FFT length at 48 kHz.
pub const NFFT: usize = 1024;
/// Cyclic prefix at 48 kHz.
pub const NCP: usize = 128;
/// Sample rate of the audio.
pub const FS: f64 = 48_000.0;
/// Carrier spacing.
pub const BIN_HZ: f64 = FS / NFFT as f64;
/// Symbol length over FFT length.
pub const SYM_RATIO: f64 = (NFFT + NCP) as f64 / NFFT as f64;
/// Every QAM carrier has a pilot every `PILOT_PERIOD` symbols.
pub const PILOT_PERIOD: usize = 9;

/// FM narrow (up to 58 carriers, levels 1-11) or wide (up to 116 carriers, levels 1-13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bandwidth {
    Narrow,
    Wide,
}

impl Bandwidth {
    /// The data levels.
    pub const fn levels(self) -> usize {
        match self {
            Bandwidth::Narrow => 11,
            Bandwidth::Wide => 13,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Bandwidth::Narrow => "narrow",
            Bandwidth::Wide => "wide",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "narrow" | "n" | "nbfm" => Some(Bandwidth::Narrow),
            "wide" | "w" | "wbfm" => Some(Bandwidth::Wide),
            _ => None,
        }
    }

    pub fn params(self, r: Record) -> Params {
        let i = r.index();
        let (layout, extra) = match self {
            Bandwidth::Narrow => (NARROW_LAYOUT[i], NARROW_EXTRA[i]),
            Bandwidth::Wide => (WIDE_LAYOUT[i], WIDE_EXTRA[i]),
        };
        let wide_penalty_db = if self == Bandwidth::Wide && layout.nc == 116 { 1.7 } else { 0.0 };
        Params { bw: self, record: r, layout, rate: extra.0, papr_db: extra.1, amp_norm: extra.2,
                 snr_thr_db: extra.3, decode_allow: extra.4, wide_penalty_db }
    }

    pub fn layouts(self) -> &'static [Layout; RECORDS] {
        match self {
            Bandwidth::Narrow => &NARROW_LAYOUT,
            Bandwidth::Wide => &WIDE_LAYOUT,
        }
    }

    /// The audio passband in Hz the records of this bandwidth occupy.
    pub fn passband(self) -> (f64, f64) {
        let l = self.layouts();
        let lo = l.iter().map(|r| r.first).min().unwrap_or(0) as f64;
        let hi = l.iter().map(|r| r.first + r.step * (r.nc - 1)).max().unwrap_or(0) as f64;
        ((lo - 0.5) * BIN_HZ, (hi + 0.5) * BIN_HZ)
    }
}

/// A frame record: 0 connect request, 1-13 data levels, 14 short, 15 start, 16 broadcast.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Record(u8);

impl Record {
    pub const CONNECT: Record = Record(0);
    pub const SHORT: Record = Record(14);
    pub const START: Record = Record(15);
    pub const BROADCAST: Record = Record(16);
    pub const TOP: usize = 13;

    pub const fn new(i: usize) -> Option<Record> {
        if i < RECORDS { Some(Record(i as u8)) } else { None }
    }

    /// Data level `l` (1-13).
    pub const fn data(l: usize) -> Record {
        assert!(l >= 1 && l <= 13);
        Record(l as u8)
    }

    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The data level of a data record.
    pub const fn data_level(self) -> Option<usize> {
        if self.0 >= 1 && self.0 <= 13 { Some(self.0 as usize) } else { None }
    }

    /// The level this record stands for in a turn: its data level, 1 for short/start.
    pub const fn level(self) -> usize {
        match self.0 {
            1..=13 => self.0 as usize,
            _ => 1,
        }
    }

    pub const fn is_data(self) -> bool {
        self.0 >= 1 && self.0 <= 13
    }

    /// Records scrambled by the link key (all but connect and broadcast).
    pub const fn keyed(self) -> bool {
        self.0 != 0 && self.0 != 16
    }
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A record's OFDM layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Carriers.
    pub nc: u32,
    /// First carrier's FFT bin.
    pub first: u32,
    /// Bin step between carriers.
    pub step: u32,
    /// Bits per cell (2: differential QPSK; more: coherent QAM with pilots).
    pub bps: u32,
    /// Symbols per frame plus one (the reference symbol of differential coding).
    pub spf: u32,
    /// Marker cells per carrier.
    pub markers: u32,
    /// Info bits per frame (frame bytes times 8, CRC included).
    pub k: u32,
}

impl Layout {
    /// Coded bits per frame.
    pub const fn n(&self) -> u32 {
        if self.bps == 2 {
            self.nc * 2 * (self.spf - 2 - self.markers)
        } else {
            self.nc * self.bps * (self.spf - 1 - self.markers - ((self.spf - 3) / PILOT_PERIOD as u32 + 1))
        }
    }

    /// Entries of the record's marker table (marker rows, then per carrier a 0/1 row).
    pub const fn other_len(&self) -> u32 {
        self.nc * (self.markers + self.spf - 1)
    }
}

const fn lay(nc: u32, bps: u32, spf: u32, markers: u32, k: u32) -> Layout {
    let (first, step) = match nc {
        14 => (10, 4),
        29 => (10, 2),
        58 => (10, 1),
        _ => (6, 1),
    };
    Layout { nc, first, step, bps, spf, markers, k }
}

static NARROW_LAYOUT: [Layout; RECORDS] = [
    lay(14, 2, 29, 4, 316),
    lay(14, 2, 200, 4, 2710),
    lay(29, 2, 200, 2, 5678),
    lay(58, 2, 200, 1, 11420),
    lay(58, 2, 200, 1, 15226),
    lay(58, 3, 201, 1, 20408),
    lay(58, 4, 201, 1, 27212),
    lay(58, 5, 201, 1, 34018),
    lay(58, 6, 201, 1, 40824),
    lay(58, 6, 201, 1, 45927),
    lay(58, 7, 201, 1, 53583),
    lay(58, 8, 192, 1, 58455),
    lay(58, 2, 50, 1, 2720),
    lay(58, 2, 50, 1, 2720),
    lay(14, 2, 83, 4, 1072),
    lay(14, 2, 18, 6, 134),
    lay(14, 2, 69, 4, 876),
];

static WIDE_LAYOUT: [Layout; RECORDS] = [
    lay(14, 2, 29, 4, 316),
    lay(14, 2, 200, 4, 2710),
    lay(29, 2, 200, 2, 5678),
    lay(58, 2, 200, 1, 11420),
    lay(98, 2, 200, 1, 19300),
    lay(98, 2, 200, 1, 25732),
    lay(98, 3, 201, 1, 34488),
    lay(98, 4, 201, 1, 45986),
    lay(116, 4, 201, 1, 54434),
    lay(116, 5, 165, 1, 55672),
    lay(116, 6, 138, 1, 55672),
    lay(116, 6, 120, 1, 54279),
    lay(116, 7, 102, 1, 53583),
    lay(116, 8, 93, 1, 55671),
    lay(14, 2, 83, 4, 1072),
    lay(14, 2, 18, 6, 134),
    lay(14, 2, 69, 4, 876),
];

/// Longest frame (symbols plus one) of any record.
pub const MAX_SPF: usize = 201;

/// (code rate selector, PAPR dB, amplitude norm, S/N threshold dB, decode allowance ticks)
type Extra = (u32, f32, f32, f32, u32);

const C14: Extra = (3, 8.6, 5.29, -0.4, 176);

static NARROW_EXTRA: [Extra; RECORDS] = [
    C14,
    C14,
    (3, 9.3, 7.62, 2.8, 198),
    (3, 10.0, 10.77, 5.6, 224),
    (4, 10.0, 10.77, 7.6, 245),
    (4, 9.9, 9.4844, 9.8, 300),
    (4, 9.9, 9.05, 11.8, 335),
    (4, 9.9, 10.28, 15.2, 393),
    (4, 9.9, 11.2, 17.4, 430),
    (5, 9.9, 11.2, 19.0, 465),
    (5, 9.9, 11.24, 21.8, 540),
    (5, 9.9, 11.18, 24.0, 550),
    (3, 10.0, 10.77, 5.6, 0),
    (3, 10.0, 10.77, 5.6, 0),
    C14,
    C14,
    (3, 8.6, 5.29, -0.4, 0),
];

static WIDE_EXTRA: [Extra; RECORDS] = [
    C14,
    C14,
    (3, 9.3, 7.62, 2.8, 198),
    (3, 10.0, 10.77, 5.6, 236),
    (3, 10.3, 14.0, 7.4, 289),
    (4, 10.3, 14.0, 9.4, 335),
    (4, 10.3, 12.32448, 12.0, 415),
    (4, 10.2, 11.76, 14.2, 463),
    (4, 10.4, 12.79, 15.0, 526),
    (4, 10.3, 14.53, 18.2, 551),
    (4, 10.3, 15.83, 20.4, 526),
    (5, 10.3, 15.83, 22.0, 500),
    (5, 10.3, 15.9, 24.8, 528),
    (5, 10.3, 15.9, 27.2, 520),
    C14,
    C14,
    (3, 8.6, 5.29, -0.4, 0),
];

/// One record of one bandwidth: layout and link parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub bw: Bandwidth,
    pub record: Record,
    pub layout: Layout,
    /// Code rate selector (2 = rate 1/3; else one parity bit per `rate - 2` info bits).
    pub rate: u32,
    pub papr_db: f32,
    pub amp_norm: f32,
    pub snr_thr_db: f32,
    /// Decode allowance in 128-sample ticks (the peer's processing time budget).
    pub decode_allow: u32,
    /// Extra S/N the 116-carrier wide records need.
    pub wide_penalty_db: f32,
}

impl Params {
    pub const fn frame_bytes(&self) -> usize {
        self.layout.k as usize / 8
    }

    pub const fn k(&self) -> usize {
        self.layout.k as usize
    }

    pub const fn n(&self) -> usize {
        self.layout.n() as usize
    }

    pub const fn nc(&self) -> usize {
        self.layout.nc as usize
    }

    pub const fn spf(&self) -> usize {
        self.layout.spf as usize
    }

    /// OFDM symbols on the air per frame.
    pub const fn nsym(&self) -> usize {
        self.layout.spf as usize - 1
    }

    pub const fn is_qam(&self) -> bool {
        self.layout.bps > 2
    }

    /// FFT bin of carrier `c`.
    pub const fn bin(&self, c: usize) -> usize {
        (self.layout.first + self.layout.step * c as u32) as usize
    }

    pub fn bins(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.nc()).map(|c| self.bin(c))
    }

    /// Frame length in 128-sample ticks (9 ticks per symbol).
    pub const fn frame_ticks(&self) -> u32 {
        (self.layout.spf - 1) * 9
    }

    /// Net bit rate (the data level 1 rate for non-data records).
    pub fn net_bps(&self) -> f64 {
        if !self.record.is_data() {
            return self.bw.params(Record::data(1)).net_bps();
        }
        let num = (self.frame_bytes() as f64 * BIN_HZ * 8.0).round_ties_even();
        num / (SYM_RATIO * self.nsym() as f64)
    }

    /// Output gain for this record's PAPR at `drive_db`.
    pub fn gain(&self, drive_db: f64) -> f64 {
        gain(self.papr_db as f64, drive_db)
    }
}

/// The amplitude that puts a signal of PAPR `papr_db` at drive `drive_db`.
pub fn gain(papr_db: f64, drive_db: f64) -> f64 {
    db_amp(-(papr_db + 2.0 + (10.0 - papr_db) / 1000.0 - drive_db))
}

pub fn db_amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// A QAM cell at FFT bin `bin`, frame symbol `s` (from 2) carries a pilot.
pub const fn qam_pilot(bin: usize, s: usize) -> bool {
    s % PILOT_PERIOD == 2 + bin % 2
}

/// The punctured codeword length (systematic, parities, 12 tail bits).
pub const fn punctured_len(k: usize, rate: u32) -> usize {
    let p = match rate {
        2 => 1,
        3 => 2,
        4 => 4,
        5 => 6,
        6 => 8,
        _ => 10,
    };
    if p == 1 {
        return 3 * k + 12;
    }
    let p1 = k.div_ceil(p);
    let half = p / 2;
    let p2 = if k > half { (k - half - 1) / p + 1 } else { 0 };
    k + p1 + p2 + 12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codewords_fit() {
        for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
            for i in 0..RECORDS {
                let p = bw.params(Record::new(i).unwrap());
                let used = punctured_len(p.k(), p.rate);
                assert!(used <= p.n() && p.n() - used <= 2, "{bw:?} {i}: {used} of {}", p.n());
            }
        }
    }
}
