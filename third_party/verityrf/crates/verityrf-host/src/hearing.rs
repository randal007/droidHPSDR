//! Hearing the other station on a link: each transmission is taken as it arrives. From its
//! energy onset the link's control messages are scored live (`matcher::Live`, alignments two
//! symbols either side of the onset, a second and third matcher from a burst's own onset after
//! a short blip); a message that is named and followed by quiet is a control burst; anything
//! longer is a frame, cut out at its energy end (or early, once the expected level's length is
//! in and the energy has stopped) and decoded at the levels it can be (`rx::FrameRx`), the
//! commanded level first, under a time budget, with a pair's second frame where it must be.
//! The decodes split their work over the frame receiver's thread pool, and once a frame's
//! decode has failed its next tries are decoded at once (`Hearing::ahead`), each taken in
//! its turn.
//! Also the questions a link machine asks between windows: a control burst named in a span,
//! the connect request's S/N reading, and the block levels (last loud block, loud share, the
//! first quiet block).
//!
//! The input is read through [`Ear`]: the live `Input`, or a simulated stream in tests (its
//! clock advances only as audio is waited for and as decodes run).

use std::collections::{HashMap, VecDeque};
use std::ops::Deref;

use vara_dsp::receiver::RxFrame as DspFrame;
use vara_dsp::tables::Family;
use verityrf_audio::{Input, InputCore, BLOCK};
use verityrf_modem::link::Link;
use verityrf_modem::matcher::{self, Book, Decision, Fractions, Live, ScoreCache, Spectra, N};
use verityrf_modem::name::Name;
use verityrf_modem::rx::{self, Ahead, FrameRx, Info, Job, Stage};
use verityrf_modem::snr::{self, Smoother};

use crate::iface::{HearRequest, Heard, HeardName, ListenerState, PairHeard, RxFrame};
use crate::weak::{self, Blind, BlindLv, RequestWatch};

/// Input rate.
pub const RATE: i64 = crate::protocol::RATE as i64;
const B: i64 = BLOCK as i64;
/// The longest control burst (the connect request), samples.
pub const LONGEST_CONTROL: i64 = 41 * N as i64;
/// Blocks of quiet after a named control burst.
pub const QUIET_CONTROL: i64 = 3;
/// Blocks over the threshold that are a blip, not a burst.
pub const BLIP_BLOCKS: i64 = 5;
/// A CRC-failed frame whose detection scored at least this gets the timing retries.
pub const REST_SCORE: f64 = 0.85;
/// s after a frame's end within which further levels are still tried.
pub const DECODE_BUDGET: f64 = 0.45;
/// s after a frame's end within which a clean failed frame gets the timing retries.
pub const REST_BEFORE: f64 = 0.5;
/// s the timing retries may take on one thread; on the decode pool's threads this over their
/// number, ...
pub const REST_LIMIT: f64 = 0.6;
/// ... but no less than this.
pub const REST_FLOOR: f64 = 0.075;
/// Blocks of quiet that end a frame.
pub const QUIET_FRAME: i64 = 8;
/// Quiet blocks that end a burst heard in the link setup (a request answered, the caller's
/// handshake frame due): a burst quiet this long before 0.6 of the frame's length is not the
/// frame (the caller's repeated request, 1.3 s after the one before).
pub const SETUP_GAP: i64 = 30;
/// Share of a pair's second frame span that is loud: it was sent.
pub const PAIR_HEARD: f64 = 0.25;
/// Blocks of quiet that end a frame once the expected level's length is in ...
pub const QUIET_EARLY: i64 = 3;
/// ... with this much audio past it ...
pub const EARLY_TAIL: i64 = 960;
/// ... and its energy ending no earlier than this before it.
pub const EARLY_SLACK: i64 = 2880;
/// A burst this much shorter than a level's frame is tried from its end less its length.
pub const FADE_IN: i64 = 3840;
/// A start's frame not all in yet is waited for up to this.
pub const TAIL_WAIT: i64 = 28800;
/// s of the stream searched behind now while waiting for a call.
pub const LISTEN_BEHIND: f64 = 4.0;
/// The request's S/N reading takes its symbol windows this many samples late.
pub const REQ_LAG: i64 = 32;
/// s after the request's end by which its reading must be done.
pub const REQ_DECIDE: f64 = 0.25;
/// Audio either side of a burst handed to the frame receiver.
const DECODE_PAD: i64 = 4 * 4096;
/// A burst whose OFDM cyclic guard correlates this well ([`FrameRx::guard_corr`]) is OFDM:
/// PSK, FSK and noise stay under 0.17, an OFDM burst at 0 dB S/N in 3 kHz is about 0.33.
pub const OFDM_GUARD_CORR: f64 = 0.25;
/// Audio past a frame's length decoded with it (0.05 s).
const FRAME_TAIL: i64 = 2400;
/// Good frames' starts after this station's burst's end kept: the other station's turnaround
/// as heard.
pub const GAPS_KEPT: usize = 5;
/// A frame starting this long after this station's burst's end or later is not placed from it
/// (1 s).
pub const GAP_MAX: i64 = RATE;
/// A frame is due after this station's burst's end for this long (the longest frame after a slow
/// turnaround), samples.
pub const DUE_SPAN: i64 = 8 * RATE;
/// Starts tried for a frame placed from this station's burst's end, around the expected one (0,
/// -60 ms, +60 ms): the decoder finds a frame within ~70 ms of its start.
pub const PLACE_AROUND: [i64; 3] = [0, -2880, 2880];
/// A placed frame's levels: those whose length is within this of the best fit to its
/// energy's span (samples, 0.05 s), at most `PLACE_LEVELS` of them.
pub const PLACE_FIT: i64 = 2400;
pub const PLACE_LEVELS: usize = 4;
/// Starts closer than this (samples, 20 ms) are tried once.
pub const PLACE_SAME: i64 = 960;
/// s a placed frame's decodes may take once its audio is in.
pub const PLACE_BUDGET: f64 = 0.6;
/// A placed frame's end: the last block over this share of the onset level, with
/// `QUIET_FRAME` blocks under it after.
pub const PLACE_END: f64 = 0.3;
/// The quiet after a named message is looked for within this (0.15 s).
const QUIET_SPAN: i64 = 7200;
/// The last alignment around an onset.
const OFF_LAST: i64 = 4096;
/// A control burst's tones are looked for this far past its energy onset (0.6 s): a
/// transmitter keyed before its audio comes sends its noise first, over the onset level.
pub const LEAD_MAX: i64 = 28800;
/// A frame's start is also tried where its level steps up by this much (dB, means) from a
/// lead at least `LEAD_MIN` long (0.05 s), the level after it taken over `LEAD_AFTER` blocks
/// (0.4 s).
const LEAD_DB: f64 = 3.0;
const LEAD_MIN: i64 = 2400;
const LEAD_AFTER: i64 = 40;
/// Blocks either side of a lead's step whose mean levels differ by `LEAD_DB` at least.
const LEAD_EDGE: i64 = 3;
/// The keyed noise after a frame that may still count in its energy (0.3 s).
const LEAD_TAIL: i64 = 14400;
/// Steps of the tone search past an onset.
const LEAD_STEP: i64 = 512;
/// A window whose tones ([`tone_share`]) hold this share of its power is a tone; two such
/// windows `LEAD_STEP` apart start a burst's tones (a control burst's windows hold 0.8-1 at
/// 13 dB S/N at any offset; noise stays under 0.2 and a transmitter's keyed noise under 0.47).
const LEAD_TONE: f64 = 0.6;
/// A burst that went on past the message first decided is named by a longer message only at
/// this score at least (a lower one is judged again with more alignments, then passed over).
const LONGER_SCORE: f64 = 0.7;
/// The sync symbol's tone (bins) per control family: f0 (and the connect request), f1, and
/// f2's two.
const SYNC_TONES: [usize; 4] = [74, 62, 64, 67];
/// The sync windows: this far past the onset, and again SYNC_STEP later.
const SYNC_AT: i64 = 0;
const SYNC_STEP: i64 = 256;
/// A single sync tone holds at least this share of its window, each of f2's two this.
const SYNC_ONE: f32 = 0.4;
const SYNC_TWO: f32 = 0.25;
/// Bins either way the two windows' offsets may differ by.
const SYNC_AGREE: f64 = 0.3;
/// Blocks of quiet before an onset whose first symbol is taken as a sync symbol.
const SYNC_QUIET: i64 = 4;
/// A burst whose sync is off by at least this many bins is judged at its own shift only.
const SYNC_FIXED: f64 = 1.5;
/// The symbol after the sync: a strongest bin within this many bins of the sync's, holding
/// [`SYNC_ONE`], is a steady carrier (a single-carrier PSK frame), not a sync symbol.
const SYNC_STEADY: f64 = 1.0;

/// The offset (bins, fractional) of a control burst whose sync symbol fills the 2048-sample
/// window `row` (power shares, [`Spectra::fractions`]): the strongest bin placed by a parabola
/// through the logarithms of it and its neighbours, less the sync tone of the family it fits
/// (f2: the two strongest bins 3 apart, each holding [`SYNC_TWO`]; else one bin holding
/// [`SYNC_ONE`] within [`matcher::SHIFTS`] + 0.5 bins of exactly one single sync tone). None
/// when it fits none.
pub fn sync_offset(row: &[f64]) -> Option<f64> {
    let lo = matcher::FLOOR_BIN + 1;
    let hi = matcher::TOP_BIN - 1;
    let peak = |skip: Option<usize>| (lo..=hi).filter(|&k| skip.is_none_or(|q| k.abs_diff(q) > 1))
        .max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
    let place = |k: usize| {
        let (a, b, c) = (row[k - 1].max(1e-12).ln(), row[k].max(1e-12).ln(), row[k + 1].max(1e-12).ln());
        let d = a - 2.0 * b + c;
        k as f64 + if d < 0.0 { (0.5 * (a - c) / d).clamp(-0.5, 0.5) } else { 0.0 }
    };
    let p = peak(None);
    let q = peak(Some(p));
    let reach = matcher::SHIFTS as f64 + 0.5;
    if p.abs_diff(q) == 3 && row[p] as f32 >= SYNC_TWO && row[q] as f32 >= SYNC_TWO {
        let off = place(p.min(q)) - SYNC_TONES[2] as f64;
        return (off.abs() <= reach).then_some(off);
    }
    if (row[p] as f32) < SYNC_ONE {
        return None;
    }
    let x = place(p);
    let fits: Vec<f64> = SYNC_TONES[..2].iter().map(|&t| x - t as f64).filter(|o| o.abs() <= reach).collect();
    (fits.len() == 1).then(|| fits[0])
}

/// The strongest bin of a power-share row between the matcher's floor and top bins.
fn strongest_bin(row: &[f64]) -> usize {
    (matcher::FLOOR_BIN + 1..=matcher::TOP_BIN - 1).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap()
}

/// Share of a window's power in its tones: each tone as its strongest bin and that bin's
/// stronger neighbour (a tone between two bins counts whole), the strongest such pair and the
/// strongest one at least 3 bins from it (a symbol of two tones, or a window across two
/// symbols, counts whole).
fn tone_share(row: &[f64]) -> f64 {
    let lo = matcher::FLOOR_BIN + 1;
    let hi = matcher::TOP_BIN - 1;
    let pair = |k: usize| row[k] + row[k - 1].max(row[k + 1]);
    let k1 = (lo..=hi).max_by(|&a, &b| pair(a).total_cmp(&pair(b))).unwrap();
    let k2 = (lo..=hi).filter(|&k| k.abs_diff(k1) >= 3).max_by(|&a, &b| pair(a).total_cmp(&pair(b))).unwrap();
    pair(k1) + pair(k2)
}

/// The alignments tried around an energy onset: two symbols either side, 64 samples apart.
pub fn offsets() -> Vec<i64> {
    (-OFF_LAST..=OFF_LAST).step_by(64).collect()
}

/// The receive stream as the hearing reads it.
pub trait Ear {
    type Core<'a>: Deref<Target = InputCore>
    where
        Self: 'a;
    /// The stream's state (held briefly: never across a wait).
    fn core(&self) -> Self::Core<'_>;
    /// Wall time, s.
    fn now(&self) -> f64;
    /// Block until `n` samples are in, or `timeout` s.
    fn wait(&self, n: i64, timeout: f64) -> bool;
    /// A frame decode of `stage` has run.
    fn decoded(&self, _stage: Stage) {}
    /// Decodes stop at their time limits.
    fn limits(&self) -> bool {
        true
    }
    /// The hearing will not hand anything back (so the link cannot key) for `secs` from now.
    fn no_key_for(&self, _secs: f64) {}
}

