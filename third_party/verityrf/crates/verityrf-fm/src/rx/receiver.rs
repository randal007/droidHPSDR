//! The FM receiver: front end, control-frame detectors for the two link sides, a frame search
//! per expected record, and the grouping of decoded frames into transmissions.
//!
//! A transmission is one frame or, when the session expects two, two frames of one record back
//! to back. The second frame is taken from its own detection, or decoded at the end of the
//! first when energy goes on; a second frame detected without a decodable first frame is
//! still delivered (the first marked missing) when it ends after this station's own last
//! transmission.

use std::collections::BTreeMap;

use num_complex::Complex64;

use super::ctrl::{CtrlDetection, CtrlDetector};
use super::front::FrontEnd;
use super::ofdm::{Detection, FrameRx, OfdmEngine, Stft, CP_MID, HOP, MIN_COHERENCE};
use super::{to48, Track, CP, DEC, FS6, SYMLEN};
use crate::control::Codebook;
use crate::level::{Bandwidth, Record, MAX_SPF};
use vara_dsp::table_set::TableSet;

use crate::tables::{phasors, record_key};

const BUF_SECONDS: f64 = 12.0;
const GRACE: i64 = 2 * SYMLEN;
const CONTINUE_AT: i64 = 2 * SYMLEN;
const NOISE_BLOCK: usize = 60;
const PROBE_ROWS: usize = 6;
const PAIR_TOL: i64 = SYMLEN / 2;

/// Which side of a link a control frame comes from: the station upstream (it sent the
/// connect request) or downstream. A station's own session listens on the upstream side; a
/// digipeater listens on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Source,
    Target,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Source, Side::Target];

    pub fn other(self) -> Side {
        match self {
            Side::Source => Side::Target,
            Side::Target => Side::Source,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }
}

/// A heard control frame.
#[derive(Clone, Debug)]
pub struct CtrlEvent {
    pub det: CtrlDetection,
    pub side: Side,
}

impl CtrlEvent {
    pub fn t_end48(&self) -> i64 {
        to48(self.det.t_end)
    }
}

/// A completed transmission.
#[derive(Clone, Debug)]
pub struct Transmission {
    pub record: Record,
    pub expected: usize,
    pub complete: bool,
    pub t_end: i64,
    pub frames: Vec<FrameRx>,
}

impl Transmission {
    pub fn t_end48(&self) -> i64 {
        to48(self.t_end)
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Ctrl(CtrlEvent),
    /// A frame as soon as it is decoded (CRC good, or the second of a pair).
    Frame(FrameRx),
    Tx(Transmission),
}

/// Decoder statistics.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub decodes: usize,
    pub crc_ok: usize,
    pub discarded: usize,
    pub transmissions: usize,
    pub unexpected_second: usize,
}

struct Pending {
    record: Record,
    t: i64,
    frames: Vec<FrameRx>,
    two: bool,
}

pub struct Receiver {
    pub bw: Bandwidth,
    /// The table set the records are decoded with.
    pub set: TableSet,
    key: u32,
    front: FrontEnd,
    buf: Track<Complex64>,
    stft: Stft,
    engines: BTreeMap<Record, OfdmEngine>,
    nframes: usize,
    cur: Option<Pending>,
    done_until: i64,
    tx_end48: Option<i64>,
    muted: Vec<(i64, i64)>,
    ctrl: [Option<CtrlDetector>; 2],
    probed: Option<i64>,
    pub stats: Stats,
}

impl Receiver {
    pub fn new(bw: Bandwidth, key: u32, records: &[Record], nframes: usize) -> Self {
        Self::with_set(bw, key, records, nframes, TableSet::Pre2027)
    }

    /// A receiver for the records of table set `set`.
    pub fn with_set(bw: Bandwidth, key: u32, records: &[Record], nframes: usize, set: TableSet) -> Self {
        let mut rx = Self {
            bw,
            set,
            key,
            front: FrontEnd::new(),
            buf: Track::new((BUF_SECONDS * FS6) as usize),
            stft: Stft::new(MAX_SPF + 1),
            engines: BTreeMap::new(),
            nframes,
            cur: None,
            done_until: i64::MIN / 2,
            tx_end48: None,
            muted: Vec::new(),
            ctrl: [None, None],
            probed: None,
            stats: Stats::default(),
        };
        rx.expect(records, Some(nframes));
        rx
    }

