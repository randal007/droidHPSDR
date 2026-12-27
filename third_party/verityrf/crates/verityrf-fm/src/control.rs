//! FM control frames: ten 1024-sample rows of three tones each, drawn per link from the
//! downstream call's hash (codes 1-22) and the upstream call's hash (the connect replies,
//! 23-24), after a lead-in of up to 28 fixed rows; and the lead-in length each side asks of
//! the other through the "lead report" byte of its data frames.

use std::f64::consts::PI;
use std::sync::OnceLock;

use vara_dsp::callsign_air;
use vara_dsp::table_set::TableSet;
use vara_dsp::lcg24::{seeded_state, Lcg24};

use crate::level::gain;
use crate::tables::{TABLE_SEED, WHITENING_LEN};

/// Samples per row.
pub const ROW: usize = 1024;
/// Rows of a code.
pub const CODE_ROWS: usize = 10;
/// Rows of the full lead-in.
pub const LEAD_ROWS: usize = 28;
/// The lead report meaning "no lead-in row heard".
pub const NO_LEAD_ROW: u8 = LEAD_ROWS as u8 + 1;
/// Amplitude of one tone (before the drive gain).
pub const TONE_AMP: f64 = 1.0 / 2.45;
const PAPR_DB: f64 = 7.45;
/// Tones per block; codes use 7 blocks from bin 13, the lead-in 3 blocks from bin 27.
pub const BLOCK: u32 = 7;
pub const CODE_BLOCK0: u32 = 13;
pub const LEAD_BLOCK0: u32 = 27;

/// The control codes.
pub mod code {
    pub const ACK_STAY: u32 = 1;
    pub const NACK: u32 = 2;
    pub const QRT: u32 = 3;
    pub const BREAK: u32 = 4;
    pub const ACK_UP2: u32 = 5;
    pub const ACK_DOWN: u32 = 6;
    pub const ACK_UP1: u32 = 7;
    pub const ACK_UP3: u32 = 8;
    pub const ACK_UP6: u32 = 9;
    pub const ACK_SECOND_ONLY: u32 = 10;
    pub const ACK_FIRST_ONLY: u32 = 11;
    pub const ACK_REQ_0: u32 = 12;
    pub const ACK_REQ_1: u32 = 13;
    pub const GO_AHEAD: u32 = 14;
    pub const IDLE: u32 = 20;
    pub const NO_TRAFFIC: u32 = 21;
    pub const RELAY_FAILED: u32 = 22;
    pub const CONNECT_REPLY_NARROW: u32 = 23;
    pub const CONNECT_REPLY_WIDE: u32 = 24;
    pub const ACK_REQ: [u32; 2] = [ACK_REQ_0, ACK_REQ_1];

    pub fn name(c: u32) -> &'static str {
        match c {
            ACK_STAY => "ACK",
            NACK => "NACK",
            QRT => "QRT",
            BREAK => "BREAK",
            ACK_UP2 => "ACK+2",
            ACK_DOWN => "ACK-1",
            ACK_UP1 => "ACK+1",
            ACK_UP3 => "ACK+3",
            ACK_UP6 => "ACK+6",
            ACK_SECOND_ONLY => "ACK(2nd)",
            ACK_FIRST_ONLY => "ACK(1st)",
            ACK_REQ_0 | ACK_REQ_1 => "REQ",
            GO_AHEAD => "GO",
            IDLE => "IDLE",
            NO_TRAFFIC => "NOTRAFFIC",
            RELAY_FAILED => "RELAYFAIL",
            CONNECT_REPLY_NARROW => "CONNACK-N",
            CONNECT_REPLY_WIDE => "CONNACK-W",
            _ => "?",
        }
    }
}

/// Three tone bins (of the 1024-point FFT at 48 kHz).
pub type Tones = [u32; 3];
pub type Codeword = [Tones; CODE_ROWS];

fn rows<const N: usize>(r: &mut Lcg24, nblock: u32, block0: u32) -> [Tones; N] {
    std::array::from_fn(|_| {
        let mut bases = [u32::MAX; 3];
        let mut tones = [0; 3];
        for i in 0..3 {
            let b = loop {
                let b = r.int_below(nblock as i64) as u32 * BLOCK + block0;
                if !bases[..i].contains(&b) {
                    break b;
                }
            };
            bases[i] = b;
            tones[i] = b + r.int_below(7) as u32;
        }
        tones
    })
}

/// The codebook's reseed in table set `set`: a restart from -1, a seed mix of the seed's low 15
/// bits, then `floor(seed / 32768) + 1` draws; from 2027 the seed is n + 933 for the seed mix and
/// n + 687 for the draw count.
fn reseeded_in(n: u64, set: TableSet) -> Lcg24 {
    let (seed, count) = match set {
        TableSet::Pre2027 => (n as i64, n as i64),
        TableSet::Y2027 => (n as i64 + 933, n as i64 + 687),
    };
    let mut r = Lcg24::new();
    r.restart(-1.0);
    r.mix_seed(seed.rem_euclid(32768));
    for _ in 0..(count.div_euclid(32768) + 1) {
        r.next_unit();
    }
    r
}

/// The 28 lead-in rows.
pub fn lead_in() -> &'static [Tones; LEAD_ROWS] {
    static L: OnceLock<[Tones; LEAD_ROWS]> = OnceLock::new();
    L.get_or_init(|| {
        let mut r = Lcg24::with_state(seeded_state(TABLE_SEED));
        for _ in 0..WHITENING_LEN {
            r.next_unit();
        }
        rows(&mut r, 3, LEAD_BLOCK0)
    })
}

