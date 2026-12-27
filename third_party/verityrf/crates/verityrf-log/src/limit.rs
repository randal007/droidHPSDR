//! Log lines bounded however often a message repeats: one [`Limiter`] per message, and
//! [`Keyed`], a limiter for every message shape a logger sees (the call site and the text with
//! its numbers taken out).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// What to do with one occurrence of a repeating log message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Say {
    /// Log it.
    Line,
    /// Count it only.
    Quiet,
    /// Log it with the count of those not logged since the last line or summary.
    Summary { repeated: u64, secs: f64 },
}

/// The first `first` occurrences of a message are logged; after that one summary at most every
/// `every` s counts those not logged. After `every` s with none, the next ones are logged again.
#[derive(Debug, Clone)]
pub struct Limiter {
    first: u32,
    every: f64,
    shown: u32,
    quiet: u64,
    since: f64,
    last: f64,
}

/// Lines logged before a repeating message is summarised.
pub const LOG_FIRST: u32 = 3;
/// Seconds between summaries of a repeating message.
pub const LOG_EVERY: f64 = 60.0;
/// Lines of one repeating info message logged before it is summarised.
pub const INFO_FIRST: u32 = 10;

impl Limiter {
    pub fn new(first: u32, every: f64) -> Self {
        Self { first, every, shown: 0, quiet: 0, since: 0.0, last: f64::NEG_INFINITY }
    }

    /// One occurrence at wall time `t`.
    pub fn hit(&mut self, t: f64) -> Say {
        if self.quiet == 0 && t - self.last > self.every {
            self.shown = 0;
        }
        self.last = t;
        if self.shown < self.first {
            self.shown += 1;
            if self.shown == self.first {
                self.since = t;
            }
            return Say::Line;
        }
        self.quiet += 1;
        if t - self.since >= self.every {
            return self.summary(t);
        }
        Say::Quiet
    }

    /// At wall time `t`: the summary of occurrences not logged, when one is due.
    pub fn flush(&mut self, t: f64) -> Option<Say> {
        if self.quiet > 0 && t - self.since >= self.every {
            return Some(self.summary(t));
        }
        None
    }

    /// Nothing waits to be counted and the last occurrence is more than `every` s before `t`
    /// (the limiter is back at its start).
    pub fn idle(&self, t: f64) -> bool {
        self.quiet == 0 && t - self.last > self.every
    }

    fn summary(&mut self, t: f64) -> Say {
        let s = Say::Summary { repeated: self.quiet, secs: t - self.since };
        self.quiet = 0;
        self.since = t;
        s
    }
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new(LOG_FIRST, LOG_EVERY)
    }
}

/// `msg` as `say` tells: itself for `Line`, with the count for `Summary`, None for `Quiet`.
pub fn said(say: Say, msg: &str) -> Option<String> {
    match say {
        Say::Line => Some(msg.to_string()),
        Say::Quiet => None,
        Say::Summary { repeated, secs } => Some(format!("{msg} (repeated {repeated} times in the last {secs:.0} s)")),
    }
}

/// Log `msg` at `level` under `target` as `say` tells (nothing for `Quiet`).
pub fn log_said(target: &str, level: log::Level, say: Say, msg: &str) {
    if let Some(m) = said(say, msg) {
        log::log!(target: target, level, "{m}");
    }
}

/// A message's text with every run of digits as one `#` and cut to 160 characters: the
/// messages one loop repeats with changing numbers share it.
pub fn shape(text: &str) -> String {
    let mut s = String::with_capacity(text.len().min(160));
    let mut digits = false;
    for (n, c) in text.chars().enumerate() {
        if n >= 160 {
            break;
        }
        if c.is_ascii_digit() {
            if !digits {
                s.push('#');
            }
            digits = true;
        } else {
            s.push(c);
            digits = false;
        }
    }
    s
}

/// One message shape's limiter and what a summary of it says.
struct Slot {
    lim: Limiter,
    level: log::Level,
    target: String,
    text: String,
}

/// A summary due: the level, target and text of the last occurrence, and the count.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub level: log::Level,
    pub target: String,
    pub text: String,
    pub say: Say,
}

/// A [`Limiter`] per message shape (target, call site, [`shape`] of the text): errors and
/// warnings are logged [`LOG_FIRST`] times, info messages [`INFO_FIRST`] times, then
/// summarised every [`LOG_EVERY`] s; debug and trace messages are not limited.
pub struct Keyed {
    map: HashMap<u64, Slot>,
    cap: usize,
}

/// Message shapes kept at most (idle ones are dropped first; past it every limiter starts
/// again).
pub const KEYED_CAP: usize = 4096;

impl Default for Keyed {
    fn default() -> Self {
        Self { map: HashMap::new(), cap: KEYED_CAP }
    }
}

