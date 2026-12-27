//! The other station's frequency offset as this station's receiver measures it (HF): each good
//! data frame's frequency correction and each named control burst's offset are samples; the
//! estimate is their weighted median (data frames at a good S/N count most, weak frames and
//! control bursts less), with the spread (median absolute deviation from it) and the count.
//! A frame's correction can be off by a whole carrier spacing (the frame still decodes), a
//! control burst's offset is read over ±140 Hz: frames more than [`AGREE_HZ`] from the
//! control bursts' median are left out. [`Tracker`] keeps the last [`KEEP_N`] frames and
//! control bursts of the last [`KEEP_S`] s of one peer and moves its published offset only
//! when the estimate moves by more than [`HYST_HZ`].

use std::collections::VecDeque;

/// Frames (and control bursts) the live estimate is taken over, at most.
pub const KEEP_N: usize = 8;
/// The live estimate's samples are at most this old, s.
pub const KEEP_S: f64 = 45.0;
/// The published offset moves when the estimate moves by more than this, Hz.
pub const HYST_HZ: f64 = 1.0;
/// A data frame at or above this S/N counts in full, dB.
pub const GOOD_SNR_DB: f64 = 3.0;
/// The weight of a data frame at a good S/N, a weak one, a control burst.
pub const W_FRAME: f64 = 1.0;
pub const W_WEAK: f64 = 0.4;
pub const W_CONTROL: f64 = 0.25;
/// A frame further than this from the control bursts' median is left out, Hz.
pub const AGREE_HZ: f64 = 20.0;
/// Control bursts this recent are the reference frames are checked against, s.
pub const REF_S: f64 = 300.0;
/// Samples a tracker holds.
const HOLD: usize = 64;
/// Samples from no known peer this recent are kept when the peer becomes known, s.
pub const ADOPT_S: f64 = 15.0;
/// The receiver's design tolerance: frames and control bursts are heard up to this far off, Hz.
pub const TOLERANCE_HZ: f64 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A good data frame's frequency correction.
    Frame,
    /// A named control burst's offset.
    Control,
}

/// One offset measurement: when (wall time), the offset (Hz: the signal arrives this much
/// above where the receiver expects it), what it came from and its S/N (dB) when known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub hz: f64,
    pub kind: Kind,
    pub snr: Option<f64>,
}

impl Sample {
    pub fn weight(&self) -> f64 {
        match self.kind {
            Kind::Frame if self.snr.is_none_or(|s| s >= GOOD_SNR_DB) => W_FRAME,
            Kind::Frame => W_WEAK,
            Kind::Control => W_CONTROL,
        }
    }
}

/// An offset estimate: the weighted median (Hz), the median absolute deviation from it (Hz),
/// the samples it is over and how many of them are data frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub hz: f64,
    pub spread: f64,
    pub n: usize,
    pub frames: usize,
}

/// The weighted median of `(value, weight)`: the smallest value at which the weight at or
/// below it reaches half the total (the mean of the two values when exactly half is reached).
fn weighted_median(v: &mut [(f64, f64)]) -> Option<f64> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|p| p.1).sum();
    if v.is_empty() || total <= 0.0 {
        return None;
    }
    let mut acc = 0.0;
    for (i, &(x, w)) in v.iter().enumerate() {
        acc += w;
        if (acc - total / 2.0).abs() < 1e-9 && i + 1 < v.len() {
            return Some((x + v[i + 1].0) / 2.0);
        }
        if acc > total / 2.0 {
            return Some(x);
        }
    }
    v.last().map(|p| p.0)
}

/// The median of the control bursts among `s` (None: none).
pub fn control_ref(s: &[Sample]) -> Option<f64> {
    weighted_median(&mut s.iter().filter(|x| x.kind == Kind::Control).map(|x| (x.hz, 1.0)).collect::<Vec<_>>())
}

