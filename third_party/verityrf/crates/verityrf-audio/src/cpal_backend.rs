//! cpal: Windows (WASAPI), macOS (CoreAudio) and plain ALSA. The device's callback is the
//! writer: it mixes the scheduled bursts straight into the device buffer and reports how far
//! ahead of playback that buffer is (the callback's playback timestamp). Input callbacks are
//! re-blocked to 10 ms reads, each stamped with its arrival.
//!
//! A device is named by its full name (an exact match wins) or a part of it; on Android by
//! its name by type (`crate::devnames`: Speaker, Bottom microphone, USB: …); on Linux these
//! are ALSA PCM names (`default`, `plughw:CARD=X,DEV=0`, `dsnoop:...`, `hw:...`), listed by
//! [`list_inputs`]. An input is opened in the first sample format the device offers at the
//! rate (32-bit float preferred; 16- and 32-bit integer and the others converted).

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::input::Input;
use crate::output::OutputShared;
use crate::recover::{log_said, Backoff, Gap, Limiter, BACKOFF_HEALTHY};
use crate::{now, RATE};

#[cfg(target_os = "android")]
mod android_out;

/// Standard error sent to /dev/null while it lives (Linux), and ALSA's library messages
/// dropped from the first one on: while devices are enumerated ALSA prints a line for every
/// PCM it cannot open and its plugins (JACK) print warnings of their own, again at every
/// reopen of a device that is away. One at a time in the process (two overlapping would
/// restore each other's /dev/null). Log lines written to standard error meanwhile are lost
/// unless the logger writes to [`crate::log_stderr`].
struct QuietStderr {
    #[cfg(target_os = "linux")]
    saved: libc::c_int,
    _one: MutexGuard<'static, ()>,
}

static QUIET: Mutex<()> = Mutex::new(());

impl QuietStderr {
    fn new() -> QuietStderr {
        let one = lock(&QUIET);
        #[cfg(target_os = "linux")]
        {
            quiet_alsa();
            // SAFETY: plain descriptor calls; the saved descriptor is restored on drop
            unsafe {
                let saved = libc::dup(2);
                let null = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY);
                if saved >= 0 && null >= 0 {
                    libc::dup2(null, 2);
                }
                if null >= 0 {
                    libc::close(null);
                }
                QuietStderr { saved, _one: one }
            }
        }
        #[cfg(not(target_os = "linux"))]
        QuietStderr { _one: one }
    }
}

impl Drop for QuietStderr {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        // SAFETY: restores the descriptor saved in `new`
        unsafe {
            if self.saved >= 0 {
                libc::dup2(self.saved, 2);
                libc::close(self.saved);
            }
        }
    }
}

/// ALSA's library messages dropped from here on (Linux); its errors still come back as results.
#[cfg(target_os = "linux")]
fn quiet_alsa() {
    use std::os::raw::{c_char, c_int};
    unsafe extern "C" fn drop_message(_file: *const c_char, _line: c_int, _func: *const c_char,
                                      _err: c_int, _fmt: *const c_char) {}
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: the handler reads none of its arguments, so it may stand for the library's
        // variadic handler type; it stays valid for the process's life
        unsafe {
            let h: unsafe extern "C" fn(*const c_char, c_int, *const c_char, c_int, *const c_char, ...) =
                std::mem::transmute(drop_message as unsafe extern "C" fn(*const c_char, c_int, *const c_char, c_int, *const c_char));
            alsa_sys::snd_lib_error_set_handler(Some(h));
        }
    });
}

/// Android: the devices of one direction under their names by type (see `crate::devnames`),
/// in the platform's order; the internal routes left out.
#[cfg(target_os = "android")]
fn android_devices(input: bool) -> io::Result<Vec<(String, cpal::Device)>> {
    let _name = crate::KeepThreadName;
    let infos = oboe::AudioDeviceInfo::request(oboe::AudioDeviceDirection::InputOutput).map_err(io::Error::other)?;
    let devs: Vec<cpal::Device> = cpal::default_host().devices().map_err(io::Error::other)?.collect();
    let rows: Vec<(i32, String, String, bool)> = infos.iter()
        .map(|i| (i.device_type as i32, i.address.clone(), i.product_name.clone(), i.direction.is_input()))
        .collect();
    let labels = crate::devnames::labels(&rows);
    Ok(infos.iter().zip(labels).zip(devs)
        .filter(|((i, l), d)| l.is_some() && i.direction.is_input() == input
                && d.name().map(|n| n == i.product_name).unwrap_or(false))
        .map(|((_, l), d)| (l.unwrap(), d))
        .collect())
}

