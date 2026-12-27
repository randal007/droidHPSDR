//! Level adaptation: the receiving side keeps the lowest S/N of the last four good frames and
//! answers each data transmission with an acknowledgement that also moves the level (stay, up
//! 1/2/3/6, down), from the margin over the next levels' thresholds, the sender's queue hint
//! and the ratio of good to lost frames; the sending side follows the code it hears.

use crate::control::code::*;
use crate::frame::payload_len;
use crate::level::{Bandwidth, Record};

use super::text::fits_frames;

/// Added to the measured S/N before it is used or reported.
pub const SNR_OFFSET_DB: f64 = -3.5;
/// The queue hint meaning "more than fits two frames three levels up".
pub const HINT_MAX: u8 = 7;
/// Highest level without registration.
pub const UNREGISTERED_TOP: usize = 2;

/// Rounded to one decimal, as the level table's thresholds are compared.
fn dec1(x: f32) -> f64 {
    (x as f64 * 10.0).round() / 10.0
}

/// Payload bytes of record `r`.
pub fn payload(bw: Bandwidth, r: Record, vias: bool) -> usize {
    payload_len(r, bw.params(r).frame_bytes(), vias).expect("frame too short")
}

pub fn thr(bw: Bandwidth, r: Record) -> f64 {
    dec1(bw.params(r).snr_thr_db)
}

pub fn wide_penalty(bw: Bandwidth, r: Record) -> f64 {
    dec1(bw.params(r).wide_penalty_db)
}

/// The highest level below 7 bits per cell.
pub fn qam_cap(bw: Bandwidth) -> usize {
    (1..=bw.levels()).filter(|&l| bw.params(Record::data(l)).layout.bps < 7).max().unwrap_or(1)
}

/// The top level of a link.
pub fn max_level(bw: Bandwidth, registered: bool) -> usize {
    if registered { bw.levels() } else { UNREGISTERED_TOP }
}

fn hint_by(bw: Bandwidth, r: Record, fits: impl Fn(Record, usize) -> bool) -> u8 {
    const UP: [(usize, u8); 4] = [(1, 4), (2, 5), (3, 6), (6, 7)];
    let l = if r == Record::START { 1 } else { r.index() };
    let n = bw.levels();
    let fits = |i: usize, k: usize| Record::new(i).is_some_and(|r| fits(r, k));
    for (k, (down, same, up)) in [(1usize, (0u8, 2u8, &UP[..])), (2, (1, 3, &UP[..3]))] {
        if l > 1 && fits(l - 1, k) {
            return down;
        }
        if fits(l, k) {
            return same;
        }
        if let Some(&(_, h)) = up.iter().find(|&&(d, _)| l + d <= n && fits(l + d, k)) {
            return h;
        }
    }
    HINT_MAX
}

/// The queue hint for `q` bytes still queued after a frame of record `r`.
pub fn queue_hint(bw: Bandwidth, r: Record, q: usize, vias: bool) -> u8 {
    hint_by(bw, r, |l, k| q <= k * payload(bw, l, vias))
}

/// The queue hint for TEXT-compressed data.
pub fn queue_hint_text(bw: Bandwidth, r: Record, queued: &[u8], state: u8, vias: bool) -> u8 {
    hint_by(bw, r, |l, k| {
        let p = payload(bw, l, vias);
        fits_frames(queued, k, p, p, state)
    })
}

/// The receiving side's view of the link quality.
#[derive(Clone, Debug)]
pub struct Adaptation {
    /// The S/N of the last four good frames, oldest first.
    hist: [Option<f64>; 4],
    pub n_good: usize,
    pub climb_fail: bool,
    pub max_level: usize,
    pub prev_max: usize,
    pub good: u32,
    pub lost: u32,
}

const MARGIN: [f64; 4] = [1.0, 0.5, 0.0, 0.0];

impl Default for Adaptation {
    fn default() -> Self {
        Self { hist: [None; 4], n_good: 0, climb_fail: false, max_level: 0, prev_max: 0, good: 0, lost: 0 }
    }
}