/// The estimate over `s`, its frames checked against `reference` (the control bursts'
/// median; None: those among `s`, if any): None when nothing is left.
pub fn estimate(s: &[Sample], reference: Option<f64>) -> Option<Estimate> {
    let c = reference.or_else(|| control_ref(s));
    let s: Vec<Sample> = s.iter().copied()
        .filter(|x| x.kind == Kind::Control || c.is_none_or(|c| (x.hz - c).abs() <= AGREE_HZ)).collect();
    let hz = weighted_median(&mut s.iter().map(|x| (x.hz, x.weight())).collect::<Vec<_>>())?;
    let spread = weighted_median(&mut s.iter().map(|x| ((x.hz - hz).abs(), x.weight())).collect::<Vec<_>>())?;
    Some(Estimate { hz, spread, n: s.len(), frames: s.iter().filter(|x| x.kind == Kind::Frame).count() })
}

/// One peer's offset samples and the published estimate.
#[derive(Default)]
pub struct Tracker {
    peer: Option<String>,
    samples: VecDeque<Sample>,
    shown: Option<Estimate>,
}

impl Tracker {
    /// A sample heard while `peer` is the link's other station (None: not known). A sample of
    /// another peer starts afresh, except that samples of no known peer from the last
    /// [`ADOPT_S`] s are kept as the new peer's.
    pub fn add(&mut self, s: Sample, peer: Option<&str>) {
        if self.peer.as_deref() != peer {
            let adopt = self.peer.is_none() && self.samples.back().is_some_and(|b| s.t - b.t <= ADOPT_S);
            if !adopt {
                self.reset();
            }
            self.peer = peer.map(str::to_string);
        }
        self.samples.push_back(s);
        while self.samples.len() > HOLD {
            self.samples.pop_front();
        }
    }

    /// A new link at `t`: samples older than [`ADOPT_S`] are dropped (the link's own setup
    /// bursts stay).
    pub fn new_link(&mut self, t: f64) {
        self.samples.retain(|s| t - s.t <= ADOPT_S);
        if self.samples.is_empty() {
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.peer = None;
        self.samples.clear();
        self.shown = None;
    }

    /// The published estimate at `now` and its peer: over the last [`KEEP_N`] frames and
    /// control bursts of the last [`KEEP_S`] s, the frames checked against the last
    /// [`KEEP_N`] control bursts of the last [`REF_S`] s (those alone when no frame agrees
    /// and none is recent), the offset moved only when it moves by more than [`HYST_HZ`];
    /// None when there are none.
    pub fn current(&mut self, now: f64) -> Option<(Estimate, Option<String>)> {
        let last = |kind: Kind, secs: f64| -> Vec<Sample> {
            let mut v: Vec<Sample> = self.samples.iter().rev().copied()
                .filter(|s| s.kind == kind && now - s.t <= secs).take(KEEP_N).collect();
            v.reverse();
            v
        };
        let refs = last(Kind::Control, REF_S);
        let mut v = last(Kind::Frame, KEEP_S);
        v.extend(last(Kind::Control, KEEP_S));
        let Some(mut e) = estimate(&v, control_ref(&refs)).or_else(|| estimate(&refs, None)) else {
            self.shown = None;
            return None;
        };
        if let Some(p) = self.shown.filter(|p| (e.hz - p.hz).abs() <= HYST_HZ) {
            e.hz = p.hz;
        }
        self.shown = Some(e);
        Some((e, self.peer.clone()))
    }
}

/// `x` rounded to one decimal.
pub fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fr(t: f64, hz: f64) -> Sample {
        Sample { t, hz, kind: Kind::Frame, snr: Some(10.0) }
    }

    fn ctl(t: f64, hz: f64) -> Sample {
        Sample { t, hz, kind: Kind::Control, snr: None }
    }

    #[test]
    fn outliers_and_weights() {
        // one wild sample among good frames moves nothing
        let v = [fr(0.0, 58.0), fr(1.0, 58.4), fr(2.0, 57.8), fr(3.0, -40.0), fr(4.0, 58.2)];
        let e = estimate(&v, None).unwrap();
        assert!((e.hz - 58.0).abs() < 0.3, "{e:?}");
        assert!(e.spread < 0.5, "{e:?}");
        assert_eq!((e.n, e.frames), (5, 5));
        // two good frames outweigh three control bursts that read 5 Hz off
        let v = [fr(0.0, 58.0), fr(1.0, 58.0), ctl(2.0, 63.0), ctl(3.0, 63.0), ctl(4.0, 63.0)];
        assert_eq!(estimate(&v, None).unwrap().hz, 58.0);
        // a weak frame counts less than a good one
        let weak = Sample { snr: Some(-2.0), ..fr(0.0, 70.0) };
        assert_eq!(estimate(&[weak, fr(1.0, 60.0)], None).unwrap().hz, 60.0);
        // control bursts alone
        let e = estimate(&[ctl(0.0, -31.0)], None).unwrap();
        assert_eq!((e.hz, e.spread, e.n, e.frames), (-31.0, 0.0, 1, 0));
        assert!(estimate(&[], None).is_none());
    }