/// Android: the platform's id of the device of one direction named `name` (None: no such
/// device).
#[cfg(target_os = "android")]
fn android_device_id(input: bool, name: &str) -> io::Result<Option<i32>> {
    let _name = crate::KeepThreadName;
    if !android_present(input, name)? {
        return Ok(None);
    }
    let infos = oboe::AudioDeviceInfo::request(oboe::AudioDeviceDirection::InputOutput).map_err(io::Error::other)?;
    let devs: Vec<cpal::Device> = cpal::default_host().devices().map_err(io::Error::other)?.collect();
    let rows: Vec<(i32, String, String, bool)> = infos.iter()
        .map(|i| (i.device_type as i32, i.address.clone(), i.product_name.clone(), i.direction.is_input()))
        .collect();
    let labels = crate::devnames::labels(&rows);
    Ok(infos.iter().zip(labels).zip(devs)
        .find(|((i, l), d)| l.as_deref() == Some(name) && i.direction.is_input() == input
              && d.name().map(|n| n == i.product_name).unwrap_or(false))
        .map(|((i, _), _)| i.id))
}

/// Android: a device of one direction answers to `name` (by its name by type, else its product
/// name, exactly and then as a part) in one list of the platform's devices, without opening
/// or querying any of them.
#[cfg(target_os = "android")]
fn android_present(input: bool, name: &str) -> io::Result<bool> {
    let _name = crate::KeepThreadName;
    let infos = oboe::AudioDeviceInfo::request(oboe::AudioDeviceDirection::InputOutput).map_err(io::Error::other)?;
    let rows: Vec<(i32, String, String, bool)> = infos.iter()
        .map(|i| (i.device_type as i32, i.address.clone(), i.product_name.clone(), i.direction.is_input()))
        .collect();
    Ok(answers(&rows, &crate::devnames::labels(&rows), input, name))
}

/// Whether a row of one direction answers to `name`: its label or product name equal to it,
/// else containing it.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn answers(rows: &[(i32, String, String, bool)], labels: &[Option<String>], input: bool, name: &str) -> bool {
    let any = |f: &dyn Fn(&str) -> bool| rows.iter().zip(labels)
        .any(|((_, _, p, i), l)| *i == input && (l.as_deref().is_some_and(f) || f(p)));
    any(&|x| x == name) || any(&|x| x.contains(name))
}

/// Android: the USB audio devices' names (inputs, outputs), as the device lists give them.
#[cfg(target_os = "android")]
pub fn usb_audio_names() -> (Vec<String>, Vec<String>) {
    let usb = |input: bool| android_devices(input).map(|v| v.into_iter().map(|(n, _)| n)
        .filter(|n| n == "USB" || n.starts_with("USB:") || n.starts_with("USB ")).collect()).unwrap_or_default();
    (usb(true), usb(false))
}

fn find(input: bool, name: Option<&str>) -> io::Result<cpal::Device> {
    let _name = crate::KeepThreadName;
    #[cfg(target_os = "android")]
    if let Some(n) = name.filter(|n| !n.is_empty() && *n != "default") {
        // a device the platform does not list is not looked for among cpal's (each of which
        // cpal asks for its buffer sizes)
        if matches!(android_present(input, n), Ok(false)) {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("no {} device {:?}",
                                                                       if input { "input" } else { "output" }, name)));
        }
        if let Some((_, d)) = android_devices(input)?.into_iter().find(|(l, _)| l == n) {
            return Ok(d);
        }
    }
    let _quiet = QuietStderr::new();
    let host = cpal::default_host();
    let dev = match name {
        Some(n) if !n.is_empty() && n != "default" => {
            let mut it = if input { host.input_devices() } else { host.output_devices() }
                .map_err(io::Error::other)?;
            // one device at a time: an ALSA device holds its card open while it lives, so
            // holding them all would make the later ones on the same card fail to open
            match it.find(|d| d.name().map(|x| x == n).unwrap_or(false)) {
                Some(d) => Some(d),
                None => {
                    let mut it = if input { host.input_devices() } else { host.output_devices() }
                        .map_err(io::Error::other)?;
                    it.find(|d| d.name().map(|x| x.contains(n)).unwrap_or(false))
                }
            }
        }
        _ => if input { host.default_input_device() } else { host.default_output_device() },
    };
    dev.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no {} device {:?}",
                                                if input { "input" } else { "output" }, name)))
}