    pub fn key(&self) -> u32 {
        self.key
    }

    /// The 6 kHz stream (for level displays).
    pub fn stream(&self) -> &Track<Complex64> {
        &self.buf
    }

    fn engine(&self, r: Record) -> OfdmEngine {
        let p = self.bw.params(r);
        let mut e = OfdmEngine::with_set(p, &phasors(record_key(r, self.key)), self.set);
        let span_hops = e.span / HOP;
        e.start_at(self.stft.diff.base.max(self.stft.diff.end() - span_hops - FS6 as i64 / HOP));
        e
    }

    /// Search for these records from now on, transmissions of `nframes` frames.
    pub fn expect(&mut self, records: &[Record], nframes: Option<usize>) {
        for &r in records {
            if !self.engines.contains_key(&r) {
                let e = self.engine(r);
                self.engines.insert(r, e);
            }
        }
        self.engines.retain(|r, _| records.contains(r));
        if let Some(n) = nframes {
            self.nframes = n;
        }
    }

    pub fn expected(&self) -> Vec<Record> {
        self.engines.keys().copied().collect()
    }

    /// The link key scrambling keyed records.
    pub fn set_key(&mut self, key: u32) {
        if key == self.key {
            return;
        }
        self.key = key;
        let keyed: Vec<Record> = self.engines.keys().copied().filter(|r| r.keyed()).collect();
        for r in keyed {
            let e = self.engine(r);
            self.engines.insert(r, e);
        }
    }

    pub fn set_bandwidth(&mut self, bw: Bandwidth) {
        if bw == self.bw {
            return;
        }
        self.bw = bw;
        let recs = self.expected();
        self.engines.clear();
        self.expect(&recs, None);
    }

    /// Listen for control codes `codes` of codebook `cb` from `side` (None: stop).
    pub fn set_ctrl(&mut self, side: Side, cb: Option<Codebook>, codes: &[u32]) {
        let start = self.buf.base.max(self.buf.end() - 40 * 128);
        let slot = &mut self.ctrl[side.idx()];
        match (cb, slot.as_mut()) {
            (None, _) => *slot = None,
            (Some(cb), Some(c)) => {
                if c.codebook() != &cb {
                    c.set_codebook(cb);
                }
                c.set_enabled(codes);
            }
            (Some(cb), None) => {
                let mut c = CtrlDetector::new(cb, codes);
                c.start_at(start);
                *slot = Some(c);
            }
        }
    }

    /// This station's own transmission occupied 48 kHz samples `a48..b48` (left out of the noise
    /// floor).
    pub fn mute(&mut self, a48: i64, b48: i64) {
        let keep = self.buf.end() - 8 * FS6 as i64;
        self.muted.retain(|&(_, e)| e > keep);
        self.muted.push((a48 / DEC - 64, b48 / DEC + 64));
    }

    /// This station's last transmission ended at 48 kHz sample `n48`.
    pub fn mark_tx_end(&mut self, n48: i64) {
        self.tx_end48 = Some(n48);
    }

    /// Feed 48 kHz audio; returns what was heard.
    pub fn feed(&mut self, x: &[f64]) -> Vec<Event> {
        let (m0, y) = self.front.process(x);
        if !y.is_empty() {
            self.buf.append(m0, y);
        }
        let mut ev = Vec::new();
        for (side, c) in Side::BOTH.into_iter().zip(&mut self.ctrl) {
            if let Some(c) = c {
                ev.extend(c.step(&self.buf).into_iter().map(|det| Event::Ctrl(CtrlEvent { det, side })));
            }
        }
        self.stft.update(&self.buf);
        let mut dets: Vec<Detection> = self.engines.values_mut().flat_map(|e| e.step(&self.stft)).collect();
        dets.sort_by(|a, b| a.t.cmp(&b.t).then(b.score.total_cmp(&a.score)));
        for d in dets {
            ev.extend(self.on_detection(d.record, d.t));
        }
        ev.extend(self.pending());
        ev
    }

