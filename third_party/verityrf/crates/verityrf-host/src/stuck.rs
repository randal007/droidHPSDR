//! Stuck-host diagnostics: a watch thread that tries the hub's and the engine's locks once a
//! second and logs an error (with every thread's name, state and kernel wait channel) when one
//! has been held for `STUCK_AFTER` s, and the same report on demand (`verityrf` asks on
//! SIGQUIT).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::thread;
use std::time::Duration;

use verityrf_audio::now;

use crate::engine::HostEngine;
use crate::hub::Hub;

/// s a lock is held, at every look, before the watch reports it.
pub const STUCK_AFTER: f64 = 20.0;

/// Whether `m` can be taken now (a poisoned lock counts as free). The guard is dropped at once.
pub fn free<T>(m: &Mutex<T>) -> bool {
    !matches!(m.try_lock(), Err(TryLockError::WouldBlock))
}

/// Every thread of this process: its id, name, scheduler state and kernel wait channel
/// (Linux; elsewhere a note that the listing is not available).
pub fn thread_report() -> String {
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else {
        return "threads: not available on this system".into();
    };
    let mut rows: Vec<(u64, String)> = Vec::new();
    for e in dir.flatten() {
        let Some(tid) = e.file_name().to_str().and_then(|s| s.parse::<u64>().ok()) else { continue };
        let p = e.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_string();
        let comm = read("comm");
        // stat: "tid (comm) S ...": the state follows the last ')'
        let stat = read("stat");
        let state = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().next()).unwrap_or("?").to_string();
        let wchan = read("wchan");
        let wchan = if wchan.is_empty() || wchan == "0" { "-".to_string() } else { wchan };
        rows.push((tid, format!("  {tid} {comm:<16} {state} {wchan}")));
    }
    rows.sort();
    let mut s = format!("threads ({}): id name state wait", rows.len());
    for (_, r) in rows {
        s.push('\n');
        s.push_str(&r);
    }
    s
}

/// The locks held right now (hub and engine), by name.
pub fn held(hub: &Hub, engine: &dyn HostEngine) -> Vec<&'static str> {
    hub.lock_probe().into_iter().chain(engine.lock_probe()).filter(|(_, f)| !f).map(|(n, _)| n).collect()
}

/// The report SIGQUIT logs: the locks held now and the threads.
pub fn report(hub: &Hub, engine: &dyn HostEngine) -> String {
    let h = held(hub, engine);
    format!("locks held now: {}\n{}", if h.is_empty() { "none".to_string() } else { h.join(", ") },
            thread_report())
}

/// What the watch has seen of each lock: since when it has been held at every look, and
/// whether that was reported.
#[derive(Default)]
pub struct Watch {
    since: HashMap<&'static str, (f64, bool)>,
}

/// What a look found worth logging.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// The lock has been held at every look for this many s.
    Stuck(&'static str, f64),
    /// A lock reported stuck is free again after this many s.
    Free(&'static str, f64),
}

impl Watch {
    /// One look at time `t`: each lock's name and whether it was free.
    pub fn look(&mut self, t: f64, probe: &[(&'static str, bool)]) -> Vec<Found> {
        let mut out = Vec::new();
        for &(name, free) in probe {
            if free {
                if let Some((t0, told)) = self.since.remove(name) {
                    if told {
                        out.push(Found::Free(name, t - t0));
                    }
                }
                continue;
            }
            let e = self.since.entry(name).or_insert((t, false));
            if !e.1 && t - e.0 >= STUCK_AFTER {
                e.1 = true;
                out.push(Found::Stuck(name, t - e.0));
            }
        }
        out
    }
}

/// The watch thread; it ends when this is dropped.
pub struct StuckWatch {
    stop: Arc<AtomicBool>,
}

impl Drop for StuckWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Start the watch thread (`verityrf-stuck`): a lock held at every look for
/// `STUCK_AFTER` s is logged as an error with the report; `ask` (set by a signal handler) logs
/// the report at once and is cleared.
pub fn start(hub: Arc<Hub>, engine: Arc<dyn HostEngine>, ask: Option<Arc<AtomicBool>>) -> StuckWatch {
    let stop = Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    let _ = thread::Builder::new().name("verityrf-stuck".into()).spawn(move || {
        let mut w = Watch::default();
        let mut k = 0u64;
        while !st.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(200));
            k += 1;
            if ask.as_ref().is_some_and(|a| a.swap(false, Ordering::SeqCst)) {
                log::warn!("thread report (SIGQUIT)\n{}", report(&hub, &*engine));
            }
            if k % 5 != 0 {
                continue;
            }
            let probe: Vec<_> = hub.lock_probe().into_iter().chain(engine.lock_probe()).collect();
            for f in w.look(now(), &probe) {
                match f {
                    Found::Stuck(n, s) => log::error!(
                        "the {n} lock has been held for {s:.0} s: the host interface may be stuck\n{}",
                        report(&hub, &*engine)),
                    Found::Free(n, s) => log::warn!("the {n} lock is free again after {s:.0} s"),
                }
            }
        }
    });
    StuckWatch { stop }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stuck_once_then_free() {
        let mut w = Watch::default();
        let mut got = Vec::new();
        for k in 0..30 {
            got.extend(w.look(k as f64, &[("host", false), ("st", k % 2 == 0)]));
        }
        assert_eq!(got, vec![Found::Stuck("host", 20.0)]);
        assert_eq!(w.look(31.0, &[("host", true)]), vec![Found::Free("host", 31.0)]);
        assert!(w.look(32.0, &[("host", true)]).is_empty());
    }

    #[test]
    fn free_and_report() {
        let m = Mutex::new(0);
        assert!(free(&m));
        let g = m.lock().unwrap();
        assert!(!free(&m));
        drop(g);
        let r = thread_report();
        if cfg!(target_os = "linux") {
            assert!(r.lines().count() >= 2, "{r}");
        }
    }
}
