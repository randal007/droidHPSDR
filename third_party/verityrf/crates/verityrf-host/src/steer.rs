//! The max speed test's level steering: [`Steer`] is the receive side's hook (a level the
//! receiving station's answers move the sender toward instead of its own level decision, and
//! the data frames heard meanwhile); [`Bracket`] finds the highest level that carries frames,
//! starting from the level the S/N predicts.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

/// The level this station's receive side moves the sender toward, and the data frames it
/// heard while one was set. Set by the speed test; read by both engines' receive sides.
#[derive(Default)]
pub struct Steer {
    target: AtomicI32,
    heard: Mutex<Vec<(u32, bool)>>,
}

impl Steer {
    /// Steer toward `l` (None: the engine's own level decision).
    pub fn set(&self, l: Option<u32>) {
        self.target.store(l.map_or(0, |l| l as i32), Ordering::SeqCst);
        if l.is_none() {
            self.heard.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    pub fn target(&self) -> Option<u32> {
        let t = self.target.load(Ordering::SeqCst);
        (t > 0).then_some(t as u32)
    }

    /// A data frame heard at `level` (kept while a target is set).
    pub fn heard(&self, level: u32, good: bool) {
        if self.target().is_some() && level > 0 {
            self.heard.lock().unwrap_or_else(|e| e.into_inner()).push((level, good));
        }
    }

    /// The frames heard since the last call.
    pub fn take(&self) -> Vec<(u32, bool)> {
        std::mem::take(&mut *self.heard.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl std::fmt::Debug for Steer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Steer({:?})", self.target())
    }
}

impl PartialEq for Steer {
    fn eq(&self, o: &Self) -> bool {
        self.target() == o.target()
    }
}

/// A level is judged on up to this many frames: it carries frames when `PASS_FRAMES` of them
/// are good (judged as soon as that many are, or as soon as it can no longer be).
pub const TRY_FRAMES: u32 = 3;
pub const PASS_FRAMES: u32 = 2;
/// Levels tried at most.
pub const MAX_STEPS: u32 = 8;
/// Frames in a row heard away from the level tried before it counts as failed (the sender
/// does not reach it).
const OFF_MAX: u32 = 10;

/// Frames (good, all) that carry: at least `PASS_FRAMES` good and at least 2 in 3.
pub fn carries(g: u32, n: u32) -> bool {
    g >= PASS_FRAMES && g * 3 >= n * 2
}

/// The search's time limits, s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// A level tried with no frame heard at it for this long (from when it became the one
    /// tried, or its last frame) counts as failed.
    pub level_secs: f64,
    /// No data frame heard this long ends the search.
    pub silent_secs: f64,
    /// The whole search ends this long after it started.
    pub total_secs: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { level_secs: 30.0, silent_secs: 30.0, total_secs: 90.0 }
    }
}

/// How the search ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The levels were judged to the end of the search.
    Found,
    /// The search's time ran out.
    Budget,
    /// No data frames were heard for `Limits::silent_secs`.
    Silent,
    /// The way ended first.
    WayEnded,
}

impl End {
    pub fn code(self) -> &'static str {
        match self {
            End::Found => "found",
            End::Budget => "budget",
            End::Silent => "silent",
            End::WayEnded => "ended",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [End::Found, End::Budget, End::Silent, End::WayEnded].into_iter().find(|e| e.code() == s)
    }
}

/// The search for the highest level that carries frames: the predicted level first, then up
/// while levels pass and down while they fail.
#[derive(Clone, Debug, PartialEq)]
pub struct Bracket {
    /// The levels of the mode, lowest first.
    chain: Vec<u32>,
    /// The level the S/N predicts, and that S/N (NaN: no reading).
    pub predicted: u32,
    pub snr: f64,
    /// The level being tried (None once done).
    pub target: Option<u32>,
    /// Frames heard at each level while it was tried: (good, all).
    pub tally: BTreeMap<u32, (u32, u32)>,
    /// Every data frame heard during the search, at the level it was sent: (good, all).
    pub heard: BTreeMap<u32, (u32, u32)>,
    /// The levels judged: (level, carried).
    pub judged: Vec<(u32, bool)>,
    /// The highest level that carried frames.
    pub best: Option<u32>,
    /// How and when the search ended.
    pub end: Option<End>,
    pub t_end: Option<f64>,
    limits: Limits,
    t0: f64,
    t_level: f64,
    t_heard: f64,
    off: u32,
}

