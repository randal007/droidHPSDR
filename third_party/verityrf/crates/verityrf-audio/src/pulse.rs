//! PulseAudio (Linux): the precise-timing backend. The transmit stream is written on the
//! server's demand from a thread of its own (SCHED_FIFO when permitted, with the library's
//! own event thread), `tlength` in front of playback and a one-chunk prebuffer; the receive
//! stream is read in 10 ms blocks, each stamped with its arrival.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use libpulse_binding::def::BufferAttr;
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::Direction;
use libpulse_simple_binding::Simple;

use crate::input::Input;
use crate::output::{write_until, OutputShared};
use crate::recover::{log_said, Backoff, Gap, Limiter, BACKOFF_HEALTHY};
use crate::{now, rt, BLOCK, RATE};

fn spec() -> Spec {
    Spec { format: Format::F32le, channels: 1, rate: RATE }
}

fn pa_err(e: libpulse_binding::error::PAErr) -> io::Error {
    io::Error::other(e.to_string().unwrap_or_else(|| format!("{e:?}")))
}

/// Open the transmit stream on `sink` (None: the server's default) and start its writer.
/// `prio`: SCHED_FIFO priority for the writer and the library's thread (None: normal).
/// When a write fails (the server went away) the output is marked dead and the stream opened
/// again after [`Backoff`]'s delays; it is alive again once it opens.
pub fn start_output(sink: Option<&str>, tlength_ms: u32, chunk: usize, prio: Option<i32>,
                    ref_input: Option<Arc<Input>>)
                    -> io::Result<(Arc<OutputShared>, thread::JoinHandle<()>)> {
    let shared = OutputShared::new(tlength_ms as f64 / 1000.0, chunk, ref_input);
    let sink = sink.map(str::to_string);
    let (tx, rx) = mpsc::channel::<io::Result<()>>();
    let sh = shared.clone();
    let h = thread::Builder::new().name("verityrf-pa-writer".into()).spawn(move || {
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: tlength_ms * RATE / 1000 * 4,
            prebuf: chunk as u32 * 4,
            minreq: chunk as u32 * 4,
            fragsize: u32::MAX,
        };
        let dev = sink.clone().unwrap_or_else(|| "default".into());
        let mut tx = Some(tx);
        let mut lost_log = Limiter::default();
        let mut back_log = Limiter::default();
        let mut retry = Limiter::default();
        let mut backoff = Backoff::default();
        let mut lost_at: Option<f64> = None;
        let mut next = 0.0;
        while !sh.stopped() {
            if lost_at.is_some() {
                let t = now();
                if t < next {
                    thread::sleep(Duration::from_secs_f64((next - t).min(0.1)));
                    continue;
                }
            }
            let before = rt::threads();
            let s = match Simple::new(None, "VerityRF", Direction::Playback, sink.as_deref(),
                                      "transmit", &spec(), None, Some(&attr)) {
                Ok(s) => s,
                Err(e) => {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(Err(pa_err(e)));
                        return;
                    }
                    let t = now();
                    log_said(module_path!(), log::Level::Warn, retry.hit(t),
                             &format!("output {dev}: reopen failed: {}", pa_err(e)));
                    next = t + backoff.delay();
                    continue;
                }
            };
            if let Some(p) = prio {
                // this thread and the library's event thread that moves the samples to the
                // server (at normal priority a loaded host can starve it, leaving whole quanta
                // missing mid-burst)
                let mut ok = rt::set_fifo(0, p);
                for t in rt::threads() {
                    if !before.contains(&t) {
                        ok &= rt::set_fifo(t, p);
                    }
                }
                if tx.is_some() {
                    if ok {
                        log::info!("output: writer threads at SCHED_FIFO {p}");
                    } else {
                        log::warn!("output: realtime priority not permitted: the writer runs at \
                                    normal priority");
                    }
                }
            }
            let t_open = now();
            match (tx.take(), lost_at.take()) {
                (Some(tx), _) => {
                    let _ = tx.send(Ok(()));
                }
                (None, Some(t)) => {
                    sh.device_back(((t_open - t).max(0.0) * RATE as f64) as i64);
                    log_said(module_path!(), log::Level::Warn, back_log.hit(t_open),
                             &format!("output {dev}: open again after {:.1} s", t_open - t));
                }
                (None, None) => {}
            }
            let mut bytes = Vec::with_capacity(chunk * 4);
            let r = write_until(&sh, |x| {
                bytes.clear();
                for v in x {
                    bytes.extend_from_slice(&v.to_le_bytes());
                }
                s.write(&bytes).map_err(pa_err)
            }, || s.get_latency().ok().map(|l| l.0 as f64 / 1e6));
            match r {
                Ok(()) => {
                    let _ = s.drain();
                }
                Err(e) => {
                    let t = now();
                    sh.device_lost();
                    if t - t_open >= BACKOFF_HEALTHY {
                        backoff.reset();
                    }
                    log_said(module_path!(), log::Level::Error, lost_log.hit(t),
                             &format!("output {dev}: write failed ({e}); reopening"));
                    lost_at = Some(t);
                    next = t + backoff.delay();
                }
            }
        }
        sh.stop();
    })?;
    rx.recv().map_err(|_| io::Error::other("writer thread ended"))??;
    if !shared.wait_started(5.0) {
        shared.stop();
        return Err(io::Error::other("transmit stream did not start"));
    }
    Ok((shared, h))
}