/// The device of one direction named `name` (None: the default) is present now (error of
/// kind `NotFound`: it is not). On Linux an ALSA PCM name that opens counts at once.
pub fn present(input: bool, name: Option<&str>) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(card) = name.and_then(alsa_card) {
        if !std::path::Path::new("/proc/asound").join(&card).exists() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("no {} device {:?}: no sound card {card}",
                                                                       if input { "input" } else { "output" }, name)));
        }
    }
    #[cfg(target_os = "android")]
    if let Some(n) = name.filter(|n| !n.is_empty() && *n != "default") {
        return if android_present(input, n)? { Ok(()) } else {
            Err(io::Error::new(io::ErrorKind::NotFound, format!("no {} device {:?}",
                                                                if input { "input" } else { "output" }, name)))
        };
    }
    #[cfg(target_os = "linux")]
    if pcm_opens(name, input).is_ok() {
        return Ok(());
    }
    find(input, name).map(|_| ())
}

/// The card id an ALSA PCM name gives by `CARD=ID` (`plughw:CARD=Device,DEV=0`); None for a
/// card by number or a name without one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn alsa_card(name: &str) -> Option<String> {
    let i = name.find("CARD=")? + 5;
    let id: String = name[i..].chars().take_while(|c| *c != ',' && *c != '\'' && *c != '"').collect();
    (!id.is_empty() && !id.chars().all(|c| c.is_ascii_digit())).then_some(id)
}

/// Whether the ALSA PCM `name` opens now (Linux; elsewhere always Ok): opened without blocking
/// and closed at once.
fn pcm_opens(name: Option<&str>, input: bool) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let n = match name {
            Some(n) if !n.is_empty() => n,
            _ => "default",
        };
        let Ok(c) = std::ffi::CString::new(n) else { return Ok(()) };
        quiet_alsa();
        let dir = if input { alsa_sys::SND_PCM_STREAM_CAPTURE } else { alsa_sys::SND_PCM_STREAM_PLAYBACK };
        let mut pcm: *mut alsa_sys::snd_pcm_t = std::ptr::null_mut();
        // SAFETY: a PCM handle opened and closed here
        let r = unsafe { alsa_sys::snd_pcm_open(&mut pcm, c.as_ptr(), dir, alsa_sys::SND_PCM_NONBLOCK as i32) };
        if r < 0 {
            return Err(io::Error::from_raw_os_error(-r));
        }
        unsafe { alsa_sys::snd_pcm_close(pcm) };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (name, input);
    Ok(())
}

/// The device names cpal sees (inputs, outputs); on Android the names by device type.
pub fn list_devices() -> Vec<(String, String)> {
    #[cfg(target_os = "android")]
    if let (Ok(i), Ok(o)) = (android_devices(true), android_devices(false)) {
        return i.into_iter().map(|(n, _)| ("source".to_string(), n))
            .chain(o.into_iter().map(|(n, _)| ("sink".to_string(), n))).collect();
    }
    let _quiet = QuietStderr::new();
    let host = cpal::default_host();
    let mut out = Vec::new();
    if let Ok(ds) = host.input_devices() {
        out.extend(ds.filter_map(|d| d.name().ok()).map(|n| ("source".to_string(), n)));
    }
    if let Ok(ds) = host.output_devices() {
        out.extend(ds.filter_map(|d| d.name().ok()).map(|n| ("sink".to_string(), n)));
    }
    out
}

/// A device stream kept open for as long as this lives: a supervising thread opens it, and
/// when the device reports an error (an overrun or underrun, which cpal on ALSA does not
/// recover: `poll()` returns POLLERR from then on; a device unplugged) or delivers nothing for
/// `STALL` s, closes it and opens it again by its name, with the same format, after
/// [`Backoff`]'s delays. Meanwhile the input is marked dead and fed silence at the wall clock's
/// pace until the reopened device's first samples (its stream position keeps time, [`Gap`]),
/// and the output is marked dead (`running` false: a `play` in progress releases its PTT) until
/// it opens again (the bursts still queued dropped, its clock placed again). Every
/// log line about it goes through a [`Limiter`]. Dropping it closes the stream.
pub struct Stream {
    sig: Arc<Sig>,
    h: Option<thread::JoinHandle<()>>,
}