/// droidHPSDR: an answer has begun when this many of its tones are in (0.34 s of its 0.98; at the
/// window's end one that VARA would take has 16) with this share of the power (a whole one needs [`matcher::THRESHOLD`]).
const BEGUN_TONES: usize = 8;
const BEGUN_SCORE: f64 = 0.3;
/// droidHPSDR: how much longer than its window a wait on a link goes on for sounds without a name, s (the longest frame: 7.4).
const UNNAMED: f64 = 8.0;
const UNNAMED_CONTROL: f64 = 1.0;

impl Ear for Input {
    type Core<'a> = std::sync::MutexGuard<'a, InputCore>;
    fn core(&self) -> Self::Core<'_> {
        self.lock()
    }
    fn now(&self) -> f64 {
        verityrf_audio::now()
    }
    fn wait(&self, n: i64, timeout: f64) -> bool {
        Input::wait(self, n, timeout)
    }
    fn no_key_for(&self, secs: f64) {
        verityrf_audio::hamlib::set_gap(Some(secs));
    }
}

/// An ear that notes how far the hearing fell behind it: the input that came in between the
/// hearing taking up its work (a wait's return) and its next wait, at the most. Each stretch of
/// work is reported to the receive threads' performance hints.
struct Busy<'e, E: Ear> {
    ear: &'e E,
    from: std::cell::Cell<i64>,
    most: std::cell::Cell<i64>,
    since: std::cell::Cell<std::time::Instant>,
}

impl<'e, E: Ear> Busy<'e, E> {
    fn new(ear: &'e E) -> Self {
        let n = ear.core().n;
        Busy { ear, from: std::cell::Cell::new(n), most: std::cell::Cell::new(0),
               since: std::cell::Cell::new(std::time::Instant::now()) }
    }

    /// The most input that came in while busy, samples (the stretch up to now included).
    fn most(&self) -> i64 {
        self.most.get().max(self.ear.core().n - self.from.get())
    }
}

impl<E: Ear> Ear for Busy<'_, E> {
    type Core<'a> = E::Core<'a>
    where
        Self: 'a;
    fn core(&self) -> Self::Core<'_> {
        self.ear.core()
    }
    fn now(&self) -> f64 {
        self.ear.now()
    }
    fn wait(&self, n: i64, timeout: f64) -> bool {
        self.most.set(self.most());
        verityrf_modem::perf_hint::report_work(self.since.get().elapsed());
        let r = self.ear.wait(n, timeout);
        self.from.set(self.ear.core().n);
        self.since.set(std::time::Instant::now());
        r
    }
    fn decoded(&self, stage: Stage) {
        self.ear.decoded(stage)
    }
    fn limits(&self) -> bool {
        self.ear.limits()
    }
    fn no_key_for(&self, secs: f64) {
        self.ear.no_key_for(secs)
    }
}

/// s of input the receiver's sample store holds at first.
const STORE_FIRST: i64 = 60;
/// s the sample store grows by.
const STORE_GROWTH: i64 = 120;

/// Input blocks between tone-only namings while a window waits for an onset.
const BLIND_NAME_EVERY: usize = 3;

/// The end of the stream's sample store, `n` samples in. A reading of the input is taken over
/// the store, not over the samples in: up to the store's end, positions past the samples in
/// read as zeros (a reading that runs past the latest sample is zero-padded to its full span),
/// and nothing past the store's end is read. The store holds `STORE_FIRST` s at first and grows
/// to whole multiples of `STORE_GROWTH` s as the stream passes them.
pub fn store_end(n: i64) -> i64 {
    let (start, step) = (STORE_FIRST * RATE, STORE_GROWTH * RATE);
    if n <= start { start } else { (n + step - 1) / step * step }
}

/// The family (0-2) a named burst is read in: the connect request f0, the responses f1.
pub fn burst_family(n: &Name) -> u8 {
    match *n {
        Name::Request => 0,
        Name::Response | Name::ResponseL(_) => 1,
        Name::Burst { fam, .. } => fam.min(verityrf_modem::name::TWO_TONE),
    }
}

/// A named control burst stands with its reading: no more missed tone slots than its family
/// allows ([`snr::ctl_max_missed`]). A burst with no reading stands, and so does a request to
/// another of this station's calls (its reading is taken on this link's tones).
pub fn reading_accepted(name: &HeardName, reading: Option<(f64, usize)>) -> bool {
    let Some((_, missed)) = reading else { return true };
    let Some(nm) = name.on_link() else { return true };
    missed <= snr::ctl_max_missed(burst_family(&nm) as usize)
}

/// Offsets under this (Hz) are read as they are.
pub const READ_SHIFT_MIN: f64 = 0.5;

/// `x` with the control burst `tones` (family `fam`, tone class `cls`) starting at `x[st]`
/// moved onto its tones' bins: shifted down by the burst's frequency offset
/// ([`snr::control_offset_hz`]) when that is at least [`READ_SHIFT_MIN`], else unchanged.
pub fn on_frequency(x: Vec<f64>, st: i64, tones: &[Vec<u16>], fam: usize, cls: u8) -> Vec<f64> {
    match snr::control_offset_hz(&x, st, tones, fam, cls, RATE as usize) {
        Some(df) if df.abs() >= READ_SHIFT_MIN => snr::shift_down(&x, df, RATE as usize),
        _ => x,
    }
}

/// Samples [a, min(b, store end)) as f64, zeros past the samples in (a >= 0).
fn audio(c: &InputCore, a: i64, b: i64) -> Vec<f64> {
    let hi = b.min(store_end(c.n));
    if hi <= a {
        return Vec::new();
    }
    let mut x: Vec<f64> = c.buf.slice(a, hi.min(c.n)).into_iter().map(|v| v as f64).collect();
    x.resize((hi - a) as usize, 0.0);
    x
}

/// `x` rounded to `nd` (at most 6) decimals: the integer k nearest to `x * 10^nd` computed
/// exactly from `x`'s binary value (ties to even), then the double nearest to `k / 10^nd`.
fn round_to(x: f64, nd: usize) -> f64 {
    assert!(nd <= 6);
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let scale = 10u128.pow(nd as u32);
    // x = m * 2^e exactly, m < 2^53
    let bits = x.to_bits();
    let exp_bits = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e) = if exp_bits == 0 { (frac, -1074) } else { (frac | 1 << 52, exp_bits - 1075) };
    let k: u128 = if e >= 0 {
        if e > 50 {
            return x; // an integer far beyond any decimal rounding
        }
        ((m as u128) << e) * scale
    } else if -e >= 120 {
        0
    } else {
        let p = m as u128 * scale;
        let sh = (-e) as u32;
        let (q, r) = (p >> sh, p & ((1u128 << sh) - 1));
        let half = 1u128 << (sh - 1);
        if r > half || (r == half && q & 1 == 1) { q + 1 } else { q }
    };
    if k > 1u128 << 53 {
        return x; // more digits than a double holds: already as rounded as it can be
    }
    let v = k as f64 / scale as f64;
    if x < 0.0 { -v } else { v }
}

/// The modem's frame as the link machines take it.
pub fn rx_frame(f: &DspFrame) -> RxFrame {
    let fr = &f.frame;
    RxFrame {
        level: fr.level as i32,
        crc_ok: fr.crc_ok,
        partial: fr.partial(),
        payload: fr.payload().to_vec(),
        data: fr.data.clone(),
        extra: fr.extra(),
        compressed: fr.compressed(),
    }
}

/// A matcher with its spectra.
struct Lv {
    lv: Live,
    fr: Fractions,
    book: Book,
    cache: ScoreCache,
    /// The sync symbol was looked at.
    synced: bool,
}

impl Lv {
    fn new(book: &Book, onset: i64, offs: &[i64], hint: i32) -> Lv {
        Lv { lv: Live::new(book.clone(), onset, offs, hint), fr: Fractions::new(offs.len(), book.max_len),
             book: book.clone(), cache: ScoreCache::new(book, offs.len()), synced: false }
    }

    /// Once both sync windows and the symbol after them are in, for an onset after [`SYNC_QUIET`]
    /// quiet blocks: a burst whose sync symbol ([`sync_offset`], the two windows agreeing) is at
    /// least [`SYNC_FIXED`] bins off, and whose next symbol is not the same steady tone
    /// ([`SYNC_STEADY`]), is judged at that shift only (the whole bins under its offset, each
    /// tone over two bins), not also on frequency, where it reads as other messages.
    fn sync<E: Ear>(&mut self, ear: &E, sp: &mut Spectra) {
        let a = self.lv.onset + SYNC_AT;
        if self.synced || ear.core().n < a + 2 * N as i64 || a < 0 {
            return;
        }
        self.synced = true;
        {
            // only a burst that starts after quiet starts with its sync symbol
            let c = ear.core();
            let k0 = self.lv.onset.div_euclid(B);
            let thr = c.threshold();
            if k0 < SYNC_QUIET || (k0 - SYNC_QUIET..k0).any(|k| c.rms.get(k) >= thr) {
                return;
            }
        }
        let x: Vec<f64> = ear.core().buf.slice(a, a + 2 * N as i64).into_iter().map(|v| v as f64).collect();
        if x.len() < 2 * N {
            return;
        }
        let mut row = vec![0.0; N / 2 + 1];
        let mut est = Vec::new();
        for st in [0, SYNC_STEP as usize] {
            sp.fractions(&x, st, &mut row);
            est.push(sync_offset(&row));
        }
        let sync_bin = strongest_bin(&row);
        sp.fractions(&x, N, &mut row);
        let next = strongest_bin(&row);
        let steady = row[next] as f32 >= SYNC_ONE && next.abs_diff(sync_bin) as f64 <= SYNC_STEADY;
        if let [Some(a), Some(b)] = est[..] {
            let off = 0.5 * (a + b);
            if (a - b).abs() <= SYNC_AGREE && off.abs() >= SYNC_FIXED && !steady {
                self.lv.shift = (off.floor() as i32).clamp(-matcher::SHIFTS, matcher::SHIFTS);
                self.lv.fixed = true;
            }
        }
    }

    /// Take every spectrum whose audio is now in.
    fn update<E: Ear>(&mut self, ear: &E, sp: &mut Spectra) {
        let n = ear.core().n;
        let jobs = self.lv.advance(n);
        if jobs.is_empty() {
            return;
        }
        let start = |sym: usize, o: usize| self.lv.onset + (sym * N) as i64 + self.lv.offsets[o];
        let lo = jobs.iter().map(|(s, r)| start(*s, r.start)).min().unwrap().max(0);
        let hi = jobs.iter().map(|(s, r)| start(*s, r.end - 1)).max().unwrap() + N as i64;
        if hi <= lo {
            return;
        }
        let x = {
            let c = ear.core();
            let mut x: Vec<f64> = c.buf.slice(lo, hi).into_iter().map(|v| v as f64).collect();
            x.resize((hi - lo) as usize, 0.0);
            x
        };
        let mut row = vec![0.0; N / 2 + 1];
        for (sym, offs) in jobs {
            for o in offs {
                let st = start(sym, o);
                if st >= 0 {
                    sp.fractions(&x, (st - lo) as usize, &mut row);
                    for (d, &v) in self.fr.row_mut(o, sym).iter_mut().zip(&row) {
                        *d = v as f32;
                    }
                }
            }
        }
    }

    fn decide(&mut self, hint: &mut i32) -> Option<Decision> {
        let (book, fr, cache) = (&self.book, &self.fr, &mut self.cache);
        let offs = self.lv.offsets.clone();
        self.lv.decide(|m, n, s| matcher::score_fractions_cached(book, fr, cache, &offs, m, n, s), hint)
    }

    /// [`Live::finish`] on what is in.
    fn finish(&mut self, hint: &mut i32) -> Option<Decision> {
        let (book, fr, cache) = (&self.book, &self.fr, &mut self.cache);
        let offs = self.lv.offsets.clone();
        self.lv.finish(|m, n, s| matcher::score_fractions_cached(book, fr, cache, &offs, m, n, s), hint)
    }
}

enum Named {
    Control(Heard),
    Frame,
}