impl Keyed {
    /// One message at wall time `t`.
    pub fn hit(&mut self, level: log::Level, target: &str, site: (Option<&str>, Option<u32>), text: &str, t: f64) -> Say {
        let first = match level {
            log::Level::Error | log::Level::Warn => LOG_FIRST,
            log::Level::Info => INFO_FIRST,
            _ => return Say::Line,
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (level as usize, target, site, shape(text)).hash(&mut h);
        let key = h.finish();
        if self.map.len() >= self.cap && !self.map.contains_key(&key) {
            self.map.retain(|_, s| !s.lim.idle(t));
            if self.map.len() >= self.cap {
                self.map.clear();
            }
        }
        let slot = self.map.entry(key).or_insert_with(|| Slot {
            lim: Limiter::new(first, LOG_EVERY),
            level,
            target: target.to_string(),
            text: String::new(),
        });
        let say = slot.lim.hit(t);
        if say == Say::Quiet {
            if slot.text != text {
                slot.text.clear();
                slot.text.push_str(text);
            }
        } else {
            slot.text.clear();
        }
        say
    }

    /// At wall time `t`: the summaries due of messages that have stopped repeating or slowed.
    pub fn flush(&mut self, t: f64) -> Vec<Due> {
        let mut out = Vec::new();
        for s in self.map.values_mut() {
            if let Some(say) = s.lim.flush(t) {
                out.push(Due { level: s.level, target: s.target.clone(), text: s.text.clone(), say });
            }
        }
        out
    }

    /// Message shapes held.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_first_then_summaries() {
        let mut l = Limiter::new(3, 60.0);
        // 1000 occurrences a second for five minutes
        let mut lines = 0;
        let mut sums = Vec::new();
        let mut t = 0.0;
        for _ in 0..300_000 {
            match l.hit(t) {
                Say::Line => lines += 1,
                Say::Quiet => {}
                Say::Summary { repeated, secs } => sums.push((t, repeated, secs)),
            }
            t += 0.001;
        }
        assert_eq!(lines, 3);
        // one summary a minute, each counting the minute's occurrences not logged
        assert_eq!(sums.len(), 4);
        for (k, &(at, n, secs)) in sums.iter().enumerate() {
            assert!((at - 60.0 * (k + 1) as f64).abs() < 0.01, "{at}");
            assert!((59_990..=60_001).contains(&n), "{n}");
            assert!((secs - 60.0).abs() < 0.01);
        }
        let counted: u64 = sums.iter().map(|s| s.1).sum::<u64>() + 3;
        assert!(300_000 - counted < 60_000);
        // the rest comes out once the minute is up
        assert_eq!(l.flush(t), None);
        match l.flush(t + 60.0) {
            Some(Say::Summary { repeated, .. }) => assert!(repeated > 0),
            o => panic!("{o:?}"),
        }
        assert_eq!(l.flush(t + 200.0), None);
        assert!(l.idle(t + 200.0));
        // after a calm minute the next occurrences are logged again
        assert_eq!(l.hit(t + 300.0), Say::Line);
        assert_eq!(l.hit(t + 300.1), Say::Line);
        assert_eq!(l.hit(t + 300.2), Say::Line);
        assert_eq!(l.hit(t + 300.3), Say::Quiet);
        assert!(!l.idle(t + 300.3));
    }

    #[test]
    fn limiter_sparse_messages_all_logged() {
        let mut l = Limiter::new(3, 60.0);
        for k in 0..20 {
            assert_eq!(l.hit(k as f64 * 61.0), Say::Line);
        }
    }

    #[test]
    fn shapes() {
        assert_eq!(shape("overrun at 12345, 3 ms"), "overrun at #, # ms");
        assert_eq!(shape("overrun at 99, 12 ms"), "overrun at #, # ms");
        assert_eq!(shape(&"x".repeat(500)).len(), 160);
        assert_eq!(said(Say::Summary { repeated: 7, secs: 60.2 }, "m").unwrap(), "m (repeated 7 times in the last 60 s)");
        assert_eq!(said(Say::Quiet, "m"), None);
    }

    #[test]
    fn keyed_by_site_and_shape() {
        let mut k = Keyed::default();
        let site = (Some("a.rs"), Some(10));
        let w = log::Level::Warn;
        // one site, numbers changing: limited together
        let says: Vec<Say> = (0..10).map(|n| k.hit(w, "t", site, &format!("lost {n}"), 0.0)).collect();
        assert_eq!(says.iter().filter(|s| **s == Say::Line).count(), 3);
        // another text at the same site, another site, another level: each its own
        assert_eq!(k.hit(w, "t", site, "other", 0.0), Say::Line);
        assert_eq!(k.hit(w, "t", (Some("a.rs"), Some(11)), "lost 1", 0.0), Say::Line);
        assert_eq!(k.hit(log::Level::Error, "t", site, "lost 1", 0.0), Say::Line);
        // info: ten lines; debug: every one
        assert_eq!((0..20).filter(|_| k.hit(log::Level::Info, "t", site, "i", 0.0) == Say::Line).count(), 10);
        assert!((0..1000).all(|_| k.hit(log::Level::Debug, "t", site, "d", 0.0) == Say::Line));
        // the summary due names the last text and the count
        let due = k.flush(61.0);
        let d = due.iter().find(|d| d.text == "lost 9").unwrap();
        assert_eq!(d.say, Say::Summary { repeated: 7, secs: 61.0 });
        assert_eq!(d.level, w);
        assert!(k.flush(62.0).is_empty());
    }

    #[test]
    fn keyed_is_bounded() {
        let mut k = Keyed { map: HashMap::new(), cap: 100 };
        for n in 0..10_000 {
            let text = format!("{}", (b'a' + (n % 26) as u8) as char).repeat(1 + n / 26);
            k.hit(log::Level::Warn, "t", (None, None), &text, n as f64);
            assert!(k.len() <= 100);
        }
    }
}
