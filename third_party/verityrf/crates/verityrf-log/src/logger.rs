//! The process's logger: every message through [`Keyed`] (repeating errors, warnings and info
//! messages summarised) in front of the logger that writes them, and the level setting.

use std::sync::{Arc, Mutex};

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::limit::{said, Keyed, Say};

/// The level names `log.level` takes, quietest first ("off": no log lines at all).
pub const LEVELS: [&str; 6] = ["off", "error", "warn", "info", "debug", "trace"];

/// A level name ("" : info).
pub fn parse_level(s: &str) -> Result<LevelFilter, String> {
    Ok(match s.trim().to_ascii_lowercase().as_str() {
        "off" => LevelFilter::Off,
        "error" => LevelFilter::Error,
        "warn" => LevelFilter::Warn,
        "" | "info" => LevelFilter::Info,
        "debug" => LevelFilter::Debug,
        "trace" => LevelFilter::Trace,
        o => return Err(format!("log level {o:?} (one of {})", LEVELS.join(", "))),
    })
}

/// Wall time, s since the epoch.
pub fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

struct State {
    keyed: Keyed,
    flushed: f64,
}

/// A logger in front of `inner`: each error, warning and info message is counted by its shape
/// and repeats are summarised ([`Keyed`]); debug and trace messages pass as they are.
pub struct Limited {
    inner: Box<dyn Log>,
    state: Mutex<State>,
    clock: fn() -> f64,
}

impl Limited {
    pub fn new(inner: Box<dyn Log>) -> Limited {
        Limited::with_clock(inner, wall)
    }

    /// With the wall clock `clock` (s).
    pub fn with_clock(inner: Box<dyn Log>, clock: fn() -> f64) -> Limited {
        Limited { inner, state: Mutex::new(State { keyed: Keyed::default(), flushed: f64::NEG_INFINITY }), clock }
    }

    /// Log the summaries due now (of messages that have stopped or slowed).
    pub fn flush_due(&self) {
        let t = (self.clock)();
        let due = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.flushed = t;
            s.keyed.flush(t)
        };
        for d in due {
            self.emit(d.level, &d.target, &d.text, d.say);
        }
    }

    fn emit(&self, level: Level, target: &str, text: &str, say: Say) {
        if let Some(m) = said(say, text) {
            self.inner.log(&Record::builder().level(level).target(target).args(format_args!("{m}")).build());
        }
    }
}

impl Log for Limited {
    fn enabled(&self, m: &Metadata) -> bool {
        self.inner.enabled(m)
    }

    fn log(&self, r: &Record) {
        if !self.inner.enabled(r.metadata()) {
            return;
        }
        if r.level() > Level::Info {
            self.inner.log(r);
            return;
        }
        let text = r.args().to_string();
        let t = (self.clock)();
        let (say, due) = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let say = s.keyed.hit(r.level(), r.target(), (r.file(), r.line()), &text, t);
            let due = if t - s.flushed >= 1.0 {
                s.flushed = t;
                s.keyed.flush(t)
            } else {
                Vec::new()
            };
            (say, due)
        };
        match say {
            Say::Line => self.inner.log(r),
            Say::Quiet => {}
            s => self.emit(r.level(), r.target(), &text, s),
        }
        for d in due {
            self.emit(d.level, &d.target, &d.text, d.say);
        }
    }

    fn flush(&self) {
        self.flush_due();
        self.inner.flush();
    }
}

struct Shared(Arc<Limited>);

impl Log for Shared {
    fn enabled(&self, m: &Metadata) -> bool {
        self.0.enabled(m)
    }

    fn log(&self, r: &Record) {
        self.0.log(r)
    }

    fn flush(&self) {
        self.0.flush()
    }
}

/// Seconds between the checks for summaries due.
pub const FLUSH_EVERY: f64 = 2.0;