/// Level `l` as the adaptation counts it on a bandwidth of `n` levels: a level the bandwidth
/// does not have (above `n`) counts as level 1.
fn counted_level(l: usize, n: usize) -> usize {
    if l > n { 1 } else { l }
}

impl Adaptation {
    /// Good frames per lost frame; None while none is lost.
    pub fn loss_ratio(&self) -> Option<f64> {
        (self.lost > 0).then(|| self.good as f64 / self.lost as f64)
    }

    /// A good frame of level `l` at `snr` on a bandwidth of `n` levels; returns the held S/N.
    pub fn frame_ok(&mut self, snr: f64, l: usize, n: usize) -> f64 {
        let l = counted_level(l, n);
        self.hist.rotate_left(1);
        self.hist[3] = Some(snr);
        if self.n_good < 4 {
            self.n_good += 1;
        }
        if self.max_level < l {
            self.max_level = l;
            if l > 1 {
                self.prev_max = l - 1;
            }
        }
        self.good += 1;
        self.held_snr()
    }

    /// The lowest S/N of the last four good frames; None before the first.
    pub fn held(&self) -> Option<f64> {
        self.hist.iter().any(Option::is_some).then(|| self.held_snr())
    }

    fn held_snr(&self) -> f64 {
        self.hist.iter().flatten().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn frame_lost(&mut self) {
        self.climb_fail = true;
        self.lost += 1;
    }

    /// A speed test's steering ended: its climb block and loss count as they were at its
    /// start (`base`), so the frames its levels lost do not hold the level decision back.
    pub fn steering_ended(&mut self, base: &Adaptation) {
        self.climb_fail = base.climb_fail;
        self.lost = base.lost;
    }
}

/// The level steps an acknowledgement can ask for.
pub const STEPS: [usize; 5] = [0, 1, 2, 3, 6];
const PENALTY: [f64; 5] = [0.5, 0.5, 1.0, 2.0, 3.0];

/// The margin (dB) for staying and for each step up from level `l` at held S/N `s`.
pub fn margins(bw: Bandwidth, ad: &Adaptation, l: usize, s: f64) -> [f64; 5] {
    let n = bw.levels();
    let l = counted_level(l, n);
    let a = if ad.n_good > 0 { MARGIN[ad.n_good - 1] } else { MARGIN[3] };
    let mut m = [0.0; 5];
    for (i, &d) in STEPS.iter().enumerate() {
        let up = l + d;
        let v = if up <= n && up <= Record::TOP {
            let pen = if d > 0 { wide_penalty(bw, Record::data(up)) - wide_penalty(bw, Record::data(l)) } else { 0.0 };
            s - thr(bw, Record::data(up)) - PENALTY[i] - pen
        } else {
            0.0
        };
        m[i] = v - a;
    }
    if ad.climb_fail {
        m[2] = 0.0;
        m[3] = 0.0;
        m[4] = 0.0;
    }
    if bw == Bandwidth::Narrow {
        let cap = qam_cap(bw);
        for i in 2..5 {
            if l + STEPS[i] > cap {
                m[i] = 0.0;
            }
        }
    }
    if l < n && losses_block_climb(ad, l) {
        for v in &mut m[1..] {
            *v = 0.0;
        }
    }
    m
}

/// Good-to-lost frame ratios below which no step up is taken from level `l`: at or above the
/// highest level reached, one below it, one below the level before it, and at any level.
const RATIO_AT_MAX: f64 = 12.0;
const RATIO_BELOW_MAX: f64 = 10.0;
const RATIO_BELOW_PREV_MAX: f64 = 8.0;
const RATIO_ANY: f64 = 6.0;

/// Whether the frames lost so far rule out every step up from level `l` (never while none is
/// lost).
fn losses_block_climb(ad: &Adaptation, l: usize) -> bool {
    let Some(x) = ad.loss_ratio() else { return false };
    (x < RATIO_AT_MAX && l >= ad.max_level)
        || (l + 1 == ad.max_level && x < RATIO_BELOW_MAX)
        || (l + 1 == ad.prev_max && x < RATIO_BELOW_PREV_MAX)
        || x < RATIO_ANY
}

/// The receiving side's answer to a data transmission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    pub code: u32,
    /// The record it expects next.
    pub next: Record,
    /// The run of same-level turns starts over.
    pub stay_reset: bool,
    pub held: f64,
}

