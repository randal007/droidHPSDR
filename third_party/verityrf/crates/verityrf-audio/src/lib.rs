//! VerityRF's sound-card side: the input stream with its sample clock, block levels and noise floor; the output
//! stream with bursts scheduled at stream positions and PTT placed on the real audio; the
//! PulseAudio and cpal backends; the (tr)uSDX (audio and PTT on its USB serial port); PTT
//! devices (rigctld, serial RTS/DTR, CM108 GPIO); USB devices driven directly (`usb`: USB
//! serial adapters and HID reports, for Android and `usb:VVVV:PPPP` names); sample-rate
//! conversion; the MISSING SOUNDCARD watchdog; the recording's tap, composer and FLAC/WAV writers
//! (`record`).

pub mod cm108;
pub mod devnames;
pub mod digirig;
pub mod digirig_levels;
pub mod hamlib;
pub mod input;
pub mod output;
pub mod present;
pub mod ptt;
pub mod record;
pub mod recover;
pub mod resample;
pub mod rigpanel;
pub mod rigserve;
pub mod rt;
pub mod stdin;
pub mod trusdx;
pub mod usb;
pub mod watchdog;

/// Hamlib (rig control), linked statically.
pub use verityrf_hamlib_sys as hamlib_sys;

#[cfg(all(feature = "pulse", target_os = "linux"))]
pub mod pulse;

#[cfg(feature = "cpal")]
pub mod cpal_backend;

pub use input::{Input, InputCore};
pub use output::{Edge, Output, OutputShared};
pub use ptt::Ptt;
pub use watchdog::{AudioWatch, Watch};

/// A writer to the process's standard error as it is now (Unix: a duplicate of descriptor 2),
/// for a logger: its lines still reach standard error while descriptor 2 itself is sent to
/// /dev/null around an ALSA device enumeration.
pub fn log_stderr() -> Box<dyn std::io::Write + Send> {
    #[cfg(unix)]
    {
        use std::os::fd::FromRawFd;
        // SAFETY: a new descriptor owned by the returned file
        let fd = unsafe { libc::dup(2) };
        if fd >= 0 {
            return Box::new(unsafe { std::fs::File::from_raw_fd(fd) });
        }
    }
    Box::new(std::io::stderr())
}

/// Sample rate of every stream, Hz.
pub const RATE: u32 = 48000;
/// Input read size (10 ms).
pub const BLOCK: usize = 480;

/// Puts the calling thread's own name back on its OS thread when dropped. On Android a JNI
/// attach (the platform's audio and USB services) names the thread `Thread-N`; elsewhere a
/// no-op.
pub struct KeepThreadName;

impl Drop for KeepThreadName {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(n) = std::thread::current().name() {
            // the kernel keeps 15 bytes and the NUL
            let b: Vec<u8> = n.bytes().filter(|&c| c != 0).take(15).collect();
            if let Ok(c) = std::ffi::CString::new(b) {
                // SAFETY: PR_SET_NAME reads a NUL-terminated string of at most 16 bytes
                unsafe { libc::prctl(libc::PR_SET_NAME, c.as_ptr() as libc::c_ulong, 0, 0, 0) };
            }
        }
    }
}

/// Wall time, s since the epoch.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Sleep until wall time `t` (at once if passed): coarse sleep, then short steps.
pub fn sleep_until(t: f64) {
    loop {
        let left = t - now();
        if left <= 0.0 {
            return;
        }
        let step = if left > 0.004 { left - 0.002 } else { left };
        std::thread::sleep(std::time::Duration::from_secs_f64(step));
    }
}
