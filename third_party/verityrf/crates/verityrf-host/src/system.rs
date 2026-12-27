//! The engine's system health for the status port's `system` message: the engine process's
//! CPU and memory, the machine's CPU and memory where the platform lets a program read them,
//! how far the receiver runs behind the input, and the audio devices' trouble counters.
//!
//! Sampled on the status thread every [`EVERY`] s; nothing here runs on an audio thread or
//! takes a lock an audio callback takes (the audio counters are atomics).
//!
//! Per platform:
//! * Linux: process CPU from `getrusage`, resident memory from `/proc/self/statm`, the
//!   machine's CPU from `/proc/stat`, its memory from `/proc/meminfo` (`MemTotal`,
//!   `MemAvailable`).
//! * Android: as Linux, but apps may not read `/proc/stat` (SELinux): the machine's CPU is
//!   null with a reason; memory falls back to `sysinfo(2)` when `/proc/meminfo` is refused.
//! * macOS: process CPU from `getrusage`, resident memory from `task_info`, the machine's CPU
//!   from `host_statistics` (CPU load ticks), its memory from `hw.memsize` and
//!   `host_statistics64` (active + wired + compressed pages in use).
//! * Windows: `GetProcessTimes`, `K32GetProcessMemoryInfo` (working set), `GetSystemTimes`,
//!   `GlobalMemoryStatusEx`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::time::Instant;

use serde_json::{json, Map, Value};
use verityrf_audio::output::OutputCounts;
use verityrf_audio::RATE;

/// The `system` message's period, s.
pub const EVERY: f64 = 2.0;
/// The window of the `_1m` counts and `rx_lag_max_s`, s.
pub const WINDOW: f64 = 60.0;

/// How far a receiver runs behind its input, as the receiver notes it (atomics: any thread
/// notes, the sampler takes).
#[derive(Debug, Default)]
pub struct RxLag {
    /// The receiver looks at the input continuously (a block at a time): between notes the
    /// lag grows by the samples fed since the last.
    continuous: bool,
    /// The lag at the last note, samples.
    last: AtomicI64,
    /// The largest lag noted since the last `take`, samples (-1: none).
    max: AtomicI64,
    /// The input's samples fed at the last note.
    fed_at: AtomicU64,
    noted: AtomicBool,
    /// The largest lag noted since the last `take_peak`, samples (-1: none).
    peak: AtomicI64,
}

impl RxLag {
    /// A receiver that looks at every block (FM's receive loop).
    pub fn continuous() -> Self {
        Self { continuous: true, max: AtomicI64::new(-1), peak: AtomicI64::new(-1), ..Default::default() }
    }

    /// A receiver noted at events (HF: each listening window, each look of the idle monitor).
    pub fn events() -> Self {
        Self { continuous: false, max: AtomicI64::new(-1), peak: AtomicI64::new(-1), ..Default::default() }
    }

    /// `lag` samples of input are not yet looked at; `fed`: the input's samples fed so far
    /// (`Input::clip_count().1`).
    pub fn note(&self, lag: i64, fed: u64) {
        let lag = lag.max(0);
        self.last.store(lag, Ordering::Relaxed);
        self.fed_at.store(fed, Ordering::Relaxed);
        self.max.fetch_max(lag, Ordering::Relaxed);
        self.peak.fetch_max(lag, Ordering::Relaxed);
        self.noted.store(true, Ordering::Relaxed);
    }

    /// The largest lag noted since the last `take_peak`, s (None: none noted), independent of
    /// `take` (a speed test's own reading).
    pub fn take_peak(&self) -> Option<f64> {
        let m = self.peak.swap(-1, Ordering::Relaxed);
        (m >= 0).then(|| m as f64 / RATE as f64)
    }

    /// The largest lag since the last take, s; `fed_now`: the input's samples fed now (a
    /// continuous receiver that has not noted since is behind by what came since; one noted
    /// at events: the last lag noted). None before the first note.
    pub fn take(&self, fed_now: u64) -> Option<f64> {
        if !self.noted.load(Ordering::Relaxed) {
            return None;
        }
        let mut m = self.max.swap(-1, Ordering::Relaxed);
        if m < 0 {
            m = self.last.load(Ordering::Relaxed);
        }
        if self.continuous {
            let since = fed_now.saturating_sub(self.fed_at.load(Ordering::Relaxed)) as i64;
            m = m.max(self.last.load(Ordering::Relaxed) + since);
        }
        Some(m.max(0) as f64 / RATE as f64)
    }
}