/// The hash a call's codebook and data key come from (0 for no call).
pub fn call_hash(call: &str) -> u32 {
    if call.is_empty() { 0 } else { callsign_air::call_hash(call).unwrap_or(0) }
}

/// A link's control codebook: codes 1-22 from the downstream key, 23-24 from the upstream key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Codebook {
    pub key_down: u32,
    pub key_up: u32,
    codes: Vec<Codeword>,
}

impl Codebook {
    pub fn new(key_down: u32, key_up: u32) -> Self {
        Self::new_in(key_down, key_up, TableSet::Pre2027)
    }

    /// The codebook of the keys in table set `set`.
    pub fn new_in(key_down: u32, key_up: u32, set: TableSet) -> Self {
        let mut r = reseeded_in(key_down as u64 + 10, set);
        let mut codes: Vec<Codeword> = (0..22).map(|_| rows(&mut r, 7, CODE_BLOCK0)).collect();
        let mut r = reseeded_in(key_up as u64 + 199, set);
        codes.extend((0..2).map(|_| rows::<CODE_ROWS>(&mut r, 7, CODE_BLOCK0)));
        Self { key_down, key_up, codes }
    }

    /// The codebook between `upstream` (the station that sent the connect request, or its
    /// last digipeater) and `downstream` (the answering station).
    pub fn for_link(upstream: &str, downstream: &str) -> Self {
        Self::new(call_hash(downstream), call_hash(upstream))
    }

    /// [`Codebook::for_link`] in table set `set`.
    pub fn for_link_in(upstream: &str, downstream: &str, set: TableSet) -> Self {
        Self::new_in(call_hash(downstream), call_hash(upstream), set)
    }

    pub fn code(&self, c: u32) -> &Codeword {
        &self.codes[c as usize - 1]
    }

    /// The rows of code `c` after `lead` lead-in rows.
    pub fn rows(&self, c: u32, lead: usize) -> Vec<Tones> {
        let lead = lead.min(LEAD_ROWS);
        lead_in()[LEAD_ROWS - lead..].iter().chain(self.code(c)).copied().collect()
    }

    /// The audio of code `c` with `lead` lead-in rows at `drive_db`.
    pub fn audio(&self, c: u32, lead: usize, drive_db: f64) -> Vec<f64> {
        synth(&self.rows(c, lead), drive_db)
    }
}

/// Sum of each row's three tones, clipped to ±1.
pub fn synth(rows: &[Tones], drive_db: f64) -> Vec<f64> {
    static SIN: OnceLock<Vec<f64>> = OnceLock::new();
    let sin = SIN.get_or_init(|| (0..ROW).map(|n| (2.0 * PI * n as f64 / ROW as f64).sin()).collect());
    let g = 2.0 * TONE_AMP * gain(PAPR_DB, drive_db);
    let mut out = Vec::with_capacity(rows.len() * ROW);
    for t in rows {
        for n in 0..ROW {
            let v: f64 = t.iter().map(|&k| sin[(k as usize * n) % ROW]).sum();
            out.push((v * g).clamp(-1.0, 1.0));
        }
    }
    out
}

/// Data-frame lead-in symbols for a control lead-in of `rows` rows.
pub const fn data_lead_in(rows: u8) -> usize {
    (8 * rows as usize).div_ceil(9)
}

/// The lead-in length this station uses, adapted from the peer's lead reports: the first four
/// reports of a session set it to the most rows the peer missed plus a margin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeadIn {
    pub rows: u8,
    max_missed: i32,
    reports: u32,
}

impl Default for LeadIn {
    fn default() -> Self {
        Self { rows: LEAD_ROWS as u8, max_missed: -1, reports: 0 }
    }
}

impl LeadIn {
    pub fn new_session(&mut self) {
        self.reports = 0;
    }

    /// The peer heard this station's lead-in from row `row` (1-based; NO_LEAD_ROW: none).
    pub fn report(&mut self, row: u8) -> u8 {
        let missed = (self.rows as i32 + row as i32 - NO_LEAD_ROW as i32).clamp(0, LEAD_ROWS as i32);
        self.max_missed = self.max_missed.max(missed);
        self.reports += 1;
        if self.reports > 4 {
            return self.rows;
        }
        let m = self.max_missed;
        let inc = if self.reports == 1 { ((m as f64 * 0.5).round_ties_even() as i32).max(1) } else { 1 };
        self.rows = (m + inc).min(LEAD_ROWS as i32) as u8;
        self.rows
    }

    pub fn data_symbols(&self) -> usize {
        data_lead_in(self.rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 2027 reseed: a seed mix of `(n + 933) mod 32768`, `floor((n + 687) / 32768) + 1`
    /// draws (n = hash(N1CALL) + 10: a seed mix of 10118, then 434 draws).
    #[test]
    fn reseed_2027() {
        let n = 14_197_729u64;
        let mut want = Lcg24::new();
        want.restart(-1.0);
        want.mix_seed(10118);
        for _ in 0..434 {
            want.next_unit();
        }
        let mut got = reseeded_in(n, TableSet::Y2027);
        assert_eq!((0..8).map(|_| got.next_unit()).collect::<Vec<_>>(), (0..8).map(|_| want.next_unit()).collect::<Vec<_>>());
        let mut old = Lcg24::new();
        old.reseed(n as i64);
        let mut pre = reseeded_in(n, TableSet::Pre2027);
        assert_eq!(pre.next_unit(), old.next_unit());
    }
}