/// Open the receive stream on `source` (None: the default; a sink's monitor is `NAME.monitor`)
/// and feed `input` from it. When a read fails (the server went away) the input is marked dead,
/// fed silence at the wall clock's pace and the stream opened again after [`Backoff`]'s
/// delays; it is alive again once it opens.
pub fn start_input(source: Option<&str>, input: Arc<Input>) -> io::Result<thread::JoinHandle<()>> {
    start_input_until(source, input, Arc::new(AtomicBool::new(false)))
}

/// `start_input` that closes the stream and ends its thread once `stop` is set (within one
/// 10 ms read).
pub fn start_input_until(source: Option<&str>, input: Arc<Input>, stop: Arc<AtomicBool>)
                         -> io::Result<thread::JoinHandle<()>> {
    let source = source.map(str::to_string);
    let (tx, rx) = mpsc::channel::<io::Result<()>>();
    let h = thread::Builder::new().name("verityrf-pa-reader".into()).spawn(move || {
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: (BLOCK * 4) as u32,
        };
        let dev = source.clone().unwrap_or_else(|| "default".into());
        let mut tx = Some(tx);
        let mut lost_log = Limiter::default();
        let mut back_log = Limiter::default();
        let mut retry = Limiter::default();
        let mut backoff = Backoff::default();
        let gap = Gap::new();
        let mut next = 0.0;
        let mut lost_at = 0.0;
        let mut raw = vec![0u8; BLOCK * 4];
        let mut x = vec![0f32; BLOCK];
        while !stop.load(Ordering::Relaxed) {
            if gap.is_open() {
                let t = now();
                gap.to(t);
                if t < next {
                    thread::sleep(Duration::from_secs_f64((next - t).min(0.02)));
                    continue;
                }
            }
            let s = match Simple::new(None, "VerityRF", Direction::Record, source.as_deref(),
                                      "receive", &spec(), None, Some(&attr)) {
                Ok(s) => s,
                Err(e) => {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(Err(pa_err(e)));
                        return;
                    }
                    let t = now();
                    log_said(module_path!(), log::Level::Warn, retry.hit(t),
                             &format!("input {dev}: reopen failed: {}", pa_err(e)));
                    next = t + backoff.delay();
                    continue;
                }
            };
            let t_open = now();
            if let Some(tx) = tx.take() {
                let _ = tx.send(Ok(()));
            }
            if gap.is_open() {
                // alive again with the first read (`Gap::arrived`)
                gap.to(t_open);
                log_said(module_path!(), log::Level::Warn, back_log.hit(t_open),
                         &format!("input {dev}: open again after {:.1} s", t_open - lost_at));
            }
            while !stop.load(Ordering::Relaxed) {
                if let Err(e) = s.read(&mut raw) {
                    let t = now();
                    lost_at = t;
                    gap.begin(&input, RATE, t);
                    if t - t_open >= BACKOFF_HEALTHY {
                        backoff.reset();
                    }
                    log_said(module_path!(), log::Level::Error, lost_log.hit(t),
                             &format!("input {dev}: read failed ({}); reopening", pa_err(e)));
                    next = t + backoff.delay();
                    break;
                }
                gap.arrived(&input, BLOCK, RATE);
                for (i, c) in raw.chunks_exact(4).enumerate() {
                    x[i] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                }
                input.feed(&x);
            }
        }
    })?;
    rx.recv().map_err(|_| io::Error::other("reader thread ended"))??;
    Ok(h)
}