    /// Close whatever transmission is open.
    pub fn flush(&mut self) -> Vec<Event> {
        self.finalize()
    }

    fn quiet_blocks(&self) -> Option<Vec<f64>> {
        let from = self.buf.base.max(self.buf.end() - 6 * FS6 as i64);
        let nb = NOISE_BLOCK as i64;
        let overlaps = |a: i64, b: i64| self.muted.iter().any(|&(ma, mb)| a < mb && b > ma);
        let mut p: Vec<f64> = self
            .buf
            .get(from, self.buf.end())
            .chunks_exact(NOISE_BLOCK)
            .enumerate()
            .filter(|&(i, _)| !overlaps(from + nb * i as i64, from + nb * (i as i64 + 1)))
            .map(|(_, c)| c.iter().map(|z| z.norm_sqr()).sum::<f64>() / NOISE_BLOCK as f64)
            .collect();
        if p.len() < 4 {
            return None;
        }
        p.sort_by(f64::total_cmp);
        Some(p)
    }

    /// The noise power (the quietest 1 % of 10 ms blocks of the last 6 s, this
    /// station's own transmissions left out).
    pub fn noise_floor(&self) -> f64 {
        self.quiet_blocks().map_or(0.0, |p| p[p.len() / 100])
    }

    fn mean_power(&self, (a, b): (i64, i64)) -> f64 {
        let v = self.buf.get(a, b);
        v.iter().map(|z| z.norm_sqr()).sum::<f64>() / v.len().max(1) as f64
    }

    /// Energy goes on after a frame ending at `end`.
    fn continues(&self, end: i64) -> bool {
        let noise = self.noise_floor();
        let after = self.mean_power((end + CP, end + CONTINUE_AT));
        let frame = self.mean_power((end - 2 * SYMLEN, end - CP));
        after - noise > 0.3 * (frame - noise).max(1e-30) && frame > 4.0 * noise
    }

    /// While the second frame of an expected pair is on the air (the first decoded): the input
    /// sample (48 kHz) before which it is not all in. The transmission is closed no sooner
    /// unless another record's sync is detected inside it.
    pub fn frame_until(&self) -> Option<i64> {
        let cur = self.cur.as_ref()?;
        if self.nframes != 2 || !cur.two || cur.frames.len() != 1 || !self.engines.contains_key(&cur.record) {
            return None;
        }
        let span = self.span(cur.record);
        Some(to48(cur.t + 2 * span - SYMLEN)).filter(|&u| u > to48(self.buf.end()))
    }

    fn span(&self, r: Record) -> i64 {
        self.bw.params(r).nsym() as i64 * SYMLEN
    }

    fn decode(&mut self, r: Record, t: i64, index: usize) -> Option<FrameRx> {
        let e = self.engines.get(&r)?;
        let f = e.decode(&self.buf, t, index)?;
        self.stats.decodes += 1;
        self.stats.crc_ok += usize::from(f.ok);
        Some(f)
    }

    fn start(&mut self, r: Record, f: FrameRx) {
        self.cur = Some(Pending { record: r, t: f.t, frames: vec![f], two: self.nframes == 2 });
    }

