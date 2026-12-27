//! Realtime priority for the writer thread: SCHED_FIFO when permitted (directly, or through
//! `sudo -n chrt`), else the normal policy with a warning. Bounded joins of device threads.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Join `h` if it finishes within `wait`; true when it did. Otherwise the thread is left
/// running on its own (detached) and false is returned: a thread blocked in a driver or
/// library call cannot hold up the caller's shutdown.
pub fn join_within(h: JoinHandle<()>, wait: Duration) -> bool {
    let end = Instant::now() + wait;
    while !h.is_finished() {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = h.join();
    true
}

/// The kernel thread id of the calling thread (Linux; 0 elsewhere).
pub fn thread_id() -> i64 {
    #[cfg(target_os = "linux")]
    unsafe {
        libc::syscall(libc::SYS_gettid) as i64
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// The process's threads now (Linux: /proc/self/task).
pub fn threads() -> Vec<i64> {
    std::fs::read_dir("/proc/self/task")
        .map(|d| d.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).collect())
        .unwrap_or_default()
}

/// Put thread `tid` (0: the caller) at SCHED_FIFO `prio`. Returns whether it took.
pub fn set_fifo(tid: i64, prio: i32) -> bool {
    #[cfg(unix)]
    {
        let tid = if tid == 0 { thread_id() } else { tid };
        #[cfg(target_os = "linux")]
        unsafe {
            let p = libc::sched_param { sched_priority: prio };
            if libc::sched_setscheduler(tid as libc::pid_t, libc::SCHED_FIFO, &p) == 0 {
                return true;
            }
        }
        std::process::Command::new("sudo")
            .args(["-n", "chrt", "-f", "-p", &prio.to_string(), &tid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = (tid, prio);
        false
    }
}

/// Whether thread `tid` runs at a realtime policy (Linux).
pub fn is_realtime(tid: i64) -> bool {
    #[cfg(target_os = "linux")]
    unsafe {
        let pol = libc::sched_getscheduler(tid as libc::pid_t);
        pol == libc::SCHED_FIFO || pol == libc::SCHED_RR
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = tid;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_within_joins_a_finished_thread_and_leaves_a_blocked_one() {
        let h = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(50)));
        assert!(join_within(h, Duration::from_secs(5)));
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let h = std::thread::spawn(move || {
            let _ = rx.recv();
        });
        let t = Instant::now();
        assert!(!join_within(h, Duration::from_millis(200)));
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        drop(tx);
    }
}