impl Bracket {
    /// `chain`: the mode's levels up to the highest the link may use, lowest first; `t`: now.
    pub fn new(chain: Vec<u32>, predicted: u32, snr: f64, t: f64, limits: Limits) -> Self {
        let p = Self::snap(&chain, predicted);
        Bracket { chain, predicted: p, snr, target: Some(p), tally: BTreeMap::new(), heard: BTreeMap::new(), judged: Vec::new(),
                  best: None, end: None, t_end: None, limits, t0: t, t_level: t, t_heard: t, off: 0 }
    }

    /// The highest level of `chain` not above `l` (clamped to the chain).
    fn snap(chain: &[u32], l: u32) -> u32 {
        let lo = chain.first().copied().unwrap_or(1);
        let hi = chain.last().copied().unwrap_or(1);
        let p = l.clamp(lo, hi);
        chain.iter().copied().filter(|&x| x <= p).max().unwrap_or(lo)
    }

    pub fn done(&self) -> bool {
        self.target.is_none()
    }

    /// The level the receive side steers to now: the level being tried, or, once one good
    /// frame more would judge it carrying, the level above it (the answer to that frame
    /// already moves the sender up; a failure answers with a repeat request).
    pub fn steer(&self) -> Option<u32> {
        let t = self.target?;
        let (g, n) = self.tally.get(&t).copied().unwrap_or_default();
        if g + 1 >= PASS_FRAMES && g == n {
            let i = self.chain.iter().position(|&l| l == t)?;
            if let Some(u) = self.chain.get(i + 1).copied().filter(|&u| self.passed(u) != Some(false)) {
                return Some(u);
            }
        }
        Some(t)
    }

    fn passed(&self, l: u32) -> Option<bool> {
        self.judged.iter().rev().find(|j| j.0 == l).map(|j| j.1)
    }

    /// A newer S/N reading predicts `level`: while no level has failed, a prediction above
    /// the level tried moves the search there.
    pub fn repredict(&mut self, t: f64, level: u32) -> Option<u32> {
        let cur = self.target?;
        let p = Self::snap(&self.chain, level);
        if p <= cur || self.judged.iter().any(|j| !j.1) || self.passed(p).is_some() {
            return None;
        }
        self.target = Some(p);
        self.t_level = t;
        self.off = 0;
        self.target
    }

    /// A data frame heard at `level` at `t`; returns the level to try next when it changes
    /// (None: the same, or done). A frame that failed below the target and above the best
    /// level judges the target failed and makes the level it failed at the one tried.
    pub fn frame(&mut self, t: f64, level: u32, good: bool) -> Option<u32> {
        let tg = self.target?;
        self.t_heard = t;
        let h = self.heard.entry(level).or_default();
        h.1 += 1;
        h.0 += good as u32;
        if level != tg && !good && level < tg && level > self.best.unwrap_or(0) && self.chain.contains(&level) {
            // a failure on the way up to the target (a jump, or the repeat after one): the
            // target is judged failed and the search goes on at the level that failed
            self.judged.push((tg, false));
            self.off = 0;
            self.t_level = t;
            let e = self.tally.entry(level).or_default();
            e.1 += 1;
            self.target = Some(level).filter(|_| (self.judged.len() as u32) < MAX_STEPS);
            if self.target.is_none() {
                self.conclude(t, End::Found);
            }
            return self.target;
        }
        if level != tg {
            self.off += 1;
            if self.off < OFF_MAX {
                return None;
            }
            return self.judge(t, tg, false);
        }
        self.off = 0;
        self.t_level = t;
        let e = self.tally.entry(tg).or_default();
        e.1 += 1;
        e.0 += good as u32;
        let (g, n) = *e;
        if g >= PASS_FRAMES {
            return self.judge(t, tg, true);
        }
        if n - g > TRY_FRAMES - PASS_FRAMES {
            return self.judge(t, tg, false);
        }
        None
    }

    /// The time limits at `t`: a level not judged in time fails; silence or the search's
    /// time ends it. Returns true when the search ended.
    pub fn tick(&mut self, t: f64) -> bool {
        let Some(tg) = self.target else { return false };
        if t - self.t_heard >= self.limits.silent_secs {
            self.conclude(t, End::Silent);
        } else if t - self.t0 >= self.limits.total_secs {
            self.conclude(t, End::Budget);
        } else if t - self.t_level >= self.limits.level_secs {
            self.judge(t, tg, false);
        }
        self.done()
    }