/// The hearing of one station: its frame receivers per mode, the link's message book, the
/// link's S/N smoothing and the naming shift that held last.
pub struct Hearing {
    pub bw: u32,
    /// The table set of the frames heard.
    pub set: vara_dsp::table_set::TableSet,
    pub frxs: HashMap<u32, FrameRx>,
    pub book: Book,
    /// The book's names, in its order.
    book_names: Vec<HeardName>,
    /// The book's connect requests alone (a listener's book), with their names: what a
    /// burst is named against while the station waits for calls.
    req_book: Option<(Book, Vec<HeardName>)>,
    pub link: Option<Link>,
    pub smoother: Smoother,
    /// The frequency shift (bins) the last burst was named at.
    pub hint: i32,
    sp: Spectra,
    name_slide: i64,
    /// The weak-link paths are on.
    pub weak_links: bool,
    /// The link's request came under the noise (its answers and frames will too).
    weak: bool,
    /// The messages that may come with no onset, as this link found them.
    blind: Blind,
    /// The station's burst end a frame with no onset was last tried after.
    blind_after: Option<i64>,
    /// The starts of the link's last good frames after the station's burst's end (samples).
    gaps: VecDeque<i64>,
    /// The station's burst end a frame was last placed from.
    placed_after: Option<i64>,
    /// The station's last burst's end while a frame may still be due after it (`DUE_SPAN`):
    /// the machine's later windows after it carry none.
    due_after: Option<i64>,
    /// The level of the link's last good due frame.
    last_level: Option<i32>,
    req_watch: Option<RequestWatch>,
    /// This window's tone-only naming, its names and weak flag.
    blind_lv: Option<BlindLv>,
    blind_names: Vec<String>,
    weak_now: bool,
    /// Keep each good frame's constellation (`take_points`).
    pub points: bool,
    /// Decodes made ahead of their turn ([`Hearing::ahead`]).
    ahead: HashMap<Try, Ahead>,
    /// [`Hearing::take_behind`].
    behind: Option<i64>,
    /// droidHPSDR: while an answer is waited for: when it must have begun ([`Hearing::answer`]).
    decide_at: Option<f64>,
}

/// The open end of a kept span of samples: everything from its start on.
const KEEP_TO_END: i64 = i64::MAX;

/// The best decode of a frame so far: a CRC-good one ends the search; until then the first
/// that decoded at all, with its detection and start.
#[derive(Default)]
struct Best {
    frame: Option<DspFrame>,
    info: Option<Info>,
    start: Option<i64>,
}

impl Best {
    fn good(&self) -> bool {
        self.frame.as_ref().is_some_and(|f| f.frame.crc_ok)
    }

    /// Takes a decode from `start`: a CRC-good one, or any while none is held.
    fn offer(&mut self, f: Option<DspFrame>, inf: Info, start: i64) {
        let ok = f.as_ref().is_some_and(|f| f.frame.crc_ok);
        if f.is_some() && (self.frame.is_none() || ok) {
            self.frame = f;
            self.info = Some(inf);
            self.start = Some(start);
        }
    }
}

/// A decode of [start, end) as a level with a stage's passes, only the samples in `.4` (input
/// positions) of the audio left.
type Try = (i64, i64, i32, Stage, Option<(i64, i64)>);

impl Default for Hearing {
    fn default() -> Self {
        Hearing { bw: 2300, set: vara_dsp::table_set::TableSet::Pre2027, frxs: HashMap::new(), book: Book::new(Vec::new()), book_names: Vec::new(), req_book: None, link: None,
                  smoother: Smoother::new(), hint: 0, sp: Spectra::new(), name_slide: 0,
                  weak_links: false, weak: false, blind: Blind::None, blind_after: None,
                  gaps: VecDeque::new(), placed_after: None, due_after: None, last_level: None,
                  req_watch: None, blind_lv: None, blind_names: Vec::new(), weak_now: false,
                  points: false, ahead: HashMap::new(), behind: None, decide_at: None }
    }
}

impl Hearing {
    /// The receiver of `bw`, built (and warmed: one frame per level decoded once) on first use.
    pub fn use_mode(&mut self, bw: u32, warm: bool) {
        self.bw = bw;
        if !self.frxs.contains_key(&bw) {
            let mut f = FrameRx::new(bw, 8, self.set).expect("mode tables");
            f.set_parallel(true);
            if warm {
                warm_rx(&mut f);
            }
            self.frxs.insert(bw, f);
        }
    }

    fn frx(&mut self) -> &mut FrameRx {
        let bw = self.bw;
        self.use_mode(bw, true);
        let points = self.points;
        let f = self.frxs.get_mut(&bw).unwrap();
        f.points_on = points;
        f
    }

    /// The last good frame's constellation since the last call (while `points`).
    pub fn take_points(&mut self) -> Option<verityrf_modem::constellation::Constellation> {
        let bw = self.bw;
        self.frxs.get_mut(&bw).and_then(|f| f.last_points.take())
    }

    /// A new link: its own S/N smoothing and weak-link state.
    pub fn new_link(&mut self) {
        self.smoother.reset();
        self.weak = false;
        self.blind = Blind::None;
        self.blind_after = None;
        self.req_watch = None;
        self.gaps.clear();
        self.placed_after = None;
        self.due_after = None;
        self.last_level = None;
    }