/// The source (`input`) or sink named `name` (None: the default) opens now; closed at once.
/// An error of kind `NotFound` when the server has no such device.
pub fn present(input: bool, name: Option<&str>) -> io::Result<()> {
    let dir = if input { Direction::Record } else { Direction::Playback };
    match Simple::new(None, "VerityRF", dir, name, "probe", &spec(), None, None) {
        Ok(_) => Ok(()),
        Err(e) => {
            let e = pa_err(e);
            let missing = e.to_string().to_lowercase().contains("no such entity");
            Err(if missing { io::Error::new(io::ErrorKind::NotFound, e.to_string()) } else { e })
        }
    }
}

/// The server's sinks and sources (`pactl list short`), for --list-devices.
pub fn list_devices() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for kind in ["sinks", "sources"] {
        if let Ok(o) = std::process::Command::new("pactl").args(["list", "short", kind]).output() {
            for line in String::from_utf8_lossy(&o.stdout).lines() {
                if let Some(name) = line.split('\t').nth(1) {
                    out.push((kind.trim_end_matches('s').to_string(), name.to_string()));
                }
            }
        }
    }
    out
}

/// The source `name` as pactl names it ("" or "default": the default source).
fn source_arg(name: &str) -> &str {
    if name.is_empty() || name == "default" { "@DEFAULT_SOURCE@" } else { name }
}

/// The volume of source `name` ("" : the default source), percent of its normal level: the
/// first channel's, as `pactl get-source-volume` reports it.
pub fn source_volume(name: &str) -> io::Result<u32> {
    let o = std::process::Command::new("pactl").args(["get-source-volume", source_arg(name)]).output()?;
    if !o.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&o.stderr).trim().to_string()));
    }
    parse_volume(&String::from_utf8_lossy(&o.stdout))
        .ok_or_else(|| io::Error::other("pactl: no volume in its answer"))
}

/// Set the volume of source `name` ("" : the default source) on every channel, percent of
/// its normal level (0-150).
pub fn set_source_volume(name: &str, pct: u32) -> io::Result<()> {
    let o = std::process::Command::new("pactl")
        .args(["set-source-volume", source_arg(name), &format!("{}%", pct.min(150))]).output()?;
    if !o.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&o.stderr).trim().to_string()));
    }
    Ok(())
}

/// The first `NN%` in pactl's volume line.
fn parse_volume(s: &str) -> Option<u32> {
    s.split_whitespace().find_map(|w| w.strip_suffix('%')?.parse().ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pactl_volume_line() {
        let l = "Volume: front-left: 52428 /  80% / -5.81 dB,   front-right: 52428 /  80% / -5.81 dB\n        balance 0.00\n";
        assert_eq!(super::parse_volume(l), Some(80));
        assert_eq!(super::parse_volume("Volume: mono: 65536 / 100% / 0.00 dB"), Some(100));
        assert_eq!(super::parse_volume("nothing"), None);
        assert_eq!(super::source_arg(""), "@DEFAULT_SOURCE@");
        assert_eq!(super::source_arg("x.monitor"), "x.monitor");
    }
}