    /// Ends the search at `t` (nothing more is judged): the best level is the highest that
    /// was judged carrying or whose frames heard carry.
    pub fn conclude(&mut self, t: f64, why: End) {
        if self.end.is_some() {
            return;
        }
        self.target = None;
        self.end = Some(why);
        self.t_end = Some(t);
        let heard = self.heard.iter().filter(|&(_, &(g, n))| carries(g, n)).map(|(&l, _)| l).max();
        self.best = self.best.max(heard);
    }

    fn judge(&mut self, t: f64, l: u32, ok: bool) -> Option<u32> {
        self.off = 0;
        self.t_level = t;
        self.judged.push((l, ok));
        let i = self.chain.iter().position(|&x| x == l).unwrap_or(0);
        let next = if ok {
            self.best = Some(self.best.map_or(l, |b| b.max(l)));
            self.chain.get(i + 1).copied().filter(|&u| self.passed(u) != Some(false))
        } else {
            // down past the levels whose frames heard already failed (none good, at least
            // `TRY_FRAMES - PASS_FRAMES + 1` failed): judged failed with no further try
            let mut j = i;
            loop {
                if j == 0 || self.best.is_some_and(|b| b >= self.chain[j - 1]) {
                    break None;
                }
                let d = self.chain[j - 1];
                let (g, n) = self.heard.get(&d).copied().unwrap_or_default();
                if g == 0 && n > TRY_FRAMES - PASS_FRAMES && (self.judged.len() as u32) < MAX_STEPS {
                    self.judged.push((d, false));
                    j -= 1;
                    continue;
                }
                break Some(d);
            }
        };
        self.target = next.filter(|_| (self.judged.len() as u32) < MAX_STEPS);
        if self.target.is_none() {
            self.conclude(t, End::Found);
        }
        self.target
    }