/// How long dropping a `Stream` waits for its device to close.
const STREAM_CLOSE_WAIT: Duration = Duration::from_secs(5);

impl Drop for Stream {
    fn drop(&mut self) {
        lock(&self.sig.st).stop = true;
        self.sig.cond.notify_all();
        if let Some(h) = self.h.take() {
            if !crate::rt::join_within(h, STREAM_CLOSE_WAIT) {
                log::error!("audio: a stream did not close within {} s (the sound card driver not \
                             returning): left to close on its own", STREAM_CLOSE_WAIT.as_secs());
            }
        }
    }
}

/// A stream the supervisor keeps open: cpal's, or on Android the output through Oboe itself
/// (see `android_out`).
enum Built {
    Cpal(cpal::Stream),
    #[cfg(target_os = "android")]
    Oboe(android_out::Stream),
}

impl Built {
    fn play(&mut self) -> io::Result<()> {
        match self {
            Built::Cpal(s) => s.play().map_err(io::Error::other),
            #[cfg(target_os = "android")]
            Built::Oboe(s) => {
                use oboe::AudioStream;
                s.request_start().map_err(|e| io::Error::other(format!("{e:?}")))
            }
        }
    }
}

/// s without a callback before an open stream counts as failed.
pub const STALL: f64 = 4.0;
/// The most an output callback's timestamps may put its buffer ahead of playback, s.
#[cfg(not(target_os = "android"))]
const MAX_AHEAD: f64 = 1.0;

/// Between a stream's callbacks and its supervisor.
struct Sig {
    /// "input" or "output".
    what: &'static str,
    st: Mutex<SigState>,
    cond: Condvar,
    /// Wall time of the last data callback (f64 bits).
    last_data: AtomicU64,
    /// The callbacks' error lines.
    errors: Mutex<Limiter>,
    /// Underruns the device reported (Android output).
    xruns: AtomicU64,
}

