//! Keeping a stream going when its device fails: the delays between reopen attempts
//! ([`Backoff`]), log lines bounded however often a failure repeats ([`Limiter`]), and silence
//! fed to the input while it has no device ([`GapFill`], [`Gap`]) so its stream position keeps
//! pace with the wall clock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::input::Input;
use crate::{now, RATE};

/// Delays between reopen attempts: `first`, doubled after each failure up to `cap`.
#[derive(Debug, Clone)]
pub struct Backoff {
    first: f64,
    cap: f64,
    next: f64,
}

/// The first delay before reopening a failed device, s.
pub const BACKOFF_FIRST: f64 = 0.05;
/// The longest delay between reopen attempts, s.
pub const BACKOFF_CAP: f64 = 2.0;
/// A reopened stream that lasts this long counts as recovered (the delays start again from
/// the first), s.
pub const BACKOFF_HEALTHY: f64 = 10.0;

impl Backoff {
    pub fn new(first: f64, cap: f64) -> Self {
        Self { first, cap, next: first }
    }

    /// The delay before the next attempt (each call doubles the one after, up to the cap).
    pub fn delay(&mut self) -> f64 {
        let d = self.next;
        self.next = (self.next * 2.0).min(self.cap);
        d
    }

    /// Start again from the first delay.
    pub fn reset(&mut self) {
        self.next = self.first;
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new(BACKOFF_FIRST, BACKOFF_CAP)
    }
}

pub use verityrf_log::limit::{log_said, Limiter, Say, LOG_EVERY, LOG_FIRST};

/// Silence fed to an input that has lost its device, at the stream's rate, so the stream's
/// position goes on advancing with the wall clock (the gap reads as digital silence).
pub struct GapFill {
    input: Arc<Input>,
    rate: u32,
    t0: f64,
    fed: i64,
    zeros: Vec<f32>,
}

impl GapFill {
    /// The device went away at wall time `t0`; `rate`: the stream's sample rate.
    pub fn new(input: Arc<Input>, rate: u32, t0: f64) -> Self {
        Self { input, rate, t0, fed: 0, zeros: vec![0.0; (rate / 100).max(1) as usize] }
    }

    /// Feed the silence due by wall time `t` (in reads of 10 ms, each stamped `t`).
    pub fn to(&mut self, t: f64) {
        let due = ((t - self.t0).max(0.0) * self.rate as f64) as i64;
        while self.fed < due {
            let k = ((due - self.fed) as usize).min(self.zeros.len());
            self.input.feed_at(&self.zeros[..k], t);
            self.fed += k as i64;
        }
    }

    /// Samples fed so far.
    pub fn fed(&self) -> i64 {
        self.fed
    }
}

/// An input's device away: silence from the moment its next sample was due until the reopened
/// device's first samples arrive (a stream may deliver its first samples well after it opens),
/// the input marked dead meanwhile. Shared by the reader (`arrived`, on every read: one atomic
/// load while no gap is open) and the supervisor reopening the device.
#[derive(Default)]
pub struct Gap {
    open: AtomicBool,
    fill: Mutex<Option<GapFill>>,
}

impl Gap {
    pub fn new() -> Arc<Gap> {
        Arc::new(Gap::default())
    }

    /// The device failed at wall time `t`: `input` is marked dead and silence is due from the
    /// time its next sample was due (an overrun loses what came just before the error too);
    /// `rate`: the stream's rate.
    pub fn begin(&self, input: &Arc<Input>, rate: u32, t: f64) {
        input.set_alive(false);
        let due = if rate == RATE {
            let fed = input.lock().fed();
            input.time_of(fed).min(t)
        } else {
            t
        };
        *self.fill.lock().unwrap_or_else(|e| e.into_inner()) = Some(GapFill::new(input.clone(), rate, due));
        self.open.store(true, Ordering::SeqCst);
    }

    /// Feed the silence due by wall time `t` (while the gap is open).
    pub fn to(&self, t: f64) {
        if let Some(f) = self.fill.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            f.to(t);
        }
    }

    /// Reader side, before feeding `frames` samples (at `rate`) that just arrived: an open
    /// gap is filled up to their start and closed, and the input is alive again.
    pub fn arrived(&self, input: &Input, frames: usize, rate: u32) {
        if !self.open.load(Ordering::Relaxed) {
            return;
        }
        if let Some(mut f) = self.fill.lock().unwrap_or_else(|e| e.into_inner()).take() {
            f.to(now() - frames as f64 / rate as f64);
        }
        self.open.store(false, Ordering::SeqCst);
        input.set_alive(true);
    }

    /// Whether a gap is open.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_cap_and_resets() {
        let mut b = Backoff::new(0.05, 2.0);
        let d: Vec<f64> = (0..8).map(|_| b.delay()).collect();
        assert_eq!(d, vec![0.05, 0.1, 0.2, 0.4, 0.8, 1.6, 2.0, 2.0]);
        b.reset();
        assert_eq!(b.delay(), 0.05);
        // the default: 50 ms on, never above 2 s
        let mut b = Backoff::default();
        assert_eq!(b.delay(), BACKOFF_FIRST);
        assert!((0..100).map(|_| b.delay()).all(|d| d <= BACKOFF_CAP));
    }

    #[test]
    fn gap_fill_keeps_pace_with_the_clock() {
        let inp = Arc::new(Input::link());
        let mut g = GapFill::new(inp.clone(), 48000, 100.0);
        g.to(100.25);
        assert_eq!(g.fed(), 12000);
        g.to(100.25);
        assert_eq!(g.fed(), 12000);
        g.to(101.5);
        assert_eq!(g.fed(), 72000);
        assert_eq!(inp.n(), 72000);
        // an earlier time feeds nothing
        g.to(99.0);
        assert_eq!(inp.n(), 72000);
    }

    #[test]
    fn gap_lasts_until_the_first_samples() {
        // a stream fed for 1 s, then away 0.5 s; its device delivers again 0.3 s after it
        // reopened: the position is in step with the wall clock once samples come again
        let inp = Arc::new(Input::link());
        let t0 = now();
        for k in 0..100 {
            inp.feed_at(&[0.1; 480], t0 - 1.0 + 0.01 * (k + 1) as f64);
        }
        let g = Gap::new();
        g.arrived(&inp, 480, RATE);
        assert!(inp.alive() && !g.is_open());
        g.begin(&inp, RATE, t0);
        assert!(!inp.alive() && g.is_open());
        std::thread::sleep(std::time::Duration::from_millis(500));
        g.to(now());
        std::thread::sleep(std::time::Duration::from_millis(300));
        g.arrived(&inp, 480, RATE);
        inp.feed(&[0.1; 480]);
        assert!(inp.alive() && !g.is_open());
        let behind = (now() - (t0 - 1.0)) - inp.n() as f64 / RATE as f64;
        assert!(behind.abs() < 0.02, "{behind}");
    }
}