    #[test]
    fn frames_a_carrier_off() {
        // frames read a carrier spacing (93.75 Hz) off the control bursts are left out
        let v = [ctl(0.0, -100.2), fr(1.0, -6.3), fr(2.0, -6.2), fr(3.0, -6.3), ctl(4.0, -99.8)];
        let e = estimate(&v, None).unwrap();
        assert_eq!((e.hz, e.n, e.frames), (-100.0, 2, 0));
        let e = estimate(&v[1..4], Some(-100.0));
        assert!(e.is_none());
        // with no control burst to check against, the frames stand
        assert_eq!(estimate(&v[1..4], None).unwrap().hz, -6.3);
        // the tracker: a long run of frames checked against the setup's control bursts
        let mut t = Tracker::default();
        t.add(ctl(0.0, -100.0), Some("N1CALL"));
        t.add(ctl(1.0, -100.4), Some("N1CALL"));
        for i in 0..30 {
            t.add(fr(100.0 + i as f64, -6.3), Some("N1CALL"));
        }
        let (e, _) = t.current(130.0).unwrap();
        assert_eq!((e.n, e.frames), (2, 0), "{e:?}");
        assert!((e.hz + 100.2).abs() < 0.3, "{e:?}");
        // frames that agree count
        for i in 0..8 {
            t.add(fr(131.0 + i as f64, -99.0), Some("N1CALL"));
        }
        let (e, _) = t.current(139.0).unwrap();
        assert_eq!((e.hz, e.frames), (-99.0, 8));
    }

    #[test]
    fn window_and_hysteresis() {
        let mut t = Tracker::default();
        assert!(t.current(0.0).is_none());
        for i in 0..20 {
            t.add(fr(i as f64, if i < 10 { 30.0 } else { 40.0 }), Some("N1CALL"));
        }
        // only the last KEEP_N count
        let (e, p) = t.current(20.0).unwrap();
        assert_eq!((e.hz, e.n, p.as_deref()), (40.0, KEEP_N, Some("N1CALL")));
        // a move within HYST_HZ is not published, a larger one is
        for i in 20..28 {
            t.add(fr(i as f64, 40.8), Some("N1CALL"));
        }
        assert_eq!(t.current(28.0).unwrap().0.hz, 40.0);
        for i in 28..36 {
            t.add(fr(i as f64, 41.5), Some("N1CALL"));
        }
        assert_eq!(t.current(36.0).unwrap().0.hz, 41.5);
        // samples age out
        assert!(t.current(36.0 + KEEP_S + 1.0).is_none());
    }

    #[test]
    fn reset_per_peer_and_link() {
        let mut t = Tracker::default();
        // a burst heard before the peer is known is kept when it becomes known soon after
        t.add(ctl(0.0, 20.0), None);
        t.add(fr(5.0, 22.0), Some("N1CALL"));
        assert_eq!(t.current(5.0).unwrap().0.n, 2);
        // another peer starts afresh
        t.add(fr(10.0, -50.0), Some("N2CALL"));
        let (e, p) = t.current(10.0).unwrap();
        assert_eq!((e.hz, e.n, p.as_deref()), (-50.0, 1, Some("N2CALL")));
        // an old sample of no peer is not adopted
        let mut t = Tracker::default();
        t.add(ctl(0.0, 20.0), None);
        t.add(fr(30.0, 22.0), Some("N1CALL"));
        assert_eq!(t.current(30.0).unwrap().0.n, 1);
        // a new link keeps only its own setup's samples
        t.add(fr(31.0, 22.0), Some("N1CALL"));
        t.add(fr(60.0, 25.0), Some("N1CALL"));
        t.new_link(70.0);
        let (e, _) = t.current(70.0).unwrap();
        assert_eq!((e.hz, e.n), (25.0, 1));
        t.new_link(100.0);
        assert!(t.current(100.0).is_none());
    }
}