/// The CPU while a receiver ran behind: the engine's and the machine's over the second (about
/// [`LagCpu::EVERY`]) each lag was noted in, kept for the largest lag.
#[derive(Debug, Default)]
pub struct LagCpu {
    prev: Option<(Instant, OsSample)>,
    /// The largest lag noted since the last reading, s.
    pending: Option<f64>,
    /// (the largest lag, the engine's CPU (% of one core), the machine's (% of all cores)).
    pub at_max: Option<(f64, Option<f64>, Option<f64>)>,
}

impl LagCpu {
    /// s between readings.
    pub const EVERY: f64 = 1.0;
    /// A reading forced sooner covers at least this, s.
    pub const SHORTEST: f64 = 0.2;

    /// A lag of `lag` s noted now.
    pub fn note(&mut self, lag: f64) {
        self.pending = Some(self.pending.map_or(lag, |p| p.max(lag)));
    }

    /// Read the counters once `EVERY` has passed (`now`: once `SHORTEST` has, with a lag
    /// waiting), giving the lag noted since the last reading this window's CPU.
    pub fn tick(&mut self, now: bool) {
        let since = self.prev.as_ref().map(|(t, _)| t.elapsed().as_secs_f64());
        let due = since.is_none_or(|d| d >= Self::EVERY || (now && self.pending.is_some() && d >= Self::SHORTEST));
        if !due {
            return;
        }
        let os = sample_os();
        let at = Instant::now();
        if let (Some(l), Some((t0, p))) = (self.pending, &self.prev) {
            let cpu = proc_pct(p.proc_cpu_s, os.proc_cpu_s, at.duration_since(*t0).as_secs_f64());
            let sys = sys_pct(p.sys_cpu, os.sys_cpu);
            if self.at_max.is_none_or(|m| l >= m.0) {
                self.at_max = Some((l, cpu, sys));
            }
            self.pending = None;
        }
        self.prev = Some((at, os));
    }
}

/// One reading of the operating system's counters.
#[derive(Debug, Clone, Default)]
pub struct OsSample {
    /// The process's CPU time since it started (user + system), s.
    pub proc_cpu_s: Option<f64>,
    /// The machine's CPU counters: (busy, total) in the platform's units.
    pub sys_cpu: Option<(u64, u64)>,
    /// The process's resident memory, bytes.
    pub rss: Option<u64>,
    /// The machine's memory: (total, available), bytes.
    pub mem: Option<(u64, u64)>,
    /// Why a value is missing: (field, reason).
    pub why: Vec<(&'static str, String)>,
}

/// The audio and receiver readings the sampler is given each period.
#[derive(Debug, Clone, Default)]
pub struct Audio {
    /// The output's counters (None: no output).
    pub output: Option<OutputCounts>,
    /// The output backend reports device underruns.
    pub counts_underruns: bool,
    /// The longest output callback over the period, s.
    pub cb_max: Option<f64>,
    /// The input's device losses since the start.
    pub in_lost: Option<u64>,
    /// The receiver's largest lag over the period, s (None: no receiver, or nothing noted).
    pub rx_lag: Option<f64>,
}

/// Counters kept for the `_1m` windows.
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    underruns: u64,
    late: u64,
    out_lost: u64,
    in_lost: u64,
}

