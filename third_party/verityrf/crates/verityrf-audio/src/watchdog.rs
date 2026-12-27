//! MISSING SOUNDCARD: the input or output device is gone when its reader / writer ended or
//! when no input samples came for `AUDIO_STALL` s; it is back when samples come again (a
//! restarted source) and the output is alive.

/// s without input samples: the sound card is gone.
pub const AUDIO_STALL: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    /// The device just failed (the host sends MISSING SOUNDCARD).
    Missing,
    /// Samples again.
    Back,
}

#[derive(Debug, Clone)]
pub struct AudioWatch {
    last_n: i64,
    last_t: f64,
    pub dead: bool,
    /// When the device last went missing.
    pub dead_since: f64,
}

impl AudioWatch {
    pub fn new(t: f64) -> Self {
        Self { last_n: -1, last_t: t, dead: false, dead_since: t }
    }

    /// One look (every 0.5 s): `n` input samples so far, whether the input
    /// reader and the output writer are alive.
    pub fn step(&mut self, t: f64, n: i64, in_alive: bool, out_alive: bool) -> Option<Watch> {
        if n != self.last_n {
            self.last_n = n;
            self.last_t = t;
        }
        let stalled = t - self.last_t > AUDIO_STALL;
        let dead = !in_alive || stalled || !out_alive;
        if dead && !self.dead {
            self.dead = true;
            self.dead_since = t;
            return Some(Watch::Missing);
        }
        if !dead && self.dead && out_alive {
            self.dead = false;
            return Some(Watch::Back);
        }
        None
    }
}

impl AudioWatch {
    /// What makes the device count as gone at `t` (after a `step` at `t`).
    pub fn why(&self, t: f64, in_alive: bool, out_alive: bool) -> String {
        let mut v = Vec::new();
        if !in_alive {
            v.push("the input is being reopened".to_string());
        } else if t - self.last_t > AUDIO_STALL {
            v.push(format!("no input samples for {:.1} s", t - self.last_t));
        }
        if !out_alive {
            v.push("the output is being reopened".to_string());
        }
        v.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stall_and_return() {
        let mut w = AudioWatch::new(0.0);
        let mut n = 0;
        let mut t = 0.0;
        for _ in 0..10 {
            t += 0.5;
            n += 24000;
            assert_eq!(w.step(t, n, true, true), None);
        }
        // the input stops: missing 3 s on (at the first look past it), once
        let stop = t;
        let mut got = None;
        while got.is_none() {
            t += 0.5;
            got = w.step(t, n, true, true);
        }
        assert_eq!(got, Some(Watch::Missing));
        assert!(t - stop > AUDIO_STALL && t - stop <= AUDIO_STALL + 0.5);
        assert_eq!(w.step(t + 0.5, n, true, true), None);
        assert_eq!(w.step(t + 1.0, n + 480, true, true), Some(Watch::Back));
        // the writer dies
        assert_eq!(w.step(t + 1.5, n + 960, true, false), Some(Watch::Missing));
        assert_eq!(w.step(t + 2.0, n + 1440, true, false), None);
    }
}
