//! Logging shared by VerityRF's programs: repeating messages rate-limited ([`limit`]: the first
//! few in full, then "repeated N times in the last M s" at most once a minute), log files with
//! a size cap and rotation ([`file`]), the logger in front of every log line with the level
//! setting ([`logger`]), and standard error capped when it is a regular file ([`sink`]).

pub mod file;
pub mod limit;
pub mod logger;
pub mod sink;

pub use file::{Cap, RotatingFile};
pub use limit::{log_said, Limiter, Say, LOG_EVERY, LOG_FIRST};
pub use logger::{parse_level, Limited, LEVELS};

/// How [`init`] writes a line.
#[cfg(feature = "init")]
#[derive(Debug, Clone, Copy)]
pub enum Format {
    /// env_logger's: `[time LEVEL target] message`.
    Stamped,
    /// `program: message` for the program's own lines (their target starts with `own`; the
    /// message carries its prefix), `program: level: message` for the rest.
    Program { name: &'static str, own: &'static str },
}

/// The logger [`init`] sets up.
#[cfg(feature = "init")]
#[derive(Debug, Clone, Copy)]
pub struct Init {
    /// The level (Off: nothing logged).
    pub level: log::LevelFilter,
    /// RUST_LOG's filters, when set, replace `level` (unless `level` is Off).
    pub rust_log: bool,
    /// Standard error's cap when it is a regular file.
    pub stderr_cap: Cap,
    pub format: Format,
}

/// Log to standard error as `o` says, every line through [`Limited`].
#[cfg(feature = "init")]
pub fn init(o: &Init) -> Option<std::sync::Arc<Limited>> {
    use std::io::Write;
    if o.level == log::LevelFilter::Off {
        log::set_max_level(log::LevelFilter::Off);
        return None;
    }
    let mut b = env_logger::Builder::new();
    match std::env::var("RUST_LOG") {
        Ok(v) if o.rust_log && !v.trim().is_empty() => {
            b.parse_filters(&v);
        }
        _ => {
            b.filter_level(o.level);
        }
    }
    let tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    b.target(env_logger::Target::Pipe(Box::new(sink::StderrSink::new(o.stderr_cap))))
        .write_style(if tty { env_logger::WriteStyle::Always } else { env_logger::WriteStyle::Never });
    if let Format::Program { name, own } = o.format {
        b.format(move |buf, r| {
            if r.target().starts_with(own) {
                writeln!(buf, "{}", r.args())
            } else {
                writeln!(buf, "{name}: {}: {}", r.level().as_str().to_ascii_lowercase(), r.args())
            }
        });
    }
    let l = b.build();
    let max = l.filter();
    logger::install(Box::new(l), max).ok().flatten()
}