/// Turns readings taken every [`EVERY`] s into `system` messages.
pub struct Sampler {
    prev: Option<(Instant, OsSample)>,
    hist: VecDeque<(f64, Counts)>,
    lags: VecDeque<(f64, f64)>,
    cpus: usize,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        Self { prev: None, hist: VecDeque::new(), lags: VecDeque::new(),
               cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) }
    }

    /// Read the system now and build the `system` message for wall time `t`.
    pub fn sample(&mut self, t: f64, audio: &Audio) -> Value {
        let os = sample_os();
        self.message(t, Instant::now(), os, audio)
    }

    /// The `system` message from a reading `os` taken at `at` (wall time `t`).
    pub fn message(&mut self, t: f64, at: Instant, os: OsSample, audio: &Audio) -> Value {
        let mut why: Map<String, Value> = os.why.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let (cpu, cpu_sys) = match &self.prev {
            Some((t0, p)) => {
                let dt = at.duration_since(*t0).as_secs_f64();
                (proc_pct(p.proc_cpu_s, os.proc_cpu_s, dt), sys_pct(p.sys_cpu, os.sys_cpu))
            }
            None => (None, None),
        };
        let c = audio.output.map(|o| Counts { underruns: o.underruns, late: o.late, out_lost: o.lost,
                                                 in_lost: audio.in_lost.unwrap_or(0) });
        if let Some(c) = c {
            self.hist.push_back((t, c));
        }
        while self.hist.front().is_some_and(|&(t0, _)| t0 < t - WINDOW) && self.hist.len() > 1 {
            self.hist.pop_front();
        }
        let base = self.hist.front().map(|&(_, b)| b);
        let in_window = |f: fn(&Counts) -> u64| match (c, base) {
            (Some(c), Some(b)) => Some(f(&c).saturating_sub(f(&b))),
            _ => None,
        };
        if let Some(l) = audio.rx_lag {
            self.lags.push_back((t, l));
        }
        while self.lags.front().is_some_and(|&(t0, _)| t0 <= t - WINDOW) {
            self.lags.pop_front();
        }
        let lag_max = self.lags.iter().map(|&(_, l)| l).fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| m.max(l))));
        if audio.rx_lag.is_none() && lag_max.is_none() {
            why.entry("rx_lag_s").or_insert(json!("no receiver has looked at the input yet"));
        }
        let underruns = c.filter(|_| audio.counts_underruns).map(|c| c.underruns);
        if audio.output.is_some() && !audio.counts_underruns {
            why.insert("underruns".into(),
                       json!("this sound backend does not report underruns (a device failure shows as a restart)"));
        }
        let mb = |b: u64| (b as f64 / 1048576.0 * 10.0).round() / 10.0;
        let r1 = |x: f64| (x * 10.0).round() / 10.0;
        let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
        let v = json!({
            "type": "system", "t": t, "every": EVERY, "os": std::env::consts::OS, "cpus": self.cpus,
            "cpu_pct": cpu.map(r1), "cpu_sys_pct": cpu_sys.map(r1),
            "rss_mb": os.rss.map(mb),
            "mem_used_mb": os.mem.map(|(tot, av)| mb(tot.saturating_sub(av))),
            "mem_total_mb": os.mem.map(|(tot, _)| mb(tot)),
            "rx_lag_s": audio.rx_lag.map(r3), "rx_lag_max_s": lag_max.map(r3),
            "underruns": underruns,
            "underruns_1m": if audio.counts_underruns { in_window(|c| c.underruns) } else { None },
            "late": c.map(|c| c.late), "late_1m": in_window(|c| c.late),
            "out_lost": c.map(|c| c.out_lost), "out_lost_1m": in_window(|c| c.out_lost),
            "in_lost": audio.in_lost, "in_lost_1m": audio.in_lost.and(in_window(|c| c.in_lost)),
            "cb_max_ms": audio.cb_max.map(|s| (s * 1e5).round() / 100.0),
            "unavailable": why,
        });
        self.prev = Some((at, os));
        v
    }
}

/// The process's CPU over `dt` s, % of one core.
pub fn proc_pct(a: Option<f64>, b: Option<f64>, dt: f64) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) if dt > 0.0 => Some(((b - a) / dt * 100.0).max(0.0)),
        _ => None,
    }
}

/// The machine's CPU between two (busy, total) readings, % of all cores.
pub fn sys_pct(a: Option<(u64, u64)>, b: Option<(u64, u64)>) -> Option<f64> {
    let ((b0, t0), (b1, t1)) = (a?, b?);
    let dt = t1.checked_sub(t0).filter(|&d| d > 0)?;
    Some((b1.saturating_sub(b0) as f64 / dt as f64 * 100.0).clamp(0.0, 100.0))
}

/// `/proc/stat`'s first line as (busy, total) jiffies: total is every field but guest time
/// (already in user), busy is total less idle and iowait.
pub fn parse_proc_stat(s: &str) -> Option<(u64, u64)> {
    let line = s.lines().next()?;
    let mut it = line.split_whitespace();
    if it.next()? != "cpu" {
        return None;
    }
    let f: Vec<u64> = it.map(|x| x.parse().ok()).collect::<Option<_>>()?;
    if f.len() < 4 {
        return None;
    }
    let total: u64 = f.iter().take(8).sum();
    let idle = f[3] + f.get(4).copied().unwrap_or(0);
    Some((total - idle, total))
}