/// A data transmission as the receiving side heard it.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub record: Record,
    pub hint: u8,
    /// Every frame of it was good.
    pub complete: bool,
}

pub fn decide(bw: Bandwidth, ad: &Adaptation, h: Heard, s: f64, registered: bool) -> Decision {
    let Heard { record, hint, complete } = h;
    let top = max_level(bw, registered);
    let l = record.level();
    let m = margins(bw, ad, l, s);
    let d = |code, next: Record, stay_reset| Decision { code, next, stay_reset, held: s };
    for (i, code, need) in [(4, ACK_UP6, 7), (3, ACK_UP3, 6), (2, ACK_UP2, 5), (1, ACK_UP1, 4)] {
        let up = l + STEPS[i];
        if complete && up <= top && up <= Record::TOP && m[i] > 0.0 && hint >= need {
            return d(code, Record::data(up), true);
        }
    }
    let down = Record::data(l.saturating_sub(1).max(1));
    if !complete {
        return d(ACK_SECOND_ONLY, down, false);
    }
    if l > 1 && hint == 0 {
        return d(ACK_DOWN, down, true);
    }
    if l > 1 && (hint == 1 || m[0] < 0.0) {
        return d(ACK_DOWN, down, false);
    }
    d(ACK_STAY, if record == Record::START { Record::SHORT } else { Record::data(l) }, hint == 2)
}

/// The answer that moves the sender toward level `target` (a speed test's steering): the
/// largest step up that does not pass it, one down when above it, stay at it; None for a
/// transmission not wholly good.
pub fn steer(bw: Bandwidth, h: Heard, target: usize, s: f64, registered: bool) -> Option<Decision> {
    if !h.complete {
        return None;
    }
    let t = target.clamp(1, max_level(bw, registered).min(Record::TOP));
    let l = h.record.level();
    let code = if t > l {
        [(6, ACK_UP6), (3, ACK_UP3), (2, ACK_UP2), (1, ACK_UP1)].into_iter().find(|&(d, _)| l + d <= t).map_or(ACK_UP1, |x| x.1)
    } else if t < l {
        ACK_DOWN
    } else {
        ACK_STAY
    };
    Some(Decision { code, next: sender_level_after(h.record, code), stay_reset: code != ACK_STAY, held: s })
}

/// The sending side's record after hearing `code` for a transmission of `r`.
pub fn sender_level_after(r: Record, code: u32) -> Record {
    let l = match r.index() {
        15 if code == ACK_STAY => return Record::SHORT,
        14 | 15 => 1,
        1..=13 => r.index(),
        _ => return r,
    };
    let up = |d: usize| Record::data((l + d).min(Record::TOP));
    match code {
        ACK_UP6 => up(6),
        ACK_UP3 => up(3),
        ACK_UP2 => up(2),
        ACK_UP1 => up(1),
        NACK | ACK_DOWN | ACK_SECOND_ONLY | ACK_FIRST_ONLY => Record::data(l.saturating_sub(1).max(1)),
        _ => Record::data(l),
    }
}

/// One level down from `r` (at least 1).
pub fn step_down(r: Record) -> usize {
    r.level().saturating_sub(1).max(1)
}