    /// The link's message book: `msgs` (name, tones), names as matched.
    pub fn set_book(&mut self, msgs: Vec<(HeardName, Vec<Vec<usize>>)>) {
        let reqs: Vec<(HeardName, Vec<Vec<usize>>)> =
            msgs.iter().filter(|m| crate::runner::is_connect_request(&m.0.msg)).cloned().collect();
        self.req_book = (!reqs.is_empty()).then(|| {
            (reqs.iter().map(|m| m.0.clone()).collect(), Book::new(reqs.into_iter().map(|(n, t)| (n.to_string(), t)).collect()))
        }).map(|(n, b)| (b, n));
        self.book_names = msgs.iter().map(|m| m.0.clone()).collect();
        self.book = Book::new(msgs.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
    }

    /// Exchange the book with its connect requests alone (and back).
    fn swap_req_book(&mut self) {
        if let Some((b, n)) = self.req_book.as_mut() {
            std::mem::swap(&mut self.book, b);
            std::mem::swap(&mut self.book_names, n);
        }
    }

    /// The book's message written `name`: its index.
    fn book_index(&self, name: &str) -> Option<usize> {
        self.book.names.iter().position(|n| n == name)
    }

    fn book_len(&self, name: &str) -> Option<i64> {
        self.book_index(name).map(|i| self.book.length(i) as i64)
    }

    // --- block levels ------------------------------------------------------------------------

    /// End (sample) of the last block over the threshold in [a, b), else `a`.
    pub fn last_loud<E: Ear>(&self, ear: &E, a: i64, b: i64) -> i64 {
        let c = ear.core();
        let thr = c.threshold();
        let hi = b.div_euclid(B).min(c.rms.len() as i64);
        let mut k = hi - 1;
        while k >= a.div_euclid(B) {
            if c.rms.get(k) >= thr {
                return (k + 1) * B;
            }
            k -= 1;
        }
        a
    }

    /// Where the level of a burst whose energy began at `on` and ended at `end` steps up from
    /// a weaker lead (a transmitter keyed before its audio comes): the block, within `LEAD_MAX`
    /// of `on`, after which the mean level (dB) of the next `LEAD_AFTER` blocks is highest over
    /// the mean of the blocks from `on` to it, when that is at least `LEAD_DB` and so is the
    /// step from the `LEAD_EDGE` blocks before it to the `LEAD_EDGE` from it, the lead is at
    /// least `LEAD_MIN` long and a frame of one of the lengths `lens` fits from it to `end`
    /// (`FADE_IN` short of it, unless the energy goes on to what is in, to `LEAD_TAIL` past
    /// it). None when there is no such step.
    fn lead_step<E: Ear>(&self, ear: &E, on: i64, end: i64, lens: &[i64]) -> Option<i64> {
        let c = ear.core();
        let k0 = on.div_euclid(B);
        let k_end = end.div_euclid(B).min(c.rms.len() as i64);
        if k0 < 0 || k_end - k0 < LEAD_MIN / B + LEAD_AFTER {
            return None;
        }
        let db: Vec<f64> = (k0..k_end).map(|k| 20.0 * c.rms.get(k).max(1e-10).log10()).collect();
        let mut best: Option<(f64, i64)> = None;
        let mut sum = db[..(LEAD_MIN / B) as usize].iter().sum::<f64>();
        for i in (LEAD_MIN / B) as usize..=((LEAD_MAX / B) as usize).min(db.len() - LEAD_AFTER as usize) {
            let lead = sum / i as f64;
            let after = db[i..i + LEAD_AFTER as usize].iter().sum::<f64>() / LEAD_AFTER as f64;
            if best.is_none_or(|(d, _)| after - lead > d) {
                best = Some((after - lead, k0 + i as i64));
            }
            sum += db[i];
        }
        // the audio comes at once: the step within LEAD_EDGE blocks either side (a fade is slower)
        let edge = |k: i64| {
            let i = (k - k0) as usize;
            let e = LEAD_EDGE as usize;
            db[i..i + e].iter().sum::<f64>() / e as f64 - db[i - e..i].iter().sum::<f64>() / e as f64
        };
        // an end still to come (the energy goes on to what is in) fits any length
        let open = end >= c.n - QUIET_FRAME * B;
        best.filter(|&(d, k)| d >= LEAD_DB && edge(k) >= LEAD_DB).map(|(_, k)| k * B)
            .filter(|&s| lens.iter().any(|&l| end - s <= l + LEAD_TAIL && (open || end - s >= l - FADE_IN)))
    }

    /// Share of the blocks in [a, b) over the threshold.
    pub fn loud_frac<E: Ear>(&self, ear: &E, a: i64, b: i64) -> f64 {
        let c = ear.core();
        let thr = c.threshold();
        let (k0, k1) = (a.div_euclid(B), b.div_euclid(B).min(c.rms.len() as i64));
        let loud = (k0..k1).filter(|&k| c.rms.get(k) >= thr).count();
        loud as f64 / (k1 - k0).max(1) as f64
    }

    /// Blocks of quiet at the end of what is in, counting back to `frm`.
    pub fn quiet_blocks<E: Ear>(&self, ear: &E, frm: i64) -> i64 {
        let c = ear.core();
        let thr = c.threshold();
        let mut n = 0;
        let mut k = c.rms.len() as i64 - 1;
        while k >= frm.div_euclid(B) {
            if c.rms.get(k) >= thr {
                break;
            }
            n += 1;
            k -= 1;
        }
        n
    }

    /// The first sample of the first quiet block from the one holding `from`.
    pub fn quiet_from<E: Ear>(&self, ear: &E, from: i64) -> i64 {
        let c = ear.core();
        let thr = c.threshold();
        let mut k = from.div_euclid(B);
        while k < c.rms.len() as i64 && c.rms.get(k) >= thr {
            k += 1;
        }
        k * B
    }

    /// QUIET_CONTROL quiet blocks in a row, the first after block a / B and at or before block
    /// b / B (only blocks that are in).
    /// Whether the [`QUIET_CONTROL`] blocks before the one holding sample `o` are under the
    /// threshold (a burst starts at `o`, not a louder moment of a sound going on).
    fn quiet_before<E: Ear>(&self, ear: &E, o: i64) -> bool {
        let c = ear.core();
        let thr = c.threshold();
        let k = o.div_euclid(B);
        (k - QUIET_CONTROL..k).all(|b| b < 0 || b >= c.rms.len() as i64 || c.rms.get(b) < thr)
    }

    fn quiet_run<E: Ear>(&self, ear: &E, a: i64, b: i64) -> bool {
        let c = ear.core();
        let thr = c.threshold();
        let n = c.n.div_euclid(B).min(c.rms.len() as i64);
        let mut run = 0;
        for k in a.div_euclid(B) + 1..n.min(b.div_euclid(B) + QUIET_CONTROL) {
            run = if c.rms.get(k) < thr { run + 1 } else { 0 };
            if run >= QUIET_CONTROL {
                return true;
            }
        }
        false
    }

    /// The onset of a burst after a blip at `on`: at most BLIP_BLOCKS over the threshold, then
    /// QUIET_CONTROL quiet blocks or more, then a block over it further than the alignments
    /// reach past `on`.
    fn after_blip<E: Ear>(&self, ear: &E, on: i64) -> Option<i64> {
        let c = ear.core();
        let thr = c.threshold();
        let n = c.n.div_euclid(B).min(c.rms.len() as i64);
        let (mut loud, mut quiet) = (0, 0);
        for k in on.div_euclid(B)..n {
            if c.rms.get(k) >= thr {
                if quiet >= QUIET_CONTROL {
                    let nxt = c.onset((k - 1) * B);
                    return nxt.filter(|&x| x > on + OFF_LAST);
                }
                loud += 1;
                if loud > BLIP_BLOCKS {
                    return None;
                }
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
        None
    }

    /// The start of the tones of a burst whose energy began at `on` with something else (a
    /// transmitter's keyed noise before its audio): the first of two windows `LEAD_STEP`
    /// apart, each a tone ([`LEAD_TONE`]), searched from `*from` on what is in, up to
    /// `LEAD_MAX` past `on`; `*from` is moved past the windows looked at, and is None once the
    /// tones are found (the search is over). None while not found, and for tones within the
    /// onset's own alignments.
    fn tone_onset<E: Ear>(ear: &E, on: i64, from: &mut Option<i64>, sp: &mut Spectra) -> Option<i64> {
        let n = ear.core().n;
        let hi = (n - N as i64 - LEAD_STEP).min(on + LEAD_MAX);
        let start = (*from)?;
        if start > hi {
            return None;
        }
        let x: Vec<f64> = audio(&ear.core(), start, hi + LEAD_STEP + N as i64);
        let mut row = vec![0.0; N / 2 + 1];
        let mut tone = |st: i64| {
            sp.fractions(&x, (st - start) as usize, &mut row);
            tone_share(&row) >= LEAD_TONE
        };
        let mut st = start;
        let mut found = None;
        while st <= hi {
            if tone(st) && tone(st + LEAD_STEP) {
                found = Some(st);
                break;
            }
            st += LEAD_STEP;
        }
        *from = match found {
            Some(_) => None,
            None => Some(st),
        };
        found.filter(|&p| p > on + OFF_LAST)
    }

    // --- listening ---------------------------------------------------------------------------

    /// The next transmission from `req.since` whose onset comes before `req.until`: a control
    /// burst named, or (with `req.frames`) a frame decoded; None when nothing came or `abort`.
    pub fn hear<E: Ear>(&mut self, ear: &E, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        let busy = Busy::new(ear);
        let got = if req.reply && req.after.is_some() && !req.frames { self.answer(&busy, req, abort) }
            else { self.listen(&busy, req, abort) };
        self.behind = Some(busy.most());
        got
    }

    /// How far the last `hear` fell behind its input at the most (the input that came in while
    /// it worked between two waits), samples.
    pub fn take_behind(&mut self) -> Option<i64> {
        self.behind.take()
    }

    /// droidHPSDR: the answer to a connect request, or to any of the caller's bursts that only a control burst can answer
    /// (`HearRequest::reply`; a listener looks in short slices, which end anywhere). As VARA (measured
    /// 2026-12-30: 2.65 s from call to call, whatever the noise) this station decides at the window's end: an answer that
    /// has begun is heard out, else it goes on. Before, any sound over the onset level was heard out first: the calls came
    /// 2.7 to 5 s apart, and a link being set up stood still for up to 12 s.
    /// A connect request's window is long enough for [`BEGUN_TONES`] of an answer in time; the others end when it must start.
    fn answer<E: Ear>(&mut self, ear: &E, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        let call = req.blind_deadline.is_some();
        self.decide_at = Some(req.until + if call { 0.0 } else { (BEGUN_TONES * N + N / 2) as f64 / RATE as f64 });
        let got = self.listen(ear, req, abort);
        self.decide_at = None;
        if got.is_some() || abort() {
            return got;
        }
        let (at, score) = self.answer_begun(ear, req.after?, call)?;
        log::debug!("an answer has begun at {at}, score {score:.2}");
        match self.name(ear, at, abort) {
            Some(Named::Control(h)) => Some(h),
            _ => None,
        }
    }

    /// Where one of the connect responses (`call`), or any control burst of this link, began after sample `after`, by its tones so far ([`BEGUN_TONES`] at least): the
    /// best start on a grid of an eighth of a tone, and the share of the power in its tones.
    fn answer_begun<E: Ear>(&mut self, ear: &E, after: i64, call: bool) -> Option<(i64, f64)> {
        let names = Blind::Responses.names(&self.book, &self.book_names, self.bw);
        let seqs: Vec<Vec<[usize; 2]>> = self.book.names.iter().zip(&self.book.seqs).filter(|(n, _)| !call || names.contains(n)).map(|(_, t)| t.clone()).collect();
        const STEP: usize = N / 8;
        let a = after.max(0);
        let x: Vec<f64> = {
            let c = ear.core();
            c.buf.slice(a, c.n).into_iter().map(|v| v as f64).collect()
        };
        if x.len() < BEGUN_TONES * N {
            return None;
        }
        let rows: Vec<Vec<f64>> = (0..=(x.len() - N) / STEP).map(|i| {
            let mut row = vec![0.0; N / 2 + 1];
            self.sp.fractions(&x, i * STEP, &mut row);
            row
        }).collect();
        let mut best: Option<(i64, f64)> = None;
        for first in 0..rows.len() {
            let tones = (rows.len() - 1 - first) / 8 + 1;
            if tones < BEGUN_TONES {
                break;
            }
            for t in &seqs {
                let k = tones.min(t.len());
                for shift in -matcher::SHIFTS..=matcher::SHIFTS {
                    let mut heard = 0;
                    let sum: f64 = (0..k).map(|s| {
                        let row = &rows[first + 8 * s];
                        let share = t[s].iter().filter(|&&b| b > 0).map(|&b| {
                            let bb = (b as i64 + shift as i64).clamp(1, (N / 2 - 1) as i64) as usize;
                            // off frequency a tone lies in two bins, as the matcher takes it
                            if shift == 0 { row[bb] } else { row[bb] + row[bb + 1] }
                        }).sum::<f64>();
                        heard += (share >= BEGUN_SCORE / 2.0) as usize;
                        share
                    }).sum();
                    let score = sum / k as f64;
                    // half the tones at least, not a few with all the power: a steady carrier has that (static takes some of a real one's)
                    if score >= BEGUN_SCORE && heard * 2 >= k && best.is_none_or(|b| score > b.1) {
                        best = Some((a + (first * STEP) as i64, score));
                    }
                }
            }
        }
        best
    }

    fn listen<E: Ear>(&mut self, ear: &E, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        let mut lim = req.until;
        let mut since = req.since.unwrap_or(0);
        let on;
        let st = req.state;
        let in_states = |set: &[ListenerState]| st.is_some_and(|s| set.contains(&s));
        let blind_sel = if req.blind != Blind::None { req.blind } else { self.blind };
        self.weak_now = req.weak || self.weak;
        self.blind_lv = None;
        self.blind_names = if self.weak_links { blind_sel.names(&self.book, &self.book_names, self.bw) } else { Vec::new() };
        if !self.blind_names.is_empty() {
            if let Some(after) = req.after {
                let span = if self.weak_now { weak::BLIND_SPAN_WEAK } else { weak::BLIND_SPAN };
                self.blind_lv = Some(BlindLv::new(after, span));
            }
        }
        use ListenerState::{Data, Linking, Listen, Pending};
        if req.after.is_some() {
            self.due_after = req.after;
        }
        let n = ear.core().n;
        if self.due_after.is_some_and(|a| n - a > DUE_SPAN) {
            self.due_after = None;
        }
        // a frame waited for on a link made under the noise has no energy onset either
        let blind_frame_due = |me: &Self| me.weak_now && in_states(&[Pending, Linking, Data]) && !req.sending
            && req.after.is_some() && me.blind_after != req.after;
        loop {
            let mut o = None;
            if !req.frames {
                let n = ear.core().n;
                since = since.max(n - (LISTEN_BEHIND * RATE as f64) as i64);
            }
            while ear.now() < lim {
                if abort() {
                    return None;
                }
                if in_states(&[Listen]) || (self.weak_links && in_states(&[Pending, Linking])) {
                    if let Some(h) = self.watch_request(ear, since) {
                        return Some(h);
                    }
                } else {
                    self.req_watch = None;
                    if st == Some(ListenerState::Done) && self.weak {
                        self.weak = false;
                        self.blind = Blind::None;
                    }
                }
                o = ear.core().onset(since);
                if o.is_some() {
                    break;
                }
                if let Some(h) = self.placed(ear, req, false, None) {
                    return Some(h);
                }
                if self.blind_lv.is_some() && ear.core().rms.len() % BLIND_NAME_EVERY == 0 {
                    if let Some(h) = self.blind_name(ear) {
                        return Some(h);
                    }
                }
                let n = ear.core().n;
                ear.wait(n + B, 0.05);
            }
            if o.is_none() && req.frames && blind_frame_due(self) {
                self.blind_after = req.after;
                if let Some(h) = self.blind_frame(ear, req.after.unwrap(), req, abort) {
                    return Some(h);
                }
            }
            let Some(o) = o else {
                if self.blind_lv.is_some() {
                    // the rest of its alignments
                    let lv = self.blind_lv.as_ref().unwrap();
                    let mut t_end = ear.now() + lv.offsets.len() as f64 * weak::BLIND_STEP as f64 / RATE as f64
                        + (weak::BLIND_LEN * N) as f64 / RATE as f64;
                    if let Some(d) = req.blind_deadline {
                        t_end = t_end.min(d);
                    }
                    while ear.now() < t_end && {
                        let lv = self.blind_lv.as_ref().unwrap();
                        lv.filled[weak::BLIND_LEN - 1] < lv.offsets.len()
                    } {
                        if let Some(h) = self.blind_name(ear) {
                            return Some(h);
                        }
                        let n = ear.core().n;
                        ear.wait(n + B, 0.05);
                    }
                    return self.blind_name(ear);
                }
                return None;
            };
            if self.blind_lv.is_some() {
                if let Some(h) = self.blind_name(ear) {
                    return Some(h);
                }
            }
            // waiting for calls (a listener's book), only a connect request matters: the burst
            // is named against the requests alone
            let requests_only = st == Some(Listen) && self.req_book.is_some();
            if requests_only && self.req_watch.is_some() && !self.quiet_before(ear, o) {
                // no quiet before it: the onset is inside a longer sound (voice, other
                // traffic), not a burst's start; a request inside it is the request watch's
                since = o + B;
                continue;
            }
            if requests_only {
                self.swap_req_book();
            }
            let named = self.name(ear, o, abort);
            if requests_only {
                self.swap_req_book();
            }
            if let Some(Named::Control(h)) = named {
                return Some(h);
            }
            if self.blind_lv.is_some() {
                if let Some(h) = self.blind_name(ear) {
                    return Some(h);
                }
            }
            if matches!(named, Some(Named::Frame)) && req.frames {
                on = o.max(self.name_slide);
                break;
            }
            if named.is_none() && self.expected(req).is_some_and(|(_, e)| o > e - FADE_IN && o < e + GAP_MAX) {
                // nothing named inside the due frame: its onsets are its own louder parts
                if let Some(h) = self.placed(ear, req, true, Some(o)) {
                    return Some(h);
                }
            }
            // nothing named: slide on past the last matcher's onset
            since = o.max(self.name_slide) + OFF_LAST + 1;
            // droidHPSDR: where only a control burst can come nothing is added (`answer` decides at the window's end); else there
            // is always something over the onset level on a noisy band: `UNNAMED` more at the most, `UNNAMED_CONTROL` where no frame can
            // come (a listener's); only while waiting for calls, with no link, there's nothing to go on to
            if self.decide_at.is_none() {
                lim = lim.max(ear.now() + 0.2);
                let more = if req.frames { UNNAMED } else { UNNAMED_CONTROL };
                if (req.after.is_some() || st.is_some_and(|s| s != Listen)) && ear.now() >= req.until + more {
                    lim = f64::NEG_INFINITY;
                }
            }
        }
        let res = self.frame(ear, on, req);
        let good = matches!(&res, Heard::Frame { frame: Some(f), .. } if f.crc_ok);
        if let (true, Some(a), Heard::Frame { b0, frame: Some(f), .. }) = (good && Self::due(req), self.due_after, &res) {
            self.last_level = Some(f.level);
            let g = b0 - a;
            if (0..GAP_MAX).contains(&g) {
                self.gaps.push_back(g);
                if self.gaps.len() > GAPS_KEPT {
                    self.gaps.pop_front();
                }
            }
        }
        if !good && blind_frame_due(self) {
            // under the noise an onset is as often the noise's: the expected place too
            self.blind_after = req.after;
            if let Some(h) = self.blind_frame(ear, req.after.unwrap(), req, abort) {
                return Some(h);
            }
        }
        Some(res)
    }

    /// A connect request under the noise, searched while listening (the request watch).
    fn watch_request<E: Ear>(&mut self, ear: &E, since: i64) -> Option<Heard> {
        let n = ear.core().n;
        let start = since.max(n - (LISTEN_BEHIND * RATE as f64) as i64);
        let stale = self.req_watch.as_ref()
            .is_none_or(|w| w.reach() < start - 2 * N as i64);
        if stale {
            let names: Vec<String> = self.book.names.iter().zip(&self.book_names)
                .filter(|(_, h)| crate::runner::is_connect_request(&h.msg))
                .map(|(n, _)| n.clone()).collect();
            if names.is_empty() {
                return None; // (a caller's own receiver: no requests to name)
            }
            self.req_watch = Some(RequestWatch::new(&self.book, &names, start));
        }
        let audio = |a: i64, b: i64| audio(&ear.core(), a, b);
        let (name, v, b0) = self.req_watch.as_mut().unwrap().update(&mut self.sp, &audio, n)?;
        let len = self.book_len(&name).unwrap_or(0);
        // under the matcher's bar: the link's frames will be under the noise too
        self.weak = self.weak_links && v < matcher::THRESHOLD;
        log::debug!("request watch: {name} score {v:.3} weak {}", self.weak);
        if self.weak {
            // and so will its control bursts: named by their tones alone after each of this
            // station's
            self.blind = Blind::CallerF01;
        }
        let name = self.book_names[self.book_index(&name)?].clone();
        Some(Heard::Control { name, start: b0, end: b0 + len * N as i64, score: round_to(v, 3), blind: true, reading: None })
    }

    /// The tone-only naming of this window's expected answers, on what is in.
    fn blind_name<E: Ear>(&mut self, ear: &E) -> Option<Heard> {
        let n = ear.core().n;
        let audio = |a: i64, b: i64| audio(&ear.core(), a, b);
        let lv = self.blind_lv.as_mut()?;
        lv.update(&mut self.sp, &audio, n);
        let (name, v, b0, b1, _rival) = lv.name(&self.book, &self.blind_names, self.weak_now)?;
        let name = self.book_names[self.book_index(&name)?].clone();
        Some(Heard::Control { name, start: b0, end: b1, score: round_to(v, 3), blind: true, reading: None })
    }

    /// A data frame of the other station's may be due: the receive machine waits for one (data
    /// state), not sending.
    fn due(req: &HearRequest) -> bool {
        req.frames && !req.sending && req.state == Some(ListenerState::Data)
    }

    /// (this station's last burst's end, where the due frame starts): that end plus the median
    /// start of the link's last good frames after its bursts.
    fn expected(&self, req: &HearRequest) -> Option<(i64, i64)> {
        if !Self::due(req) || self.gaps.is_empty() {
            return None;
        }
        let a = self.due_after?;
        let mut g: Vec<i64> = self.gaps.iter().copied().collect();
        g.sort_unstable();
        Some((a, a + g[g.len() / 2]))
    }

    /// The end of a burst from `e` on: the last block over `PLACE_END` of the onset level,
    /// followed by `QUIET_FRAME` blocks under it (None: not ended by what is in).
    fn quiet_end<E: Ear>(&self, ear: &E, e: i64, share: f64) -> Option<i64> {
        let c = ear.core();
        let thr = share * c.threshold();
        let hi = c.rms.len() as i64;
        let mut k = hi - 1;
        while k >= e.div_euclid(B) {
            if c.rms.get(k) >= thr {
                return (hi - 1 - k >= QUIET_FRAME).then_some((k + 1) * B);
            }
            k -= 1;
        }
        None
    }

    /// The due frame decoded where it must start, once its audio is in, when no onset gave it:
    /// a receiver whose AGC holds its signals near its own noise (the noise loud right after
    /// this station's transmission, the frames 3-7 dB over it) gives frames with no onset or an
    /// onset inside them. Tried once per burst of this station's: the levels its length fits (the
    /// preferred first), each at `PLACE_AROUND` the expected start, within `PLACE_BUDGET`.
    fn placed<E: Ear>(&mut self, ear: &E, req: &HearRequest, wait: bool, on: Option<i64>) -> Option<Heard> {
        let (a, e) = self.expected(req)?;
        if self.placed_after == Some(a) || req.pair || req.levels.is_empty() {
            return None;
        }
        let lens: HashMap<i32, i64> = {
            let frx = self.frx();
            req.levels.iter().map(|&l| (l, 4 * frx.lengths[&(l as usize)] as i64)).collect()
        };
        let minlen = *lens.values().min().unwrap();
        let longest = *lens.values().max().unwrap();
        let ready = |me: &Self| {
            let n = ear.core().n;
            // the quiet under PLACE_END of the onset level after it (a receiver's AGC held
            // down after a signal), else under the onset level once most of a frame is in
            let end = me.quiet_end(ear, e, PLACE_END).filter(|&x| x - e >= minlen * 6 / 10)
                .or_else(|| me.quiet_end(ear, e, 1.0).filter(|&x| x - e >= minlen * 85 / 100));
            (n >= e + minlen && (end.is_some() || n >= e + longest + FRAME_TAIL), end)
        };
        let (mut ok, mut end) = ready(self);
        while wait && !ok && ear.core().n < e + longest + FRAME_TAIL {
            let n = ear.core().n;
            ear.wait(n + B, 0.05);
            (ok, end) = ready(self);
        }
        if !ok {
            return None;
        }
        self.placed_after = Some(a);
        let going_on = {
            let c = ear.core();
            c.rms.len() > 0 && c.rms.get(c.rms.len() as i64 - 1) >= c.threshold()
        };
        if end.map_or(going_on, |x| x - e > longest * 13 / 10) {
            return None; // longer than a frame: two in one transmission
        }
        // the levels its length fits (several share a length), the nearest the link's last
        // level first, the preferred before them
        let mut order: Vec<i32> = req.levels.clone();
        if let Some(x) = end {
            let best = order.iter().map(|l| (lens[l] - (x - e)).abs()).min().unwrap();
            order.retain(|l| (lens[l] - (x - e)).abs() <= best + PLACE_FIT);
        }
        let near = self.last_level.unwrap_or(*req.levels.last().unwrap());
        order.sort_by_key(|&l| ((l - near).abs(), -l));
        for p in [req.recent, req.prefer].into_iter().flatten() {
            if lens.contains_key(&p) {
                order.retain(|&l| l != p);
                order.insert(0, p);
            }
        }
        order.truncate(PLACE_LEVELS);
        let t0 = ear.now();
        let mut tried = Vec::new();
        // an onset near the expected start is the better place
        let mut starts: Vec<i64> = on.filter(|&o| (o - e).abs() <= FADE_IN).into_iter().collect();
        for d in PLACE_AROUND {
            if starts.iter().all(|&x| (x - (e + d)).abs() > PLACE_SAME) {
                starts.push(e + d);
            }
        }
        self.ahead.clear();
        let mut tries: Vec<Try> = starts.iter().flat_map(|&st| order.iter().map(move |&l| (st, l)))
            .map(|(st, l)| (st, st + lens[&l] + FRAME_TAIL, l, Stage::Cheap, None)).collect();
        // PSK levels are not tried on an OFDM burst (its family from the first try's span)
        let mut family_known = !self.psk_and_ofdm(&order);
        let mut k = 0;
        while k < tries.len() {
            let (st, b1, l, _, _) = tries[k];
            {
                let n = ear.core().n;
                if n < b1 {
                    ear.wait(b1, (b1 - n) as f64 / RATE as f64 + 0.1);
                }
                if !family_known {
                    family_known = true;
                    if self.ofdm_burst(ear, st, b1 - FRAME_TAIL) {
                        let mut pairs: Vec<(i64, i32)> = tries[k..].iter().map(|t| (t.0, t.2)).collect();
                        self.drop_psk(&mut pairs, true);
                        tries = tries[..k].iter().copied()
                            .chain(tries[k..].iter().copied().filter(|t| pairs.contains(&(t.0, t.2)))).collect();
                        if k >= tries.len() {
                            break;
                        }
                        continue;
                    }
                }
                if k > 0 {
                    // the first failed: the next ones at once
                    self.ahead(ear, &tries[k..], None);
                }
                let (f, inf) = self.decode(ear, st, b1, l, Stage::Cheap, None);
                tried.push(l);
                if let Some(f) = f.filter(|f| f.frame.crc_ok) {
                    self.last_level = Some(l);
                    let snr = match inf.reading {
                        Some(r) => Some(round_to(self.smoother.update(r), 2)),
                        None => Some(self.energy_snr(ear, st, st + lens[&l])),
                    };
                    log::debug!("placed frame L{l} at {:.3} s after this station's burst", (st - a) as f64 / RATE as f64);
                    return Some(Heard::Frame { frame: Some(rx_frame(&f)), b0: st, b1: end.unwrap_or(st + lens[&l]).max(st + lens[&l]),
                                               onset: None, snr, tried, short: None, pair: None });
                }
                if ear.now() - t0 > PLACE_BUDGET {
                    log::debug!("placed frame: none {tried:?}");
                    return None;
                }
            }
            k += 1;
        }
        log::debug!("placed frame: none {tried:?}");
        None
    }

    /// The expected frame with no energy onset: decoded (every stage, a bounded time at each
    /// place) at BLIND_FRAME_AT after this station's burst's end, at the preferred level and the
    /// next FSK one.
    fn blind_frame<E: Ear>(&mut self, ear: &E, after: i64, req: &HearRequest, abort: &dyn Fn() -> bool)
                           -> Option<Heard> {
        let levels = &req.levels;
        let mut order: Vec<i32> = match req.prefer {
            Some(p) if levels.contains(&p) => {
                let mut v = vec![p];
                v.extend(levels.iter().copied().filter(|&l| l != p));
                v
            }
            _ => levels.clone(),
        };
        order.retain(|&l| l <= weak::BLIND_FRAME_TOP);
        order.truncate(2);
        let mut t_stop: Option<f64> = None;
        let mut tried = Vec::new();
        for g in weak::BLIND_FRAME_AT {
            let st = after + (g * RATE as f64) as i64;
            for &l in &order {
                let n = 4 * self.frx().lengths[&(l as usize)] as i64;
                while ear.core().n < st + n + (0.25 * RATE as f64) as i64 {
                    if abort() {
                        return None;
                    }
                    let k = ear.core().n;
                    ear.wait(k + B, 0.05);
                }
                match t_stop {
                    None => t_stop = Some(ear.now() + weak::BLIND_FRAME_BUDGET),
                    Some(t) if ear.now() > t => return None,
                    _ => {}
                }
                let (f, inf) = self.decode(ear, st, st + n + FRAME_TAIL, l, Stage::All, Some(weak::BLIND_FRAME_LIMIT));
                tried.push(l);
                if let Some(f) = f.filter(|f| f.frame.crc_ok) {
                    let snr = inf.reading.map(|r| round_to(self.smoother.update(r), 2));
                    return Some(Heard::Frame { frame: Some(rx_frame(&f)), b0: st, b1: st + n, onset: None, snr,
                                               tried, short: None, pair: None });
                }
            }
        }
        log::debug!("blind frame: none {tried:?}");
        None
    }

    /// Name a control burst from onset `on`, or say it is something longer.
    fn name<E: Ear>(&mut self, ear: &E, on: i64, abort: &dyn Fn() -> bool) -> Option<Named> {
        let t_on = ear.now();
        let offs = offsets();
        let mut lvs = vec![Lv::new(&self.book, on, &offs, self.hint)];
        self.name_slide = on;
        let mut res: Option<Decision> = None;
        let mut named = 0usize;
        let mut lead_from = Some(on.max(0));
        loop {
            if abort() {
                return None;
            }
            if self.blind_lv.is_some() && res.is_none() && {
                let c = ear.core();
                let k0 = on.div_euclid(B);
                let top = (k0..k0 + 20).filter(|&k| k >= 0 && k < c.rms.len() as i64)
                    .map(|k| c.rms.get(k)).fold(0.0f64, f64::max);
                top < weak::BLIND_LOUD * c.threshold()
            } && !lvs[named].lv.history.iter().rev().take(3).any(|h| h.3 >= 0.3)
            {
                // a noise onset must not hold up the tone-only naming; a burst the matcher is
                // already scoring well is left to it
                if let Some(h) = self.blind_name(ear) {
                    return Some(Named::Control(h));
                }
            }
            for m in lvs.iter_mut() {
                m.sync(ear, &mut self.sp);
                m.update(ear, &mut self.sp);
            }
            if res.is_none() {
                for (i, m) in lvs.iter_mut().enumerate() {
                    res = m.decide(&mut self.hint);
                    if res.is_some() {
                        named = i;
                        break;
                    }
                }
            } else if lvs.len() > 1 {
                // until the decision is confirmed, a better one from another onset's alignments
                for (i, m) in lvs.iter_mut().enumerate() {
                    if i != named {
                        if let Some(d) = m.decide(&mut self.hint).filter(|d| d.score > res.unwrap().score) {
                            res = Some(d);
                            named = i;
                        }
                    }
                }
            }
            if res.is_none() && lvs.len() < 3 && lead_from.is_some() {
                // tones that start well past the energy onset: aligned from where they start
                if let Some(t) = Self::tone_onset(ear, on, &mut lead_from, &mut self.sp) {
                    if lvs.iter().all(|m| (t - m.lv.onset).abs() > OFF_LAST) {
                        lvs.push(Lv::new(&self.book, t, &offs, self.hint));
                    }
                }
            }
            if res.is_none() && lvs.len() < 3 {
                let last = lvs.last().unwrap().lv.onset;
                if let Some(nxt) = self.after_blip(ear, last) {
                    lvs.push(Lv::new(&self.book, nxt, &offs, self.hint));
                    self.name_slide = nxt;
                }
            }
            if let Some(d) = res {
                if lvs[named].lv.longer_than > 0 && d.score < LONGER_SCORE {
                    // not sure enough for a burst that went on past a message: judged again
                    // as more alignments come in, then on the longer messages
                    let late = ear.core().n - lvs.last().unwrap().lv.onset > LONGEST_CONTROL + 8 * B
                        || ear.now() - t_on > 5.0;
                    let lv = &mut lvs[named].lv;
                    let all_in = late || lv.filled.iter().all(|&f| f == lv.offsets.len());
                    if all_in && !lv.reject() {
                        return Some(Named::Frame);
                    }
                    if !all_in {
                        lv.undecide();
                    }
                    res = None;
                    continue;
                }
                if ear.core().n >= d.end + (QUIET_CONTROL + 1) * B {
                    // the burst must end about where the message does
                    if self.quiet_run(ear, d.end, d.end + QUIET_SPAN) {
                        let name = self.book_names[d.name].clone();
                        let reading = self.control_reading(ear, &name, d.start);
                        if !reading_accepted(&name, reading) {
                            // too many missed tone slots: not heard
                            log::debug!("{name} rejected: {:?} missed tone slots", reading.map(|r| r.1));
                            return None;
                        }
                        return Some(Named::Control(Heard::Control {
                            name,
                            start: d.start,
                            end: d.end,
                            score: round_to(d.score, 3),
                            blind: false,
                            reading,
                        }));
                    }
                    if ear.core().n > d.end + QUIET_SPAN + QUIET_CONTROL * B {
                        // the burst goes on past the message: a longer message, else a frame
                        if !lvs[named].lv.reject() {
                            return Some(Named::Frame);
                        }
                        res = None;
                    }
                }
            }
            if res.is_none() && self.decide_at.is_some_and(|t| ear.now() >= t) {
                return None; // droidHPSDR: `answer` looks whether one has begun
            }
            let last_on = lvs.last().unwrap().lv.onset;
            let n = ear.core().n;
            if res.is_none()
                && (lvs.iter().all(|m| m.lv.done) || n - last_on > LONGEST_CONTROL + 8 * B || ear.now() - t_on > 5.0)
            {
                if !lvs.iter().all(|m| m.lv.done) && ear.now() - t_on <= 5.0 {
                    // out of time for the last alignments: the other shifts on what is in
                    for (i, m) in lvs.iter_mut().enumerate() {
                        if !m.lv.done {
                            res = m.finish(&mut self.hint);
                            if res.is_some() {
                                named = i;
                                break;
                            }
                        }
                    }
                    if res.is_some() {
                        continue;
                    }
                }
                // every alignment seen and nothing named: a frame if its energy lasted
                let n = ear.core().n;
                let loud = self.last_loud(ear, last_on, n);
                return if loud - last_on > LONGEST_CONTROL / 2 { Some(Named::Frame) } else { None };
            }
            if res.is_some() && ear.now() - t_on > 5.0 {
                return Some(Named::Frame);
            }
            let n = ear.core().n;
            ear.wait(n + B, 0.05);
        }
    }

    /// A control burst named in [a, b) of what is already in: each burst there that starts
    /// after a quiet spell and lasts no longer than a control burst, named from its own onset
    /// (at most `tries` of them).
    pub fn name_span<E: Ear>(&mut self, ear: &E, a: i64, b: i64, mut tries: u32) -> Option<Heard> {
        let (thr, rms) = {
            let c = ear.core();
            let nr = c.rms.len() as i64;
            (c.threshold(), c.rms.slice(0, nr))
        };
        let nr = rms.len() as i64;
        let n = (ear.core().n.div_euclid(B)).min(nr).min(b.div_euclid(B) + 1);
        let mut k = a.div_euclid(B).max(0);
        let mut quiet = QUIET_CONTROL;
        let offs = offsets();
        while k < n && tries > 0 {
            if rms[k as usize] < thr {
                quiet += 1;
                k += 1;
                continue;
            }
            if quiet < QUIET_CONTROL {
                k += 1;
                continue;
            }
            // a burst from block k: its length to the next quiet spell
            let (mut e, mut q) = (k, 0);
            while e < nr && q < QUIET_CONTROL && (e - k) * B <= LONGEST_CONTROL + 20 * B {
                q = if rms[e as usize] < thr { q + 1 } else { 0 };
                e += 1;
            }
            quiet = q;
            if (e - k) * B > LONGEST_CONTROL + 20 * B {
                k = e;
                continue;
            }
            tries -= 1;
            let Some(on) = ear.core().onset(((k - 1) * B).max(0)) else { break };
            let mut lv = Lv::new(&self.book, on, &offs, self.hint);
            lv.sync(ear, &mut self.sp);
            lv.update(ear, &mut self.sp);
            if let Some(d) = lv.decide(&mut self.hint) {
                if self.quiet_run(ear, d.end, d.end + QUIET_SPAN) {
                    let name = self.book_names[d.name].clone();
                    let reading = self.control_reading(ear, &name, d.start);
                    if reading_accepted(&name, reading) {
                        return Some(Heard::Control { name, start: d.start, end: d.end, score: round_to(d.score, 3),
                                                     blind: false, reading });
                    }
                    log::debug!("{name} rejected: {:?} missed tone slots", reading.map(|r| r.1));
                }
            }
            k = e;
        }
        None
    }

    /// A named control burst's S/N reading (dB, before smoothing) and its missed tone slots:
    /// on the audio brought on frequency ([`on_frequency`]), the symbol windows placed where
    /// they hold the most tone power (128-sample steps within 512 samples of the named start,
    /// then 32-sample steps within 64), then read REQ_LAG samples late, on the link's tones of
    /// the message. None for a burst not in the link's messages.
    pub fn control_reading<E: Ear>(&self, ear: &E, name: &HeardName, start: i64) -> Option<(f64, usize)> {
        let nm = name.msg;
        let tones = self.link.as_ref()?.message(&nm)?;
        let cls = snr::control_class(&nm, self.bw)?;
        let fam = burst_family(&nm) as usize;
        let lo = (start - 512 - 64 - 4 * N as i64).max(0);
        let hi = start + 512 + 64 + ((tones.len() + 2) * N) as i64;
        let x = on_frequency(audio(&ear.core(), lo, hi), start - lo, &tones, fam, cls);
        let read = |st: i64, lag: i64| snr::control_reading_missed(&x, st - lo, &tones, fam, cls, 0.0, Some(lag), RATE as usize);
        let best = |it: &mut dyn Iterator<Item = i64>| {
            let mut b: Option<(i64, f64)> = None;
            for st in it.filter(|&st| st >= lo) {
                let v = read(st, 0).0;
                if b.is_none_or(|(_, x)| v > x) {
                    b = Some((st, v));
                }
            }
            b.map(|b| b.0)
        };
        let c = best(&mut (start - 512..=start + 512).step_by(128))?;
        let f = best(&mut (c - 64..=c + 64).step_by(32)).unwrap_or(c);
        Some(read(f, REQ_LAG))
    }

    /// The connect request's control-burst S/N reading (dB) for the request `name` named from
    /// `start`: on the audio brought on frequency ([`on_frequency`]), the start whose symbol
    /// windows hold the most tone power (128-sample steps within 640 samples, then 32-sample
    /// steps within 96, unless the time is gone), then the reading with the windows REQ_LAG
    /// samples late. None: no reading (too late, or no such message).
    pub fn request_reading<E: Ear>(&mut self, ear: &E, name: &str, start: i64) -> Option<f64> {
        let nm: Name = name.parse().ok()?;
        let tones = self.link.as_ref()?.message(&nm)?;
        let cls = snr::control_class(&nm, self.bw)?;
        let len = self.book_len(name).unwrap_or(0);
        let t_end = ear.core().time_of(start + len * N as i64);
        if ear.now() - t_end > REQ_DECIDE {
            return None;
        }
        let lo = (start - 640 - 96 - 64).max(0);
        let hi = start + ((tones.len() + 2) * N) as i64;
        let x = on_frequency(audio(&ear.core(), lo, hi), start - lo, &tones, 0, cls);
        let power = |st: i64| {
            if st >= 0 {
                snr::control_reading(&x, st - lo, &tones, 0, cls, 0.0, Some(0), RATE as usize)
            } else {
                -1e9
            }
        };
        let argmax = |it: &mut dyn Iterator<Item = i64>| {
            let mut best: Option<(i64, f64)> = None;
            for st in it {
                let v = power(st);
                if best.is_none_or(|(_, b)| v > b) {
                    best = Some((st, v));
                }
            }
            best.unwrap().0
        };
        let c = argmax(&mut (start - 640..=start + 640).step_by(128));
        let best = if ear.now() - t_end > REQ_DECIDE { c } else { argmax(&mut (c - 96..=c + 96).step_by(32)) };
        Some(snr::control_reading(&x, best - lo, &tones, 0, cls, 0.0, Some(REQ_LAG), RATE as usize))
    }

    // --- frames ------------------------------------------------------------------------------

    /// The time the timing retries of a failed frame may take.
    fn rest_limit(&mut self) -> f64 {
        (REST_LIMIT / self.frx().threads() as f64).max(REST_FLOOR)
    }

    /// Decode the burst [st, b1) as level `l`.
    fn decode<E: Ear>(&mut self, ear: &E, st: i64, b1: i64, l: i32, stage: Stage, limit: Option<f64>)
                      -> (Option<DspFrame>, Info) {
        self.decode_kept(ear, st, b1, l, stage, limit, None)
    }

    /// [`Hearing::decode`] with only the samples in `keep` (input positions) left in the
    /// audio handed to the decoder, the rest set to zero.
    #[allow(clippy::too_many_arguments)]
    fn decode_kept<E: Ear>(&mut self, ear: &E, st: i64, b1: i64, l: i32, stage: Stage, limit: Option<f64>,
                           keep: Option<(i64, i64)>) -> (Option<DspFrame>, Info) {
        let lo = (st - DECODE_PAD).max(0);
        let made = self.ahead.remove(&(st, b1, l, stage, keep));
        let was_ahead = made.is_some();
        let r = match made {
            Some(a) => self.frx().take(a),
            None => {
                let x = Self::try_audio(ear, st, b1, keep);
                let limit = if ear.limits() { limit } else { None };
                self.frx().decode(&x, (st - lo) as usize, (b1 - lo) as usize, &[l as usize], None, stage, limit)
            }
        };
        ear.decoded(stage);
        log::debug!("decode L{l} {stage:?} at {st}..{b1}{}: {:.3} s, crc {:?}, input {} after",
                    if was_ahead { " (made ahead)" } else { "" }, r.1.cpu, r.1.crc,
                    ear.core().n - b1);
        r
    }

    /// Whether `levels` hold both PSK and OFDM levels (a burst's family then decides its tries).
    fn psk_and_ofdm(&mut self, levels: &[i32]) -> bool {
        let t = self.frx().tables;
        let fam = |f: Family| levels.iter().any(|&l| t.level(l as usize).family == f);
        fam(Family::Psk) && fam(Family::Ofdm)
    }

    /// Whether the burst in [a, b) is OFDM by its cyclic guard ([`OFDM_GUARD_CORR`]).
    fn ofdm_burst<E: Ear>(&self, ear: &E, a: i64, b: i64) -> bool {
        let t0 = ear.now();
        let x = audio(&ear.core(), a.max(0), b);
        let g = FrameRx::guard_corr(&x, 0, x.len());
        log::debug!("guard correlation {g:.2} at {a}..{b} ({:.3} s)", ear.now() - t0);
        g >= OFDM_GUARD_CORR
    }

    /// `pairs` without their PSK levels when `ofdm` and another level is left (a PSK decode
    /// of an OFDM burst finds no frame).
    fn drop_psk(&mut self, pairs: &mut Vec<(i64, i32)>, ofdm: bool) {
        if !ofdm {
            return;
        }
        let t = self.frx().tables;
        let psk = |l: i32| t.level(l as usize).family == Family::Psk;
        if pairs.iter().any(|p| !psk(p.1)) {
            pairs.retain(|p| !psk(p.1));
        }
    }

    /// The audio a decode of [st, b1) is handed: `DECODE_PAD` either side, only `keep` left.
    fn try_audio<E: Ear>(ear: &E, st: i64, b1: i64, keep: Option<(i64, i64)>) -> Vec<f64> {
        let lo = (st - DECODE_PAD).max(0);
        let mut x = audio(&ear.core(), lo, b1 + DECODE_PAD);
        if let Some((k0, k1)) = keep {
            for (i, v) in x.iter_mut().enumerate() {
                let at = lo + i as i64;
                if at < k0 || at >= k1 {
                    *v = 0.0;
                }
            }
        }
        x
    }

    /// Decode ahead, at once on the decode pool, the next of `tries` (in the order they will be
    /// taken; half as many as the pool has threads, each decode splitting its own work over
    /// the rest) whose frame is all in, on the audio in now: `decode_kept` hands each out at
    /// its turn (the tries after a CRC-good one are not made). Nothing is decoded ahead when
    /// the receiver has one thread.
    fn ahead<E: Ear>(&mut self, ear: &E, tries: &[Try], limit: Option<f64>) {
        let threads = self.frx().threads();
        if threads < 2 {
            return;
        }
        let n = ear.core().n;
        let todo: Vec<Try> = tries.iter().copied()
            .filter(|t| t.1 <= n && !self.ahead.contains_key(t)).take((threads / 2).max(2)).collect();
        if todo.len() < 2 {
            return;
        }
        let limit = if ear.limits() { limit } else { None };
        let xs: Vec<Vec<f64>> = todo.iter().map(|&(st, b1, _, _, keep)| Self::try_audio(ear, st, b1, keep)).collect();
        let jobs: Vec<Job> = todo.iter().zip(&xs).map(|(&(st, b1, l, stage, _), x)| {
            let lo = (st - DECODE_PAD).max(0);
            Job { x48: x, b0: (st - lo) as usize, b1: (b1 - lo) as usize, level: l as usize, stage,
                  limit: if stage == Stage::Cheap { None } else { limit } }
        }).collect();
        let t0 = ear.now();
        let made = self.frx().decode_ahead(&jobs);
        log::debug!("decoded ahead: {} tries in {:.3} s", made.iter().flatten().count(), ear.now() - t0);
        for (t, m) in todo.into_iter().zip(made) {
            if let Some(a) = m {
                self.ahead.insert(t, a);
            }
        }
    }

    /// The end of a burst from `b0`: the first of `SETUP_GAP` quiet blocks in a row that all lie
    /// within 0.6 of `minlen` from `b0`, waited for until that is known; None when there are none.
    fn setup_burst_end<E: Ear>(&self, ear: &E, b0: i64, minlen: i64) -> Option<i64> {
        let bar = b0 + (0.6 * minlen as f64) as i64;
        loop {
            let (n, found) = {
                let c = ear.core();
                let thr = c.threshold();
                let top = c.n.div_euclid(B).min(c.rms.len() as i64);
                let mut run = 0;
                let mut found = None;
                for k in b0.div_euclid(B) + 1..top {
                    if k * B > bar {
                        break;
                    }
                    run = if c.rms.get(k) < thr { run + 1 } else { 0 };
                    if run >= SETUP_GAP {
                        found = Some((k + 1 - SETUP_GAP) * B);
                        break;
                    }
                }
                (c.n, found)
            };
            if found.is_some() {
                return found;
            }
            if n >= bar + SETUP_GAP * B {
                return None;
            }
            ear.wait(n + B, 0.05);
        }
    }

    /// Wait for a frame's end: QUIET_FRAME quiet blocks, or (`early`: the expected level's
    /// length `elen`) that length in and QUIET_EARLY quiet blocks. True if the latter.
    fn wait_end<E: Ear>(&self, ear: &E, b0: i64, reach: i64, minlen: i64, elen: Option<i64>, early: bool) -> bool {
        while ear.core().n < b0 + reach {
            let q = self.quiet_blocks(ear, b0);
            let n = ear.core().n;
            if q >= QUIET_FRAME && (n - b0) as f64 >= 0.85 * minlen as f64 {
                return false;
            }
            if early {
                let el = elen.unwrap();
                if q >= QUIET_EARLY && n >= b0 + el + EARLY_TAIL && self.last_loud(ear, b0, n) >= b0 + el - EARLY_SLACK {
                    return true;
                }
            }
            let n = ear.core().n;
            ear.wait(n + B, 0.05);
        }
        false
    }

    /// A frame's tries from its energy [b0, end): the levels in the order they are tried, the
    /// (start, level) pairs, and whether it holds two frames.
    fn frame_plan(&self, req: &HearRequest, lens: &HashMap<i32, i64>, starts: &[i64], on: i64, b0: i64, end: i64)
                  -> (Vec<i32>, Vec<(i64, i32)>, bool) {
        let levels = &req.levels;
        let minlen = *lens.values().min().unwrap();
        let longest = *lens.values().max().unwrap();
        let has = |l: Option<i32>| l.is_some_and(|l| levels.contains(&l));
        // the commanded level first, then the others; several possible: the burst's length
        // orders them; the other's own last level, the level asked for first
        let mut order: Vec<i32> = if levels.len() > 1 {
            let mut rest = levels[..levels.len() - 1].to_vec();
            rest.sort_by(|a, b| b.cmp(a));
            let mut v = vec![*levels.last().unwrap()];
            v.extend(rest);
            v
        } else {
            levels.clone()
        };
        if levels.len() > 1 && (end - b0) as f64 > 0.5 * minlen as f64 {
            let mut v = levels.clone();
            v.sort_by_key(|l| (lens[l] - (end - b0)).abs());
            v.truncate(3);
            order = v;
        }
        let front = |order: &mut Vec<i32>, l: i32| {
            order.retain(|&x| x != l);
            order.insert(0, l);
        };
        if has(req.recent) && levels.len() > 1 {
            front(&mut order, req.recent.unwrap());
        }
        if has(req.prefer) {
            front(&mut order, req.prefer.unwrap());
        }
        // a frame that fades in crosses the threshold late: the first level is tried from the
        // burst's end less its length too
        let mut fade: Option<(i32, i64)> = None;
        if let Some(&l) = order.first() {
            let mut s = end - lens[&l];
            if let Some(a) = req.after {
                s = s.max(a + 960);
            }
            if on - s > FADE_IN {
                fade = Some((l, s));
            }
        }
        // two frames in one transmission at an FSK level (one preamble, then both frames'
        // data): the first is decoded with the second's samples set to zero
        let two = (end - b0) as f64 > 1.5 * longest as f64;
        let mut pairs = Vec::new();
        for &st in starts {
            for &l in &order {
                if st == starts[0] {
                    if let Some((_, fs)) = fade.filter(|f| f.0 == l) {
                        pairs.push((fs, l));
                    }
                }
                pairs.push((st, l));
            }
        }
        (order, pairs, two)
    }

    /// The tries of `pairs` as [`Hearing::frame`] decodes them (FSK pairs of `two` with the
    /// second frame's samples set to zero).
    fn frame_tries(&mut self, pairs: &[(i64, i32)], lens: &HashMap<i32, i64>, two: bool, skip: Option<(i64, i32)>) -> Vec<Try> {
        pairs.iter().filter(|&&p| Some(p) != skip).map(|&(st, l)| {
            let fsk = self.frx().tables.level(l as usize).family == Family::Fsk;
            (st, st + lens[&l] + FRAME_TAIL, l, Stage::Cheap, (two && fsk).then(|| (0, st + lens[&l])))
        }).collect()
    }

    /// The frame whose energy began at `on`: at each level it can be, from where it should
    /// start, as soon as its audio is in.
    fn frame<E: Ear>(&mut self, ear: &E, on: i64, req: &HearRequest) -> Heard {
        self.ahead.clear();
        let levels = &req.levels;
        let lens: HashMap<i32, i64> = {
            let frx = self.frx();
            levels.iter().map(|&l| (l, 4 * frx.lengths[&(l as usize)] as i64)).collect()
        };
        let minlen = *lens.values().min().unwrap();
        let longest = *lens.values().max().unwrap();
        if matches!(req.state, Some(ListenerState::Pending | ListenerState::Linking)) {
            if let Some(end) = self.setup_burst_end(ear, on, minlen) {
                // a burst not named that ended long before the handshake would: not the frame
                // (the burst after its gap is heard on its own)
                return Heard::Frame { frame: None, b0: on, b1: end, onset: None, snr: None, tried: Vec::new(),
                                      short: Some(round_to((end - on) as f64 / RATE as f64, 3)), pair: None };
            }
        }
        let mut b0 = on;
        let mut starts = vec![on];
        if let Some((a, e)) = self.expected(req) {
            if self.placed_after != Some(a) && on - e > FADE_IN && on < e + longest {
                // the due frame with its first part under the onset level (an onset late in
                // it): decoded where it must start
                if let Some(h) = self.placed(ear, req, true, Some(on)) {
                    return h;
                }
            }
        }
        if let Some(after) = req.after {
            // the other station turns round in 0.06-0.13 s: an onset far from that is tried
            // after the expected start
            let s = on.max(after + 960).min(after + 21600);
            if s != on {
                starts = vec![on, s];
            }
        }
        let pair = req.pair;
        let reach = if pair { 2 * longest } else { longest } + 3840;
        let has = |l: Option<i32>| l.is_some_and(|l| levels.contains(&l));
        let expect = if has(req.prefer) {
            req.prefer
        } else if has(req.recent) && levels.len() > 1 {
            req.recent
        } else if levels.len() == 1 {
            Some(levels[0])
        } else {
            None
        };
        // `wait_end` returns no sooner than 0.85 of the shortest level's frame from the onset
        let n = ear.core().n;
        ear.no_key_for((b0 + (0.85 * minlen as f64) as i64 - n) as f64 / RATE as f64);
        let early = self.wait_end(ear, b0, reach, minlen, expect.map(|e| lens[&e]), expect.is_some() && !pair);
        let n = ear.core().n;
        let mut end = self.last_loud(ear, b0, n);
        let t_end = ear.now();
        let mut best = Best::default();
        // the levels tried, in order, and whether the timing retries were made
        let mut tried: Vec<i32> = Vec::new();
        let mut rest_tried = false;
        // the burst's family, when the levels hold PSK and OFDM ones: PSK levels are not tried
        // on an OFDM burst
        let mixed = self.psk_and_ofdm(levels);
        let mut ofdm: Option<bool> = None;
        let psk_level = |me: &mut Self, l: i32| me.frx().tables.level(l as usize).family == Family::Psk;
        if early && mixed && psk_level(self, expect.unwrap()) {
            let (st, l) = (starts[0], expect.unwrap());
            ofdm = Some(self.ofdm_burst(ear, st, st + lens[&l]));
        }
        let early_done = early && ofdm != Some(true);
        if early_done {
            // the expected frame's length is in and the energy has stopped: decode it now
            let (st, l) = (starts[0], expect.unwrap());
            let (f, inf) = self.decode(ear, st, st + lens[&l] + FRAME_TAIL, l, Stage::Cheap, None);
            tried.push(l);
            let score = inf.score;
            best.offer(f, inf, st);
            if best.good() {
                b0 = st;
            }
            if !best.good() && best.frame.is_some() && score >= REST_SCORE {
                // the expected level, its length, a clean placement: the timing retries at once,
                // and beside them the frame's other tries as its energy stands
                let lim = self.rest_limit();
                let n = ear.core().n;
                let (_, mut pairs, two) = self.frame_plan(req, &lens, &starts, on, b0, self.last_loud(ear, b0, n));
                if mixed {
                    let o = *ofdm.get_or_insert_with(|| self.ofdm_burst(ear, st, st + lens[&l]));
                    self.drop_psk(&mut pairs, o);
                }
                let mut tries = vec![(st, st + lens[&l] + FRAME_TAIL, l, Stage::Rest, None)];
                tries.extend(self.frame_tries(&pairs, &lens, two, Some((st, l))));
                self.ahead(ear, &tries, Some(lim));
                let (f, inf) = self.decode(ear, st, st + lens[&l] + FRAME_TAIL, l, Stage::Rest, Some(lim));
                tried.push(l);
                rest_tried = true;
                best.offer(f, inf, st);
                if best.good() {
                    b0 = st;
                }
            }
            if !best.good() {
                // the energy's end once quiet holds, waited for no longer than that takes
                let n = ear.core().n;
                self.wait_end(ear, b0, reach.min(n - b0 + QUIET_FRAME * B), minlen, None, false);
                let n = ear.core().n;
                end = self.last_loud(ear, b0, n);
            }
        }
        if ((end - b0) as f64) < 0.6 * minlen as f64 {
            // far too short for any frame it could be: a burst not named, not a frame
            return Heard::Frame { frame: None, b0, b1: end, onset: None, snr: None, tried: Vec::new(),
                                  short: Some(round_to((end - b0) as f64 / RATE as f64, 3)), pair: None };
        }
        let all: Vec<i64> = lens.values().copied().collect();
        if let Some(s) = self.lead_step(ear, on, end, &all) {
            // keyed noise before the frame: its start where the level steps up
            if starts.iter().all(|&x| (x - s).abs() > PLACE_SAME) {
                starts.push(s);
            }
        }
        let (mut order, mut pairs, two) = self.frame_plan(req, &lens, &starts, on, b0, end);
        if mixed && pairs.iter().any(|p| psk_level(self, p.1)) {
            let o = *ofdm.get_or_insert_with(|| self.ofdm_burst(ear, b0, end));
            self.drop_psk(&mut pairs, o);
            if o && order.iter().any(|&l| !psk_level(self, l)) {
                order.retain(|&l| !psk_level(self, l));
            }
        }
        let fsk = |me: &mut Self, l: i32| me.frx().tables.level(l as usize).family == Family::Fsk;
        let mut waited = 0.0;
        let skip = expect.filter(|_| early_done).map(|e| (starts[0], e));
        let tries = self.frame_tries(&pairs, &lens, two, skip);
        // after a failed decode of this frame, its next tries at once
        let mut failed = early_done;
        let mut next = 0;
        if !best.good() {
            for &(st, l) in &pairs {
                let distinct = {
                    let mut v: Vec<i32> = tried.clone();
                    v.sort();
                    v.dedup();
                    v.len()
                };
                if !tried.is_empty() && ear.now() - t_end - waited > DECODE_BUDGET && distinct >= 2 {
                    break; // answer the failure before the other side's poll
                }
                if early_done && Some((st, l)) == expect.map(|e| (starts[0], e)) {
                    continue; // tried above
                }
                let b1 = st + lens[&l] + FRAME_TAIL;
                let n = ear.core().n;
                if l == order[0] && 0 < b1 - n && b1 - n <= TAIL_WAIT {
                    // what is left of a frame that fades out is still to come
                    let w0 = ear.now();
                    ear.wait(b1, (b1 - n) as f64 / RATE as f64 + 0.1);
                    waited += ear.now() - w0;
                }
                let keep = (two && fsk(self, l)).then(|| (0, st + lens[&l]));
                if failed {
                    self.ahead(ear, &tries[next..], None);
                }
                next += 1;
                let (f, inf) = self.decode_kept(ear, st, b1, l, Stage::Cheap, None, keep);
                tried.push(l);
                failed = !f.as_ref().is_some_and(|f| f.frame.crc_ok);
                best.offer(f, inf, st);
                if best.good() {
                    b0 = st;
                    break;
                }
            }
        }
        if !best.good()
            && best.frame.is_some()
            && best.info.as_ref().is_some_and(|i| i.score >= REST_SCORE)
            && ear.now() - t_end < REST_BEFORE
            && !rest_tried
        {
            // a clean burst whose CRC failed at the detected placement: the retries once
            let l = best.frame.as_ref().unwrap().frame.level as i32;
            let st = best.start.unwrap_or(b0);
            let keep = (two && fsk(self, l)).then(|| (0, st + lens[&l]));
            let lim = self.rest_limit();
            let (f, inf) = self.decode_kept(ear, st, st + lens[&l] + FRAME_TAIL, l, Stage::Rest, Some(lim), keep);
            tried.push(l);
            best.offer(f, inf, st);
            if best.good() {
                b0 = st;
            }
        }
        let Best { mut frame, info, .. } = best;
        let mut reading = info.as_ref().and_then(|i| i.reading);
        let mut pair_out: Option<PairHeard> = None;
        let mut second = None;
        let ok = |f: &Option<DspFrame>| f.as_ref().is_some_and(|f| f.frame.crc_ok);
        if (end - b0) as f64 > 1.5 * longest as f64 {
            // two frames in one transmission
            second = self.second(ear, b0, end, frame.as_ref(), &order, &lens);
        } else if pair && req.pair_wait && ok(&frame) && !frame.as_ref().unwrap().frame.partial() {
            // pair mode, and the energy stopped after one frame: a fade, not the end of the
            // transmission; wait for the second's length and decode it where it must be
            let l = frame.as_ref().unwrap().frame.level as i32;
            let want = b0 + 2 * lens[&l] + 4800;
            let n = ear.core().n;
            ear.wait(want, ((want - n) as f64 / RATE as f64).max(0.0) + 0.5);
            let span = (b0 + lens[&l], b0 + 2 * lens[&l]);
            let heard2 = self.loud_frac(ear, span.0, span.1);
            second = self.second(ear, b0, end.max(span.1), frame.as_ref(), &[l], &lens);
            let n = ear.core().n;
            end = end.max(self.last_loud(ear, span.0, n));
            if second.is_none() && heard2 >= PAIR_HEARD {
                // its energy came, nothing decoded: failed
                pair_out = Some(PairHeard { first: frame.as_ref().map(rx_frame), failed: true });
                end = end.max(span.1);
                frame = None;
            } else if second.as_ref().is_some_and(|s: &(DspFrame, Info, i64)| !s.0.frame.crc_ok) && heard2 < PAIR_HEARD {
                second = None; // no second there: a lone first
            }
        }
        if let Some((f2, i2, b2)) = second {
            pair_out = Some(PairHeard { first: if ok(&frame) { frame.as_ref().map(rx_frame) } else { None },
                                        failed: false });
            if ok(&frame) {
                if let Some(r) = reading {
                    self.smoother.update(r); // the first frame's reading counts too
                }
            }
            frame = Some(f2);
            b0 = b2;
            reading = i2.reading;
        }
        let fl = match &frame {
            Some(f) => lens.get(&(f.frame.level as i32)).copied().unwrap_or(longest),
            None => lens.get(levels.last().unwrap()).copied().unwrap_or(longest),
        };
        // the S/N the link decisions use: the frame's pilot reading smoothed over the link's
        // good frames; the energy ratio where no reading could be made
        let snr = if ok(&frame) {
            match reading {
                Some(r) => Some(round_to(self.smoother.update(r), 2)),
                None => Some(self.energy_snr(ear, b0, b0 + fl)),
            }
        } else {
            None
        };
        Heard::Frame {
            frame: frame.as_ref().map(rx_frame),
            b0,
            b1: end.max(b0 + fl),
            onset: Some(on),
            snr,
            tried,
            short: None,
            pair: pair_out,
        }
    }

    /// In-band S/N of [b0, b1) against the noise before it, dB (one decimal).
    fn energy_snr<E: Ear>(&mut self, ear: &E, b0: i64, b1: i64) -> f64 {
        let lo = (b0 - 1440 - 19200).max(0);
        let x = audio(&ear.core(), lo, b1);
        let band = self.frx().band;
        let e = ((b1 - lo) as usize).min(x.len());
        round_to(rx::snr_db(&x, (b0 - lo) as usize, e, None, 45.0, band), 1)
    }

    /// The second frame of a pair: no preamble of its own, its grid right after the first's
    /// last sent column (PSK), or at the same place and one frame on (OFDM, FSK).
    fn second<E: Ear>(&mut self, ear: &E, b0: i64, end: i64, first: Option<&DspFrame>, order: &[i32],
                      lens: &HashMap<i32, i64>) -> Option<(DspFrame, Info, i64)> {
        let ls: Vec<i32> = match first {
            Some(f) if f.frame.crc_ok => vec![f.frame.level as i32],
            _ => order.to_vec(),
        };
        let mut best: Option<(DspFrame, Info, i64)> = None;
        let mut tries: Vec<Try> = Vec::new();
        for l in ls {
            let (starts, fsk) = {
                let p = self.frx().tables.level(l as usize);
                if p.family == Family::Psk {
                    (vec![b0 + 4 * ((p.width - 1) * p.sps()) as i64], false)
                } else {
                    (vec![b0 + lens[&l] - 4 * (p.pre * p.period()) as i64, b0 + lens[&l]], p.family == Family::Fsk)
                }
            };
            for st in starts {
                if st + lens[&l] > end + 14400 {
                    continue;
                }
                // FSK: the first frame's samples before the second's start set to zero
                tries.push((st, st + lens[&l] + FRAME_TAIL, l, Stage::Cheap, fsk.then_some((st, KEEP_TO_END))));
            }
        }
        for (k, &(st, b1, l, _, keep)) in tries.iter().enumerate() {
            {
                if k > 0 {
                    // the first failed: the next ones at once
                    self.ahead(ear, &tries[k..], None);
                }
                let (f, inf) = self.decode_kept(ear, st, b1, l, Stage::Cheap, None, keep);
                if let Some(f) = f {
                    let ok = f.frame.crc_ok;
                    if best.is_none() || ok {
                        best = Some((f, inf, st));
                    }
                    if ok {
                        return best;
                    }
                }
            }
        }
        best
    }
}

/// One frame per level of the mode decoded once, so the first real frame does not pay for
/// building tables and plans.
pub fn warm_rx(f: &mut FrameRx) {
    let levels = rx::warm_levels(f.bw).to_vec();
    warm_rx_levels(f, &levels);
}

/// [`warm_rx`] at `levels`.
pub fn warm_rx_levels(f: &mut FrameRx, levels: &[usize]) {
    use verityrf_modem::link::PreambleStream;
    use verityrf_modem::tx;
    let tables = f.tables;
    let r = f.warm(Some(levels), |p| {
        let body: Vec<u8> = (0..p.k / 8 - 2).map(|i| ((i * 7) & 0xff) as u8).collect();
        let mut st = PreambleStream::with_state(0x123456);
        tx::render_frame(&body, None, p, tables, &mut st, tx::RATE, tx::AMP).unwrap_or_default()
    });
    log::info!("receiver {} Hz warmed: {r:?}", f.bw);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_end_grows() {
        assert_eq!(store_end(0), 60 * RATE);
        assert_eq!(store_end(60 * RATE), 60 * RATE);
        assert_eq!(store_end(60 * RATE + 480), 120 * RATE);
        assert_eq!(store_end(120 * RATE + 480), 240 * RATE);
        assert_eq!(store_end(240 * RATE + 480), 360 * RATE);
    }

    #[test]
    fn rounding() {
        assert_eq!(round_to(2.675, 2), 2.67);
        assert_eq!(round_to(0.0005, 3), 0.001);
        assert_eq!(round_to(-1.25, 1), -1.2);
        // the same as the shortest decimal rendering of the value rounded and read back
        let mut seed = 7u64;
        for _ in 0..200_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let x = ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 120.0;
            for nd in 1..=3 {
                let want: f64 = format!("{x:.nd$}").parse().unwrap();
                assert_eq!(round_to(x, nd).to_bits(), want.to_bits(), "{x} {nd}");
            }
        }
    }
}