/// Make `inner`, behind a [`Limited`], the process's logger at most at `max` (a thread logs
/// the summaries due every [`FLUSH_EVERY`] s). `max` Off: no logger, nothing logged.
pub fn install(inner: Box<dyn Log>, max: LevelFilter) -> Result<Option<Arc<Limited>>, log::SetLoggerError> {
    if max == LevelFilter::Off {
        log::set_max_level(LevelFilter::Off);
        return Ok(None);
    }
    let l = Arc::new(Limited::new(inner));
    log::set_boxed_logger(Box::new(Shared(l.clone())))?;
    log::set_max_level(max);
    let w = Arc::downgrade(&l);
    let _ = std::thread::Builder::new().name("verityrf-log".into()).spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs_f64(FLUSH_EVERY));
        match w.upgrade() {
            Some(l) => l.flush_due(),
            None => return,
        }
    });
    Ok(Some(l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NOW: AtomicU64 = AtomicU64::new(0);

    fn clock() -> f64 {
        NOW.load(Ordering::SeqCst) as f64 / 1000.0
    }

    #[derive(Default, Clone)]
    struct Lines(Arc<Mutex<Vec<(Level, String)>>>);

    impl Log for Lines {
        fn enabled(&self, m: &Metadata) -> bool {
            m.level() <= Level::Debug
        }
        fn log(&self, r: &Record) {
            self.0.lock().unwrap().push((r.level(), r.args().to_string()));
        }
        fn flush(&self) {}
    }

    fn rec(l: &Limited, level: Level, line: u32, text: &str) {
        l.log(&Record::builder().level(level).target("t").file(Some("x.rs")).line(Some(line))
            .args(format_args!("{text}")).build());
    }

    #[test]
    fn levels() {
        assert_eq!(parse_level("off").unwrap(), LevelFilter::Off);
        assert_eq!(parse_level(" WARN ").unwrap(), LevelFilter::Warn);
        assert_eq!(parse_level("").unwrap(), LevelFilter::Info);
        assert!(parse_level("loud").is_err());
        for n in LEVELS {
            assert!(parse_level(n).is_ok());
        }
    }

    #[test]
    fn an_hour_of_one_error_at_a_kilohertz() {
        NOW.store(1_000_000_000, Ordering::SeqCst);
        let lines = Lines::default();
        let l = Limited::with_clock(Box::new(lines.clone()), clock);
        // 3.6 million occurrences, the number in the text changing each time, with an
        // ordinary message now and then and debug lines that pass as they are
        for k in 0..3_600_000u64 {
            rec(&l, Level::Error, 7, &format!("input: POLLERR at sample {k}"));
            if k % 600_000 == 0 {
                rec(&l, Level::Info, 9, "link up");
                rec(&l, Level::Debug, 11, "detail");
            }
            NOW.fetch_add(1, Ordering::SeqCst);
        }
        NOW.fetch_add(120_000, Ordering::SeqCst);
        l.flush_due();
        let got = lines.0.lock().unwrap().clone();
        let errors: Vec<&String> = got.iter().filter(|(lv, _)| *lv == Level::Error).map(|(_, s)| s).collect();
        // three lines, then one summary a minute (60 in the hour, the last one flushed)
        assert!(errors.len() <= 3 + 61, "{}", errors.len());
        assert!(errors.len() >= 3 + 59, "{}", errors.len());
        assert!(errors[..3].iter().all(|s| !s.contains("repeated")));
        assert!(errors[3..].iter().all(|s| s.contains("(repeated ") && s.contains(" times in the last ")));
        let counted: u64 = 3 + errors[3..].iter().map(|s| {
            let n = s.split("(repeated ").nth(1).unwrap().split(' ').next().unwrap();
            n.parse::<u64>().unwrap()
        }).sum::<u64>();
        assert_eq!(counted, 3_600_000);
        let bytes: usize = got.iter().map(|(_, s)| s.len() + 1).sum();
        assert!(bytes < 10_000, "{bytes}");
        // the other messages were not held back by the flood
        assert_eq!(got.iter().filter(|(_, s)| s == "link up").count(), 6);
        assert_eq!(got.iter().filter(|(_, s)| s == "detail").count(), 6);
    }

    #[test]
    fn off_installs_nothing() {
        assert!(install(Box::new(Lines::default()), LevelFilter::Off).unwrap().is_none());
        assert_eq!(log::max_level(), LevelFilter::Off);
    }
}