    /// Each level with frames heard or judged: (level, good, all), lowest first.
    pub fn tried(&self) -> Vec<(u32, u32, u32)> {
        let mut m = self.heard.clone();
        for &(l, _) in &self.judged {
            m.entry(l).or_default();
        }
        m.into_iter().map(|(l, (g, n))| (l, g, n)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn br(chain: Vec<u32>, p: u32, snr: f64) -> Bracket {
        Bracket::new(chain, p, snr, 0.0, Limits::default())
    }

    fn run(b: &mut Bracket, carries: impl Fn(u32) -> bool) -> u32 {
        let mut n = 0;
        while let Some(t) = b.target {
            b.frame(n as f64, t, carries(t));
            n += 1;
            assert!(n < 100);
        }
        n
    }

    /// A small deterministic generator (xorshift).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[test]
    fn climbs_to_the_top_from_the_prediction() {
        let mut b = br((1..=16).collect(), 14, 30.0);
        run(&mut b, |_| true);
        assert_eq!(b.best, Some(16));
        assert_eq!(b.judged, vec![(14, true), (15, true), (16, true)]);
        assert_eq!(b.tally[&14], (2, 2));
        assert_eq!(b.end, Some(End::Found));
    }

    #[test]
    fn steps_down_until_a_level_carries() {
        let mut b = br((1..=13).collect(), 11, 20.0);
        run(&mut b, |l| l <= 8);
        assert_eq!(b.best, Some(8));
        assert_eq!(b.judged, vec![(11, false), (10, false), (9, false), (8, true)]);
        // two failures judge a level at once
        assert_eq!(b.tally[&11], (0, 2));
    }

    /// The steered level fails between repeats heard lower: the failures count at it (the
    /// repeats at their own level), the second judges it and the steering steps down one.
    #[test]
    fn a_failed_target_steps_the_steering_down() {
        let mut b = br((1..=16).collect(), 16, 35.0);
        assert_eq!(b.frame(1.0, 16, false), None);
        assert_eq!(b.steer(), Some(16));
        assert_eq!(b.frame(2.0, 13, true), None);
        assert_eq!(b.steer(), Some(16));
        assert_eq!(b.frame(3.0, 16, false), Some(15));
        assert_eq!(b.judged, vec![(16, false)]);
        assert_eq!(b.steer(), Some(15));
        b.frame(4.0, 15, false);
        b.frame(5.0, 13, true);
        assert_eq!(b.frame(6.0, 15, false), Some(14));
        b.frame(7.0, 14, true);
        assert_eq!(b.frame(8.0, 14, true), None);
        assert_eq!((b.best, b.end), (Some(14), Some(End::Found)));
        assert_eq!(b.heard[&13], (2, 2));
    }

    /// The sender climbs toward the target and fails below it (L11 and up do not carry, the
    /// target L16): the target is judged failed at once and the search goes on down from the
    /// level that failed, not held at a target the sender never reaches.
    #[test]
    fn a_failure_below_the_target_moves_the_search_there() {
        let mut b = br((1..=16).collect(), 16, 37.0);
        assert_eq!(b.frame(1.0, 10, true), None);
        assert_eq!(b.frame(2.0, 14, false), Some(14));
        assert_eq!(b.judged, vec![(16, false)]);
        assert_eq!(b.tally[&14], (0, 1));
        assert_eq!(b.frame(3.0, 12, false), Some(12));
        assert_eq!(b.frame(4.0, 12, false), Some(11));
        assert_eq!(b.frame(5.0, 11, false), None);
        assert_eq!(b.frame(6.0, 11, false), Some(10));
        assert_eq!(b.frame(7.0, 10, true), None);
        assert_eq!(b.frame(8.0, 10, true), None);
        assert_eq!((b.best, b.end), (Some(10), Some(End::Found)));
        assert_eq!(b.judged, vec![(16, false), (14, false), (12, false), (11, false), (10, true)]);
        // a failure at or under the best level carried is no reason to look lower
        let mut b = br((1..=16).collect(), 8, 30.0);
        b.frame(1.0, 8, true);
        b.frame(2.0, 8, true);
        assert_eq!(b.target, Some(9));
        assert_eq!(b.frame(3.0, 8, false), None);
        assert_eq!(b.target, Some(9));
    }

    /// A level judged failed steps the search down past the levels below it whose frames
    /// heard all failed (the repeats of the steered climbs), straight to one not yet tried.
    #[test]
    fn steps_down_past_levels_already_failed() {
        let mut b = br((1..=16).collect(), 13, 35.0);
        b.frame(1.0, 10, true);
        b.frame(2.0, 13, false);
        b.heard.insert(12, (0, 2));
        assert_eq!(b.frame(3.0, 13, false), Some(11));
        assert_eq!(b.judged, vec![(13, false), (12, false)]);
    }

    #[test]
    fn one_above_fails() {
        let mut b = br((1..=13).collect(), 9, 20.0);
        run(&mut b, |l| l <= 10);
        assert_eq!(b.best, Some(10));
        assert_eq!(b.judged, vec![(9, true), (10, true), (11, false)]);
    }

    #[test]
    fn steers_ahead_of_the_judgement() {
        let mut b = br((1..=13).collect(), 5, 20.0);
        assert_eq!(b.steer(), Some(5));
        b.frame(1.0, 5, true);
        assert_eq!(b.steer(), Some(6));
        b.frame(2.0, 5, false);
        assert_eq!(b.steer(), Some(5));
        let mut b = br((1..=13).collect(), 13, 30.0);
        b.frame(1.0, 13, true);
        assert_eq!(b.steer(), Some(13));
    }

    #[test]
    fn two_of_three_carry() {
        let mut b = br((1..=13).collect(), 5, 20.0);
        assert_eq!(b.frame(1.0, 5, true), None);
        assert_eq!(b.frame(2.0, 5, false), None);
        assert_eq!(b.frame(3.0, 5, true), Some(6));
        assert_eq!(b.best, Some(5));
    }

    #[test]
    fn a_level_never_reached_fails() {
        let mut b = br((1..=13).collect(), 12, 30.0);
        for i in 0..OFF_MAX - 1 {
            assert_eq!(b.frame(i as f64, 4, true), None);
        }
        assert_eq!(b.frame(10.0, 4, true), Some(11));
        assert_eq!(b.judged, vec![(12, false)]);
        // the frames heard below count at their own level
        assert_eq!(b.heard[&4], (OFF_MAX, OFF_MAX));
        assert!(b.tried().contains(&(12, 0, 0)));
    }

    #[test]
    fn bounded_and_clamped() {
        let mut b = br((1..=16).collect(), 16, 40.0);
        assert_eq!(b.predicted, 16);
        run(&mut b, |_| false);
        assert_eq!(b.best, None);
        assert_eq!(b.judged.len() as u32, MAX_STEPS);
        assert!(b.done());
        let b = br(vec![1, 2, 3, 4], 9, 40.0);
        assert_eq!(b.target, Some(4));
        let b = br(vec![1, 2, 3, 4], 0, 0.0);
        assert_eq!(b.target, Some(1));
    }

    /// Random 30-60 % frame losses at every level, the sender forced one level down after
    /// each loss: the search always ends within its time, with every frame heard counted.
    #[test]
    fn ends_under_random_losses_and_forced_steps() {
        for seed in 1..=200u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let loss = 0.3 + 0.3 * rng.next();
            let lim = Limits { level_secs: 25.0, silent_secs: 20.0, total_secs: 90.0 };
            let mut b = Bracket::new((1..=13).collect(), 3 + (seed % 9) as u32, 20.0, 0.0, lim);
            let mut sender = 5u32;
            let mut sent = 0;
            let mut t = 0.0;
            while !b.done() {
                t += 2.0;
                if !b.tick(t) {
                    let good = rng.next() >= loss;
                    b.frame(t, sender, good);
                    sent += 1;
                    let want = b.steer().unwrap_or(sender);
                    // a loss: the repeat path's one level down; a good frame: toward the target (+3 at most)
                    sender = if good { (sender + 3).min(want).max(sender.saturating_sub(1)).max(1) } else { sender.saturating_sub(1).max(1) };
                }
                assert!(t <= lim.total_secs + 2.0, "seed {seed}: the search outlived its time");
            }
            let n: u32 = b.tried().iter().map(|x| x.2).sum();
            assert_eq!(n, sent, "seed {seed}: frames not counted");
            assert!(!b.tried().is_empty());
            assert!(b.end.is_some() && b.t_end.is_some());
            if let Some(best) = b.best {
                let (g, n) = b.heard.get(&best).copied().unwrap_or_default();
                assert!(b.judged.contains(&(best, true)) || carries(g, n), "seed {seed}");
            }
        }
    }

    #[test]
    fn silence_ends_the_search() {
        let lim = Limits { level_secs: 30.0, silent_secs: 20.0, total_secs: 90.0 };
        let mut b = Bracket::new((1..=13).collect(), 9, 20.0, 0.0, lim);
        b.frame(1.0, 9, true);
        b.frame(2.0, 7, true);
        b.frame(3.0, 7, true);
        assert!(!b.tick(10.0));
        assert!(b.tick(23.0));
        assert_eq!(b.end, Some(End::Silent));
        // the level forced below carried its frames
        assert_eq!(b.best, Some(7));
        assert_eq!(b.tried(), vec![(7, 2, 2), (9, 1, 1)]);
    }

    #[test]
    fn a_level_not_reached_in_time_fails_and_the_budget_ends_it() {
        let lim = Limits { level_secs: 10.0, silent_secs: 60.0, total_secs: 35.0 };
        let mut b = Bracket::new((1..=13).collect(), 9, 20.0, 0.0, lim);
        let mut t = 0.0;
        while !b.done() {
            t += 1.0;
            b.frame(t, 5, t as u32 % 2 == 0);
            b.tick(t);
        }
        assert_eq!(b.end, Some(End::Budget));
        assert!(t <= 35.0);
        assert!(b.judged.iter().all(|j| !j.1));
        // L5: half its frames good: not carrying
        assert_eq!(b.best, None);
        assert!(b.tried().iter().any(|x| x.0 == 5 && x.2 > 0));
    }

    #[test]
    fn the_way_ending_concludes() {
        let mut b = br((1..=13).collect(), 11, 28.0);
        b.frame(1.0, 11, true);
        b.frame(2.0, 11, false);
        b.conclude(3.0, End::WayEnded);
        assert!(b.done());
        assert_eq!(b.best, None);
        assert_eq!(b.tried(), vec![(11, 1, 2)]);
        assert_eq!(b.t_end, Some(3.0));
    }

    #[test]
    fn a_higher_reading_moves_the_search_up() {
        let mut b = br((1..=16).collect(), 5, 16.0);
        b.frame(1.0, 5, true);
        b.frame(2.0, 5, true);
        assert_eq!(b.target, Some(6));
        assert_eq!(b.repredict(3.0, 14), Some(14));
        assert_eq!(b.repredict(4.0, 10), None);
        b.frame(5.0, 14, false);
        b.frame(6.0, 14, false);
        assert_eq!(b.target, Some(13));
        // after a failure the prediction no longer moves it
        assert_eq!(b.repredict(7.0, 16), None);
    }
}