/// `/proc/meminfo` as (total, available) bytes (`MemAvailable`, else free + buffers + cached).
pub fn parse_meminfo(s: &str) -> Option<(u64, u64)> {
    let get = |k: &str| s.lines().find_map(|l| {
        let rest = l.strip_prefix(k)?.strip_prefix(':')?;
        rest.split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb * 1024)
    });
    let total = get("MemTotal")?;
    let avail = match get("MemAvailable") {
        Some(a) => a,
        None => get("MemFree")? + get("Buffers").unwrap_or(0) + get("Cached").unwrap_or(0),
    };
    Some((total, avail.min(total)))
}

/// `/proc/self/statm`'s resident pages as bytes.
pub fn parse_statm(s: &str, page: u64) -> Option<u64> {
    s.split_whitespace().nth(1)?.parse::<u64>().ok().map(|p| p * page)
}

#[cfg(unix)]
fn rusage_cpu() -> Option<f64> {
    // SAFETY: getrusage writes the struct it is given.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
        return None;
    }
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
    Some(tv(ru.ru_utime) + tv(ru.ru_stime))
}

/// Read the operating system's counters now.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn sample_os() -> OsSample {
    let mut o = OsSample { proc_cpu_s: rusage_cpu(), ..Default::default() };
    // SAFETY: sysconf has no preconditions.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64;
    match std::fs::read_to_string("/proc/self/statm") {
        Ok(s) => o.rss = parse_statm(&s, page),
        Err(e) => o.why.push(("rss_mb", format!("/proc/self/statm: {e}"))),
    }
    match std::fs::read_to_string("/proc/stat") {
        Ok(s) => o.sys_cpu = parse_proc_stat(&s),
        Err(_) if cfg!(target_os = "android") =>
            o.why.push(("cpu_sys_pct", "Android does not let apps read the machine's CPU use (/proc/stat)".into())),
        Err(e) => o.why.push(("cpu_sys_pct", format!("/proc/stat: {e}"))),
    }
    o.mem = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| parse_meminfo(&s)).or_else(|| {
        // SAFETY: sysinfo writes the struct it is given.
        let mut si: libc::sysinfo = unsafe { std::mem::zeroed() };
        (unsafe { libc::sysinfo(&mut si) } == 0).then(|| {
            let u = si.mem_unit.max(1) as u64;
            (si.totalram as u64 * u, (si.freeram as u64 + si.bufferram as u64) * u)
        })
    });
    if o.mem.is_none() {
        o.why.push(("mem_used_mb", "neither /proc/meminfo nor sysinfo answered".into()));
    }
    o
}

/// Read the operating system's counters now.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub fn sample_os() -> OsSample {
    let mut o = OsSample { proc_cpu_s: rusage_cpu(), ..Default::default() };
    // SAFETY: each call writes only the struct it is given, of the size it is told.
    unsafe {
        let mut ti: libc::mach_task_basic_info = std::mem::zeroed();
        let mut n = libc::MACH_TASK_BASIC_INFO_COUNT;
        if libc::task_info(libc::mach_task_self(), libc::MACH_TASK_BASIC_INFO,
                           &mut ti as *mut _ as libc::task_info_t, &mut n) == libc::KERN_SUCCESS {
            o.rss = Some(ti.resident_size);
        } else {
            o.why.push(("rss_mb", "task_info failed".into()));
        }
        let host = libc::mach_host_self();
        let mut cl: libc::host_cpu_load_info = std::mem::zeroed();
        let mut n = libc::HOST_CPU_LOAD_INFO_COUNT;
        if libc::host_statistics(host, libc::HOST_CPU_LOAD_INFO, &mut cl as *mut _ as libc::host_info_t, &mut n)
            == libc::KERN_SUCCESS {
            let k = cl.cpu_ticks;
            let total: u64 = k.iter().map(|&x| x as u64).sum();
            o.sys_cpu = Some((total - k[libc::CPU_STATE_IDLE as usize] as u64, total));
        } else {
            o.why.push(("cpu_sys_pct", "host_statistics failed".into()));
        }
        let mut total: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let ok_total = libc::sysctlbyname(c"hw.memsize".as_ptr(), &mut total as *mut _ as *mut libc::c_void,
                                          &mut len, std::ptr::null_mut(), 0) == 0;
        let mut vm: libc::vm_statistics64 = std::mem::zeroed();
        let mut n = libc::HOST_VM_INFO64_COUNT;
        let ok_vm = libc::host_statistics64(host, libc::HOST_VM_INFO64, &mut vm as *mut _ as libc::host_info64_t, &mut n)
            == libc::KERN_SUCCESS;
        let page = libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64;
        if ok_total && ok_vm {
            let used = (vm.active_count as u64 + vm.wire_count as u64 + vm.compressor_page_count as u64) * page;
            o.mem = Some((total, total.saturating_sub(used)));
        } else {
            o.why.push(("mem_used_mb", "hw.memsize / host_statistics64 failed".into()));
        }
    }
    o
}