    fn on_detection(&mut self, r: Record, t: i64) -> Vec<Event> {
        let mut ev = Vec::new();
        if !self.engines.contains_key(&r) || t < self.done_until - 64 {
            return ev;
        }
        let span = self.span(r);
        if let Some(cur) = &self.cur {
            if cur.record == r && (t - (cur.t + span)).abs() <= PAIR_TOL && r != Record::BROADCAST {
                return self.second(r, t, ev);
            }
            if t < cur.t + self.span(cur.record) - 64 {
                if cur.frames[0].ok {
                    return ev;
                }
                let Some(f) = self.decode(r, t, 0) else { return ev };
                if f.ok {
                    ev.push(Event::Frame(f.clone()));
                    self.start(r, f);
                }
                return ev;
            }
            ev.extend(self.finalize());
        }
        if self.nframes == 2 {
            let back = t - span;
            if back - 8 >= self.buf.base && t > self.done_until {
                if let Some(fb) = self.decode(r, back, 0).filter(|f| f.ok) {
                    ev.push(Event::Frame(fb.clone()));
                    self.start(r, fb);
                    return self.second(r, t, ev);
                }
            }
            if let Some(te) = self.tx_end48.map(|v| v / DEC) {
                if back - CP_MID >= te {
                    if let Some(f) = self.decode(r, t, 1).filter(|f| f.ok) {
                        let lost = FrameRx { record: r, index: 0, t: back, t_end: back - CP_MID + span, missing: true,
                                             ..Default::default() };
                        self.start(r, lost);
                        return self.close(f, true, ev);
                    }
                }
            }
        }
        let Some(f) = self.decode(r, t, 0) else { return ev };
        if !(f.ok || f.coherence >= MIN_COHERENCE) {
            self.stats.discarded += 1;
            return ev;
        }
        if f.ok {
            ev.push(Event::Frame(f.clone()));
        }
        self.start(r, f);
        ev
    }

    fn second(&mut self, r: Record, t: i64, mut ev: Vec<Event>) -> Vec<Event> {
        match self.decode(r, t, 1) {
            Some(f) => self.close(f, true, ev),
            None => {
                ev.extend(self.finalize());
                ev
            }
        }
    }

    fn close(&mut self, f: FrameRx, emit_bad: bool, mut ev: Vec<Event>) -> Vec<Event> {
        let Some(mut cur) = self.cur.take() else { return ev };
        if f.ok || emit_bad {
            ev.push(Event::Frame(f.clone()));
        }
        cur.frames.push(f);
        ev.extend(self.finish(cur));
        ev
    }

    fn finalize(&mut self) -> Vec<Event> {
        match self.cur.take() {
            Some(cur) => self.finish(cur),
            None => Vec::new(),
        }
    }

    fn finish(&mut self, cur: Pending) -> Vec<Event> {
        let span = self.span(cur.record);
        let last = &cur.frames[cur.frames.len() - 1];
        self.done_until = last.t + span - 32;
        let t_end = last.t_end;
        let expected = self.nframes.max(1);
        let complete = cur.frames.iter().all(|f| f.ok) && cur.frames.len() >= expected;
        self.stats.transmissions += 1;
        vec![Event::Tx(Transmission { record: cur.record, expected, complete, t_end, frames: cur.frames })]
    }

    fn pending(&mut self) -> Vec<Event> {
        let Some(mut cur) = self.cur.take() else { return Vec::new() };
        if !self.engines.contains_key(&cur.record) {
            return self.finish(cur);
        }
        let span = self.span(cur.record);
        let end1 = cur.t - CP_MID + span;
        if !cur.two {
            if self.buf.end() < end1 + CONTINUE_AT {
                self.cur = Some(cur);
                return Vec::new();
            }
            if !(cur.frames[0].ok && cur.record != Record::BROADCAST && self.continues(end1)) {
                return self.finish(cur);
            }
            self.stats.unexpected_second += 1;
            cur.two = true;
        }
        let (t2, r) = (cur.t + span, cur.record);
        let guessed = self.nframes != 2;
        if guessed && self.probed != Some(t2) {
            match self.engines[&r].early_coherence(&self.buf, t2, PROBE_ROWS) {
                None => {
                    self.cur = Some(cur);
                    return Vec::new();
                }
                Some(c) if c < MIN_COHERENCE => return self.finish(cur),
                Some(_) => self.probed = Some(t2),
            }
        }
        self.cur = Some(cur);
        if self.buf.end() < t2 + span + GRACE {
            return Vec::new();
        }
        match self.decode(r, t2, 1) {
            Some(f) if !guessed || f.ok || f.coherence >= MIN_COHERENCE => self.close(f, false, Vec::new()),
            _ => self.finalize(),
        }
    }
}