/// The level to offer the peer for its next turn: the highest whose threshold the held S/N
/// clears by 3 dB; before any good frame, the highest.
pub fn recommend_level(bw: Bandwidth, ad: &Adaptation, registered: bool) -> Option<usize> {
    let mut top = max_level(bw, registered);
    if bw == Bandwidth::Narrow {
        top = top.min(qam_cap(bw));
    }
    let Some(s) = ad.held() else { return (top >= 1).then_some(top) };
    (1..=top).rev().find(|&l| {
        let r = Record::data(l);
        s - thr(bw, r) - (wide_penalty(bw, r) - wide_penalty(bw, Record::data(1))) > 3.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held_at(bw: Bandwidth, snr: f64) -> Adaptation {
        let mut ad = Adaptation::default();
        for _ in 0..4 {
            ad.frame_ok(snr, 1, bw.levels());
        }
        ad
    }

    /// Frames lost at the levels a steering tried: after it ends the decision climbs again as
    /// it did before (the losses kept would block every step past one).
    #[test]
    fn steering_losses_left_behind() {
        let bw = Bandwidth::Narrow;
        let mut ad = held_at(bw, 25.0);
        let base = ad.clone();
        for _ in 0..3 {
            ad.frame_lost();
            ad.frame_ok(25.0, 4, bw.levels());
        }
        let m = margins(bw, &ad, 4, 25.0);
        assert!(m[2..].iter().all(|&v| v == 0.0), "{m:?}");
        ad.steering_ended(&base);
        let m = margins(bw, &ad, 4, 25.0);
        assert!(m[2] > 0.0, "{m:?}");
    }

    /// The receiving side's replies under noise (AWGN, 8-12 dB), with the S/N of the frames as
    /// this receiver reads them.
    #[test]
    fn replies_under_noise() {
        let cases = [
            (Bandwidth::Narrow, Record::START, 5, 8.7, ACK_UP2),
            (Bandwidth::Narrow, Record::START, 4, 8.6, ACK_UP1),
            (Bandwidth::Narrow, Record::START, 2, 8.6, ACK_STAY),
            (Bandwidth::Narrow, Record::START, 5, 4.3, ACK_UP1),
            (Bandwidth::Narrow, Record::data(2), 7, 4.3, ACK_STAY),
            (Bandwidth::Narrow, Record::data(2), 0, 5.3, ACK_DOWN),
            (Bandwidth::Wide, Record::START, 5, 8.7, ACK_UP2),
            (Bandwidth::Wide, Record::START, 4, 8.4, ACK_UP1),
            (Bandwidth::Wide, Record::START, 5, 4.7, ACK_UP1),
            (Bandwidth::Wide, Record::data(2), 0, 4.7, ACK_DOWN),
        ];
        for (bw, record, hint, snr, want) in cases {
            let ad = held_at(bw, snr);
            let d = decide(bw, &ad, Heard { record, hint, complete: true }, ad.held().unwrap(), true);
            assert_eq!(crate::control::code::name(d.code), crate::control::code::name(want), "{bw:?} {record:?} hint {hint} at {snr} dB");
        }
    }

    /// With the sender's queue large, one reply moves up as far as the S/N allows.
    #[test]
    fn full_queue_climbs_with_snr() {
        let up = |bw: Bandwidth, snr: f64| {
            let ad = held_at(bw, snr);
            let d = decide(bw, &ad, Heard { record: Record::data(1), hint: HINT_MAX, complete: true }, ad.held().unwrap(), true);
            d.next.level()
        };
        assert_eq!(up(Bandwidth::Narrow, 20.0), 7);
        assert_eq!(up(Bandwidth::Narrow, 10.0), 4);
        assert_eq!(up(Bandwidth::Wide, 40.0), 7);
        assert_eq!(up(Bandwidth::Narrow, 3.0), 1);
    }

    #[test]
    fn steering_moves_toward_the_target() {
        let h = |l: usize, complete| Heard { record: Record::data(l), hint: 0, complete };
        let next = |l, t| steer(Bandwidth::Narrow, h(l, true), t, 10.0, true).unwrap().next.level();
        assert_eq!(next(1, 11), 7);
        assert_eq!(next(7, 11), 10);
        assert_eq!(next(10, 11), 11);
        assert_eq!(next(11, 11), 11);
        assert_eq!(next(11, 9), 10);
        assert!(steer(Bandwidth::Narrow, h(3, false), 9, 10.0, true).is_none());
        let start = Heard { record: Record::START, hint: 0, complete: true };
        assert_eq!(steer(Bandwidth::Narrow, start, 13, 10.0, true).unwrap().next.level(), 7);
    }
}