struct SigState {
    stop: bool,
    /// The stream now open (callbacks of a closed one are ignored).
    epoch: u64,
    /// Why the stream now open failed.
    failed: Option<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sig {
    fn new(what: &'static str) -> Arc<Sig> {
        Arc::new(Sig { what, st: Mutex::new(SigState { stop: false, epoch: 0, failed: None }),
                       cond: Condvar::new(), last_data: AtomicU64::new(now().to_bits()),
                       errors: Mutex::new(Limiter::default()), xruns: AtomicU64::new(0) })
    }

    /// Data callback: the stream delivers.
    fn data(&self) {
        self.last_data.store(now().to_bits(), Ordering::Relaxed);
    }

    fn last_data(&self) -> f64 {
        f64::from_bits(self.last_data.load(Ordering::Relaxed))
    }

    /// Error callback of stream `epoch`: logged (limited), the supervisor told. The stream's own
    /// thread calls this again at once while the error lasts (ALSA), so it waits a little
    /// each time: the stream is closed within that.
    fn fail(&self, epoch: u64, e: &str) {
        let say = lock(&self.errors).hit(now());
        log_said(module_path!(), log::Level::Error, say, &format!("{}: {e}", self.what));
        {
            let mut st = lock(&self.st);
            if st.epoch == epoch && st.failed.is_none() {
                st.failed = Some(e.to_string());
                self.cond.notify_all();
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// The direction a supervisor keeps open.
enum Side {
    In {
        input: Arc<Input>,
        /// The stream's rate (None: 48 kHz if offered, else the device's default; fixed by the
        /// first open).
        rate: Option<u32>,
        any_rate: bool,
        gap: Arc<Gap>,
    },
    Out {
        shared: Arc<OutputShared>,
        lost_at: f64,
    },
}

impl Side {
    /// Open the device by `name` and build its stream (not started). `again`: a reopen, tried
    /// first without enumerating the devices (on ALSA an enumeration opens every PCM and costs
    /// a few hundred ms of CPU).
    fn open(&mut self, name: Option<&str>, sig: &Arc<Sig>, epoch: u64, again: bool) -> io::Result<Built> {
        if again {
            pcm_opens(name, matches!(self, Side::In { .. }))?;
        }
        match self {
            Side::In { input, rate, any_rate, gap } => {
                let dev = find(true, name)?;
                let (cfg, fmt) = match (*rate, *any_rate) {
                    (Some(r), _) => input_config(&dev, Some(r))?,
                    (None, false) => input_config(&dev, Some(RATE))?,
                    (None, true) => match input_config(&dev, Some(RATE)) {
                        Ok(c) => c,
                        Err(_) => input_config(&dev, None)?,
                    },
                };
                let s = build_input(&dev, &cfg, fmt, input.clone(), gap.clone(), sig.clone(), epoch)?;
                *rate = Some(cfg.sample_rate.0);
                Ok(Built::Cpal(s))
            }
            #[cfg(target_os = "android")]
            Side::Out { shared, .. } => android_out::build(name, shared.clone(), sig.clone(), epoch).map(Built::Oboe),
            #[cfg(not(target_os = "android"))]
            Side::Out { shared, .. } => build_output(&find(false, name)?, shared.clone(), sig.clone(), epoch).map(Built::Cpal),
        }
    }

    fn rate(&self) -> u32 {
        match self {
            Side::In { rate, .. } => rate.unwrap_or(RATE),
            Side::Out { .. } => RATE,
        }
    }

    /// The stream failed at wall time `t`.
    fn lost(&mut self, t: f64) {
        match self {
            Side::In { input, rate, gap, .. } => gap.begin(input, rate.unwrap_or(RATE), t),
            Side::Out { shared, lost_at } => {
                shared.device_lost();
                *lost_at = t;
            }
        }
    }

    /// While the device is away, at wall time `t`.
    fn down(&mut self, t: f64) {
        if let Side::In { gap, .. } = self {
            gap.to(t);
        }
    }

    /// A reopened stream is about to start at wall time `t`.
    fn back(&mut self, t: f64) {
        match self {
            // alive again with its first samples (`Gap::arrived`)
            Side::In { gap, .. } => gap.to(t),
            Side::Out { shared, lost_at } => {
                shared.device_back(((t - *lost_at).max(0.0) * RATE as f64) as i64);
            }
        }
    }
}

/// Android: how often (s) an open stream's named device is looked for in the platform's list.
#[cfg(target_os = "android")]
const GONE_LOOK: f64 = 2.0;

/// Open the stream on a supervising thread and keep it open (see [`Stream`]); the stream's rate.
fn supervise(what: &'static str, name: Option<&str>, mut side: Side) -> io::Result<(Stream, u32)> {
    let sig = Sig::new(what);
    let name = name.map(str::to_string);
    let (tx, rx) = mpsc::channel::<io::Result<u32>>();
    let sg = sig.clone();
    let h = thread::Builder::new().name(format!("verityrf-cpal-{what}")).spawn(move || {
        // a cpal stream stays on the thread that made it
        let first = side.open(name.as_deref(), &sg, 0, false).and_then(|mut s| {
            s.play()?;
            Ok(s)
        });
        let stream = match first {
            Ok(s) => s,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        let _ = tx.send(Ok(side.rate()));
        run_supervisor(&sg, name.as_deref(), side, stream);
    })?;
    let rate = rx.recv().map_err(|_| io::Error::other(format!("{what} thread ended")))??;
    Ok((Stream { sig, h: Some(h) }, rate))
}

/// The supervisor's loop: wait for a failure, close the stream, reopen it with backoff; until
/// the `Stream` is dropped.
fn run_supervisor(sig: &Arc<Sig>, name: Option<&str>, mut side: Side, first: Built) {
    let what = sig.what;
    let dev = name.unwrap_or("default").to_string();
    let mut lost_log = Limiter::default();
    let mut back_log = Limiter::default();
    let mut retry = Limiter::default();
    let mut backoff = Backoff::default();
    let mut stream = Some(first);
    let mut up_since = now();
    let mut xrun_log = Limiter::default();
    let mut xruns_said = 0u64;
    let mut epoch = 0u64;
    #[cfg(target_os = "android")]
    let mut looked = now();
    loop {
        // open: wait for an error, a stall or the end
        let reason = {
            let mut st = lock(&sig.st);
            loop {
                if st.stop {
                    drop(st);
                    drop(stream.take());
                    return;
                }
                if let Some(r) = st.failed.take() {
                    break r;
                }
                let t = now();
                if t - sig.last_data().max(up_since) > STALL {
                    break format!("no {what} callback for {STALL:.0} s");
                }
                // Android moves a stream whose device goes to another one (an input to the
                // built-in microphone) without failing it: a named device no longer listed is lost
                #[cfg(target_os = "android")]
                if t - looked >= GONE_LOOK {
                    looked = t;
                    if let Some(n) = name.filter(|n| !n.is_empty() && *n != "default") {
                        let is_in = matches!(side, Side::In { .. });
                        drop(st);
                        if matches!(android_present(is_in, n), Ok(false)) {
                            break format!("{what} device no longer listed");
                        }
                        st = lock(&sig.st);
                        continue;
                    }
                }
                if let Some(s) = lock(&sig.errors).flush(t) {
                    log_said(module_path!(), log::Level::Error, s, &format!("{what}: callback errors"));
                }
                let x = sig.xruns.load(Ordering::Relaxed);
                if x > xruns_said {
                    log_said(module_path!(), log::Level::Warn, xrun_log.hit(t),
                             &format!("{what} {dev}: underrun on the device (silence played in the audio; {x} so far)"));
                    xruns_said = x;
                }
                st = sig.cond.wait_timeout(st, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
            }
        };
        // closed outside the lock: the stream's thread may be in `Sig::fail`
        drop(stream.take());
        let t_lost = now();
        if t_lost - up_since >= BACKOFF_HEALTHY {
            backoff.reset();
        }
        side.lost(t_lost);
        log_said(module_path!(), log::Level::Warn, lost_log.hit(t_lost),
                 &format!("{what} {dev}: stream failed ({reason}); reopening"));
        let mut next = t_lost + backoff.delay();
        let mut tries = 0u32;
        loop {
            side.down(now());
            {
                let st = lock(&sig.st);
                if st.stop {
                    return;
                }
                let t = now();
                if t < next {
                    // the input's silence is fed every 20 ms
                    let step = if matches!(side, Side::In { .. }) { 0.02 } else { 0.5 };
                    let w = (next - t).min(step);
                    let st = sig.cond.wait_timeout(st, Duration::from_secs_f64(w)).unwrap_or_else(|e| e.into_inner()).0;
                    if st.stop {
                        return;
                    }
                    continue;
                }
            }
            tries += 1;
            epoch += 1;
            {
                let mut st = lock(&sig.st);
                st.epoch = epoch;
                st.failed = None;
            }
            let opened = side.open(name, sig, epoch, true).and_then(|mut s| {
                let t = now();
                side.back(t);
                sig.last_data.store(t.to_bits(), Ordering::Relaxed);
                match s.play() {
                    Ok(()) => Ok(s),
                    Err(e) => {
                        drop(s);
                        side.lost(now());
                        Err(e)
                    }
                }
            });
            let t = now();
            if let Some(s) = retry.flush(t) {
                log_said(module_path!(), log::Level::Warn, s, &format!("{what} {dev}: reopen failed"));
            }
            match opened {
                Ok(s) => {
                    stream = Some(s);
                    up_since = t;
                    log_said(module_path!(), log::Level::Warn, back_log.hit(t),
                             &format!("{what} {dev}: open again after {:.1} s ({tries} attempt{})", t - t_lost,
                                      if tries == 1 { "" } else { "s" }));
                    break;
                }
                Err(e) => {
                    log_said(module_path!(), log::Level::Warn, retry.hit(t), &format!("{what} {dev}: reopen failed: {e}"));
                    next = t + backoff.delay();
                }
            }
        }
    }
}

/// Start the transmit stream; keep the returned stream alive for the session.
pub fn start_output(name: Option<&str>, shared: Arc<OutputShared>) -> io::Result<Stream> {
    Ok(supervise("output", name, Side::Out { shared, lost_at: 0.0 })?.0)
}

#[cfg(not(target_os = "android"))]
fn build_output(dev: &cpal::Device, shared: Arc<OutputShared>, sig: Arc<Sig>, epoch: u64) -> io::Result<cpal::Stream> {
    let ch = dev.default_output_config().map_err(io::Error::other)?.channels();
    let cfg = cpal::StreamConfig { channels: ch, sample_rate: cpal::SampleRate(RATE),
                                   buffer_size: cpal::BufferSize::Default };
    let sh = shared;
    let sg = sig.clone();
    let mut mono = Vec::new();
    dev.build_output_stream(&cfg, move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
        let t_cb = std::time::Instant::now();
        sg.data();
        let frames = data.len() / ch as usize;
        mono.resize(frames, 0.0);
        sh.render(&mut mono);
        for (f, v) in data.chunks_mut(ch as usize).zip(&mono) {
            f.iter_mut().for_each(|s| *s = *v);
        }
        sh.report(sh.rendered(), now(), ahead(info) + frames as f64 / RATE as f64);
        sh.note_callback(t_cb.elapsed());
    }, move |e| sig.fail(epoch, &e.to_string()), None).map_err(io::Error::other)
}

/// How far the buffer of a callback is ahead of the device's playback, s, from the callback's
/// timestamps; 0 when they give more than `MAX_AHEAD`.
#[cfg(not(target_os = "android"))]
fn ahead(info: &cpal::OutputCallbackInfo) -> f64 {
    let ts = info.timestamp();
    ts.playback.duration_since(&ts.callback).map(|d| d.as_secs_f64())
        .filter(|&a| a <= MAX_AHEAD).unwrap_or(0.0)
}

/// Start the receive stream feeding `input`; keep the returned stream alive.
pub fn start_input(name: Option<&str>, input: Arc<Input>) -> io::Result<Stream> {
    Ok(supervise("input", name, Side::In { input, rate: None, any_rate: false, gap: Gap::new() })?.0)
}

/// Start the receive stream at 48 kHz if the device offers it, else at its default rate;
/// (the stream, its rate). The samples fed to `input` are at that rate.
pub fn start_input_any(name: Option<&str>, input: Arc<Input>) -> io::Result<(Stream, u32)> {
    supervise("input", name, Side::In { input, rate: None, any_rate: true, gap: Gap::new() })
}

/// Sample formats in order of preference.
const FORMATS: [cpal::SampleFormat; 8] = [
    cpal::SampleFormat::F32,
    cpal::SampleFormat::I16,
    cpal::SampleFormat::I32,
    cpal::SampleFormat::F64,
    cpal::SampleFormat::U16,
    cpal::SampleFormat::I8,
    cpal::SampleFormat::U8,
    cpal::SampleFormat::U32,
];

/// The input configuration at `rate` (None: the device's default rate): the default channel
/// count if offered, the first format of [`FORMATS`] the device offers there.
fn input_config(dev: &cpal::Device, rate: Option<u32>) -> io::Result<(cpal::StreamConfig, cpal::SampleFormat)> {
    let def = dev.default_input_config().map_err(io::Error::other)?;
    let rate = rate.unwrap_or(def.sample_rate().0);
    let ranges: Vec<cpal::SupportedStreamConfigRange> = match dev.supported_input_configs() {
        Ok(r) => r.collect(),
        // a device that does not list its configurations: its default format at the rate
        Err(_) => {
            let cfg = cpal::StreamConfig { channels: def.channels(), sample_rate: cpal::SampleRate(rate), buffer_size: cpal::BufferSize::Default };
            return Ok((cfg, def.sample_format()));
        }
    };
    let fits = |r: &cpal::SupportedStreamConfigRange| r.min_sample_rate().0 <= rate && rate <= r.max_sample_rate().0;
    for fmt in FORMATS {
        let mut cands: Vec<&cpal::SupportedStreamConfigRange> = ranges.iter().filter(|r| fits(r) && r.sample_format() == fmt).collect();
        cands.sort_by_key(|r| (r.channels() != def.channels(), r.channels()));
        if let Some(r) = cands.first() {
            let cfg = cpal::StreamConfig { channels: r.channels(), sample_rate: cpal::SampleRate(rate), buffer_size: cpal::BufferSize::Default };
            return Ok((cfg, fmt));
        }
    }
    Err(io::Error::other(format!("{}: no input format at {rate} Hz", dev.name().unwrap_or_default())))
}

fn build_input(dev: &cpal::Device, cfg: &cpal::StreamConfig, fmt: cpal::SampleFormat, input: Arc<Input>,
               gap: Arc<Gap>, sig: Arc<Sig>, epoch: u64) -> io::Result<cpal::Stream> {
    use cpal::SampleFormat as F;
    match fmt {
        F::F32 => build_typed::<f32>(dev, cfg, input, gap, sig, epoch),
        F::I16 => build_typed::<i16>(dev, cfg, input, gap, sig, epoch),
        F::I32 => build_typed::<i32>(dev, cfg, input, gap, sig, epoch),
        F::F64 => build_typed::<f64>(dev, cfg, input, gap, sig, epoch),
        F::U16 => build_typed::<u16>(dev, cfg, input, gap, sig, epoch),
        F::I8 => build_typed::<i8>(dev, cfg, input, gap, sig, epoch),
        F::U8 => build_typed::<u8>(dev, cfg, input, gap, sig, epoch),
        F::U32 => build_typed::<u32>(dev, cfg, input, gap, sig, epoch),
        f => Err(io::Error::other(format!("sample format {f:?}"))),
    }
}

/// An input stream of sample type `T`: the first channel, as f32, fed to `input`.
fn build_typed<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, input: Arc<Input>, gap: Arc<Gap>, sig: Arc<Sig>,
                  epoch: u64)
                  -> io::Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let ch = cfg.channels.max(1) as usize;
    let rate = cfg.sample_rate.0;
    let mut mono = Vec::new();
    let sg = sig.clone();
    dev.build_input_stream(cfg, move |data: &[T], _: &cpal::InputCallbackInfo| {
        sg.data();
        gap.arrived(&input, data.len() / ch, rate);
        mono.clear();
        mono.extend(data.chunks(ch).map(|f| f[0].to_sample::<f32>()));
        input.feed(&mono);
    }, move |e| sig.fail(epoch, &e.to_string()), None).map_err(io::Error::other)
}

/// The input devices with their default configuration (`2 ch, 48000 Hz, f32`) and whether
/// they offer 48 kHz.
pub fn list_inputs() -> Vec<(String, String)> {
    #[cfg(target_os = "android")]
    if let Ok(i) = android_devices(true) {
        return i.into_iter().map(|(n, _)| (n, String::new())).collect();
    }
    let _quiet = QuietStderr::new();
    let host = cpal::default_host();
    let mut out = Vec::new();
    if let Ok(ds) = host.input_devices() {
        for d in ds {
            let Ok(name) = d.name() else { continue };
            let desc = match d.default_input_config() {
                Ok(c) => {
                    let at48 = d.supported_input_configs().map(|mut r| r.any(|r| r.min_sample_rate().0 <= RATE && RATE <= r.max_sample_rate().0)).unwrap_or(false);
                    format!("{} ch, {} Hz, {}{}", c.channels(), c.sample_rate().0, c.sample_format(), if at48 { "; 48000 Hz offered" } else { "" })
                }
                Err(e) => format!("({e})"),
            };
            out.push((name, desc));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_answers_by_label_then_product_name() {
        let rows = vec![
            (15, "bottom".to_string(), "Pixel 8a".to_string(), true),
            (11, "card=1;device=0".to_string(), "USB PnP Sound Device".to_string(), true),
            (11, "card=1;device=0".to_string(), "USB PnP Sound Device".to_string(), false),
        ];
        let labels = vec![Some("Bottom microphone".to_string()),
                          Some("USB: USB-Audio - USB PnP Sound Device".to_string()),
                          Some("USB: USB-Audio - USB PnP Sound Device".to_string())];
        assert!(answers(&rows, &labels, true, "USB: USB-Audio - USB PnP Sound Device"));
        assert!(answers(&rows, &labels, true, "USB PnP Sound Device"));
        assert!(answers(&rows, &labels, true, "PnP"));
        assert!(answers(&rows, &labels, true, "Bottom microphone"));
        assert!(!answers(&rows, &labels, false, "Bottom microphone"));
        assert!(!answers(&rows[..1], &labels[..1], true, "USB: USB-Audio - USB PnP Sound Device"));
    }

    #[test]
    fn alsa_card_ids() {
        assert_eq!(alsa_card("plughw:CARD=Device_1,DEV=0").as_deref(), Some("Device_1"));
        assert_eq!(alsa_card("dsnoop:CARD=Digirig").as_deref(), Some("Digirig"));
        assert_eq!(alsa_card("hw:CARD=1,DEV=0"), None);
        assert_eq!(alsa_card("hw:1,0"), None);
        assert_eq!(alsa_card("default"), None);
    }
}