/// Read the operating system's counters now.
#[cfg(windows)]
pub fn sample_os() -> OsSample {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let mut o = OsSample::default();
    // SAFETY: each call writes only the structs it is given; GetCurrentProcess is a
    // pseudo-handle that needs no closing.
    unsafe {
        let p = GetCurrentProcess();
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        if GetProcessTimes(p, &mut c, &mut e, &mut k, &mut u) != 0 {
            o.proc_cpu_s = Some((ft(k) + ft(u)) as f64 * 1e-7);
        } else {
            o.why.push(("cpu_pct", "GetProcessTimes failed".into()));
        }
        let mut pm: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pm.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(p, &mut pm, pm.cb) != 0 {
            o.rss = Some(pm.WorkingSetSize as u64);
        } else {
            o.why.push(("rss_mb", "GetProcessMemoryInfo failed".into()));
        }
        let (mut i, mut k, mut u) = (z, z, z);
        if GetSystemTimes(&mut i, &mut k, &mut u) != 0 {
            // kernel time includes idle time
            let total = ft(k) + ft(u);
            o.sys_cpu = Some((total.saturating_sub(ft(i)), total));
        } else {
            o.why.push(("cpu_sys_pct", "GetSystemTimes failed".into()));
        }
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 {
            o.mem = Some((ms.ullTotalPhys, ms.ullAvailPhys));
        } else {
            o.why.push(("mem_used_mb", "GlobalMemoryStatusEx failed".into()));
        }
    }
    o
}

/// Read the operating system's counters now.
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
pub fn sample_os() -> OsSample {
    #[cfg(unix)]
    let cpu = rusage_cpu();
    #[cfg(not(unix))]
    let cpu = None;
    let mut o = OsSample { proc_cpu_s: cpu, ..Default::default() };
    for f in ["rss_mb", "cpu_sys_pct", "mem_used_mb"] {
        o.why.push((f, format!("not measured on {}", std::env::consts::OS)));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_busy_and_total() {
        let s = "cpu  100 5 50 800 20 3 2 0 7 0\ncpu0 1 2 3 4\nintr 1\n";
        // total: user nice system idle iowait irq softirq steal; busy: less idle and iowait
        assert_eq!(parse_proc_stat(s), Some((160, 980)));
        assert_eq!(parse_proc_stat("cpu 1 2 3 4\n"), Some((6, 10)));
        assert_eq!(parse_proc_stat("cpu0 1 2 3 4\n"), None);
        assert_eq!(parse_proc_stat(""), None);
        assert_eq!(parse_proc_stat("cpu 1 x 3 4\n"), None);
    }

    #[test]
    fn meminfo_available_or_free() {
        let s = "MemTotal:        8000000 kB\nMemFree:  1000000 kB\nMemAvailable:    3000000 kB\nBuffers: 100 kB\n";
        assert_eq!(parse_meminfo(s), Some((8_192_000_000, 3_072_000_000)));
        let old = "MemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 50 kB\nCached: 250 kB\n";
        assert_eq!(parse_meminfo(old), Some((1_024_000, 409_600)));
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
        // "MemTotalX" is not MemTotal
        assert_eq!(parse_meminfo("MemTotalX: 5 kB\nMemFree: 1 kB\n"), None);
    }

    #[test]
    fn statm_resident() {
        assert_eq!(parse_statm("12345 678 90 1 0 2 0\n", 4096), Some(678 * 4096));
        assert_eq!(parse_statm("1", 4096), None);
    }

    #[test]
    fn cpu_percentages() {
        assert_eq!(proc_pct(Some(1.0), Some(1.5), 2.0), Some(25.0));
        // two cores busy: 200 % of one core
        assert_eq!(proc_pct(Some(0.0), Some(4.0), 2.0), Some(200.0));
        assert_eq!(proc_pct(None, Some(1.0), 2.0), None);
        assert_eq!(proc_pct(Some(0.0), Some(1.0), 0.0), None);
        assert_eq!(sys_pct(Some((100, 1000)), Some((150, 1200))), Some(25.0));
        assert_eq!(sys_pct(Some((100, 1000)), Some((100, 1000))), None);
        assert_eq!(sys_pct(None, Some((1, 2))), None);
    }

    #[test]
    fn continuous_lag_grows_while_the_receiver_is_held() {
        let l = RxLag::continuous();
        assert_eq!(l.take(0), None);
        l.note(4800, 100_000);
        // a block later and still at that note: 4800 + 480 behind
        let s = l.take(100_480).unwrap();
        assert!((s - 5280.0 / RATE as f64).abs() < 1e-9, "{s}");
        // the receiver caught up
        l.note(100, 200_000);
        assert!((l.take(200_000).unwrap() - 100.0 / RATE as f64).abs() < 1e-9);
    }

    #[test]
    fn event_lag_is_the_largest_noted() {
        let l = RxLag::events();
        l.note(24_000, 0);
        l.note(4_800, 0);
        assert_eq!(l.take(1_000_000), Some(0.5));
        // nothing noted since: the last value
        assert_eq!(l.take(2_000_000), Some(0.1));
    }

    fn os(cpu: f64, busy: u64, total: u64) -> OsSample {
        OsSample { proc_cpu_s: Some(cpu), sys_cpu: Some((busy, total)), rss: Some(50 << 20),
                   mem: Some((8 << 30, 6 << 30)), why: vec![] }
    }

    #[test]
    fn sampler_rates_windows_and_reasons() {
        let mut s = Sampler::new();
        let t0 = Instant::now();
        let out = |u, l| Audio { output: Some(OutputCounts { underruns: u, late: l, lost: 0 }), counts_underruns: true,
                                 cb_max: Some(0.0012), in_lost: Some(0), rx_lag: Some(0.02) };
        let v = s.message(1000.0, t0, os(10.0, 0, 0), &out(3, 1));
        assert_eq!(v["type"], "system");
        assert!(v["cpu_pct"].is_null());
        assert_eq!(v["rss_mb"], 50.0);
        assert_eq!(v["mem_total_mb"], 8192.0);
        assert_eq!(v["mem_used_mb"], 2048.0);
        assert_eq!(v["cb_max_ms"], 1.2);
        assert_eq!(v["underruns_1m"], 0);
        let v = s.message(1002.0, t0 + std::time::Duration::from_secs(2), os(11.0, 50, 200), &out(5, 1));
        assert_eq!(v["cpu_pct"], 50.0);
        assert_eq!(v["cpu_sys_pct"], 25.0);
        assert_eq!(v["underruns"], 5);
        assert_eq!(v["underruns_1m"], 2);
        assert_eq!(v["rx_lag_max_s"], 0.02);
        // 70 s on: the first two readings have left the window
        let mut a = out(9, 2);
        a.rx_lag = Some(0.7);
        for k in 1..=35 {
            a.rx_lag = if k == 35 { Some(0.01) } else { Some(0.7) };
            s.message(1002.0 + 2.0 * k as f64, t0 + std::time::Duration::from_secs(2 + 2 * k), os(11.0, 50, 200), &a);
        }
        let v = s.message(1074.0, t0 + std::time::Duration::from_secs(74), os(11.0, 50, 200), &a);
        assert_eq!(v["underruns_1m"], 0);
        assert_eq!(v["late"], 2);
        assert_eq!(v["rx_lag_s"], 0.01);
        assert_eq!(v["rx_lag_max_s"], 0.7);
        // a backend that does not count underruns: null with a reason
        let mut b = out(0, 0);
        b.counts_underruns = false;
        b.rx_lag = None;
        let v = Sampler::new().message(1.0, t0, OsSample::default(), &b);
        assert!(v["underruns"].is_null() && v["underruns_1m"].is_null());
        assert!(v["unavailable"]["underruns"].is_string());
        assert!(v["unavailable"]["rx_lag_s"].is_string());
        assert!(v["rss_mb"].is_null());
    }

    #[test]
    fn this_platform_answers() {
        let a = sample_os();
        assert!(a.proc_cpu_s.is_some());
        if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            assert!(a.rss.unwrap() > 1 << 20, "{:?}", a.rss);
            let (tot, av) = a.mem.unwrap();
            assert!(tot > 1 << 26 && av <= tot);
            assert!(a.sys_cpu.is_some(), "{:?}", a.why);
        }
    }
}
