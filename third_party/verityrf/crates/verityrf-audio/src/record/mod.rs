//! Recording what the modem hears and sends: the [`Tap`] the input, the output's writer and the
//! burst scheduler hand their samples and PTT edges to (never blocking: a bounded queue, events
//! dropped and counted when it is full), the [`Composer`] that turns the 48 kHz streams into
//! three-channel frames at the recording's rate (received audio, transmitted audio, PTT as a
//! full-scale square), and the FLAC and WAV writers.

pub mod flac;
pub mod wav;

use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;

use crate::resample::Resampler;
use crate::RATE;

/// What the tap carries. Positions are stream sample indices at 48 kHz: `Rx` on the input
/// stream, `Tx` and `Ptt` on the output stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Samples received (after the input gain), the first at input position `pos`.
    Rx { pos: i64, x: Vec<f32> },
    /// Samples rendered for the device, the first at output position `pos` (silent chunks are
    /// not sent).
    Tx { pos: i64, x: Vec<f32> },
    /// The transmitter keyed (`on`) or released at output position `pos`.
    Ptt { pos: i64, on: bool },
    /// A line at wall time `t`: `source` "host" (`kind` the host log's direction: `>`, `<`,
    /// `#`, ...) or "activity" (`kind` info / warn / ...).
    Line { t: f64, source: &'static str, kind: String, text: String },
    /// Write out everything received so far.
    Flush,
}

/// The recording's end of the audio paths: a bounded queue to the recorder's thread.
pub struct Tap {
    tx: SyncSender<Event>,
    dropped: AtomicU64,
    open: AtomicBool,
}

impl Tap {
    /// A tap holding at most `capacity` events; the receiver for the recorder's thread.
    pub fn new(capacity: usize) -> (Arc<Tap>, Receiver<Event>) {
        let (tx, rx) = sync_channel(capacity);
        (Arc::new(Tap { tx, dropped: AtomicU64::new(0), open: AtomicBool::new(true) }), rx)
    }

    /// Queue `e` without waiting: false when the queue is full (the event is dropped and
    /// counted) or the recorder has gone.
    pub fn send(&self, e: Event) -> bool {
        if !self.open.load(Ordering::Relaxed) {
            return false;
        }
        match self.tx.try_send(e) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
            Err(TrySendError::Disconnected(_)) => {
                self.open.store(false, Ordering::Relaxed);
                false
            }
        }
    }

    /// Whether events are still taken.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }

    /// Take no more events.
    pub fn close(&self) {
        self.open.store(false, Ordering::Relaxed);
    }

    /// Events dropped for a full queue so far.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// The recording's file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Flac,
    Wav,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "flac" => Some(Format::Flac),
            "wav" => Some(Format::Wav),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Format::Flac => "flac",
            Format::Wav => "wav",
        }
    }
}

/// Channels in a recording: received audio, transmitted audio, PTT.
pub const CHANNELS: usize = 3;
/// The PTT channel's value while keyed (full scale).
pub const PTT_HIGH: i16 = i16::MAX;

/// Where a recording is written: a file, or anything else seekable.
pub trait Out: io::Write + io::Seek + Send {}
impl<T: io::Write + io::Seek + Send> Out for T {}

/// One recording file being written.
pub enum Sink {
    Flac(flac::FlacWriter<Box<dyn Out>>),
    Wav(wav::WavWriter<Box<dyn Out>>),
}

impl Sink {
    /// A new file at `path`.
    pub fn create(path: &Path, format: Format, rate: u32) -> io::Result<Sink> {
        Self::on(Box::new(BufWriter::with_capacity(256 * 1024, File::create(path)?)), format, rate)
    }

    pub fn on(f: Box<dyn Out>, format: Format, rate: u32) -> io::Result<Sink> {
        Ok(match format {
            Format::Flac => Sink::Flac(flac::FlacWriter::new(f, rate, CHANNELS)?),
            Format::Wav => Sink::Wav(wav::WavWriter::new(f, rate, CHANNELS as u16)?),
        })
    }

    pub fn write(&mut self, interleaved: &[i16]) -> io::Result<()> {
        match self {
            Sink::Flac(w) => w.write(interleaved),
            Sink::Wav(w) => w.write(interleaved),
        }
    }

    /// The file's size so far.
    pub fn bytes(&self) -> u64 {
        match self {
            Sink::Flac(w) => w.bytes(),
            Sink::Wav(w) => w.bytes(),
        }
    }

    /// Samples per channel so far.
    pub fn samples(&self) -> u64 {
        match self {
            Sink::Flac(w) => w.samples(),
            Sink::Wav(w) => w.samples(),
        }
    }

    /// Make what is written readable if the process ends here, and hand it to the destination
    /// (WAV: the sizes in its header; FLAC: the whole frames so far, its length unknown until
    /// [`Sink::finish`]).
    pub fn checkpoint(&mut self) -> io::Result<()> {
        match self {
            Sink::Flac(w) => w.flush(),
            Sink::Wav(w) => w.update(),
        }
    }

    pub fn finish(self) -> io::Result<()> {
        use std::io::Write;
        let mut f = match self {
            Sink::Flac(w) => w.finish()?,
            Sink::Wav(w) => w.finish()?,
        };
        f.flush()
    }
}

/// A float sample as 16-bit (full scale 32767, clipped).
pub fn to_i16(v: f64) -> i16 {
    (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

/// The 48 kHz streams (received, transmitted, PTT) to interleaved 16-bit frames at `rate`
/// (48000, or 12000 through a zero-phase low-pass: output sample k is the input at 4k; PTT is
/// taken at 4k unfiltered, so it stays a square).
pub struct Composer {
    rate: u32,
    rs: Option<(Resampler, Resampler)>,
    /// Input samples taken so far.
    n_in: u64,
    /// PTT at the input positions of output samples not yet made.
    ptt: std::collections::VecDeque<bool>,
}

impl Composer {
    pub fn new(rate: u32) -> Composer {
        assert!(rate == RATE || rate == RATE / 4, "recording rate 48000 or 12000");
        let rs = (rate != RATE).then(|| {
            let cut = 0.45 * rate as f64;
            (Resampler::with_cutoff(RATE, rate, cut), Resampler::with_cutoff(RATE, rate, cut))
        });
        Composer { rate, rs, n_in: 0, ptt: Default::default() }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Input samples per output sample.
    pub fn step(&self) -> u64 {
        (RATE / self.rate) as u64
    }

    /// Output samples made so far (the next one's index).
    pub fn made(&self) -> u64 {
        self.n_in.div_ceil(self.step()) - self.ptt.len() as u64
    }

    fn put(out: &mut Vec<i16>, rx: &[f64], tx: &[f64], ptt: &mut std::collections::VecDeque<bool>) {
        for (a, b) in rx.iter().zip(tx) {
            let p = ptt.pop_front().unwrap_or(false);
            out.extend_from_slice(&[to_i16(*a), to_i16(*b), if p { PTT_HIGH } else { 0 }]);
        }
    }

    /// The next stretch of the three streams (equal lengths); frames made are appended to `out`.
    pub fn feed(&mut self, rx: &[f32], tx: &[f32], ptt: &[bool], out: &mut Vec<i16>) {
        let step = self.step();
        match &mut self.rs {
            None => {
                for i in 0..rx.len() {
                    out.extend_from_slice(&[to_i16(rx[i] as f64), to_i16(tx[i] as f64),
                                            if ptt[i] { PTT_HIGH } else { 0 }]);
                }
                self.n_in += rx.len() as u64;
            }
            Some((a, b)) => {
                for (i, &p) in ptt.iter().enumerate() {
                    if (self.n_in + i as u64) % step == 0 {
                        self.ptt.push_back(p);
                    }
                }
                self.n_in += rx.len() as u64;
                let ra = a.process(&rx.iter().map(|&v| v as f64).collect::<Vec<_>>());
                let tb = b.process(&tx.iter().map(|&v| v as f64).collect::<Vec<_>>());
                Self::put(out, &ra, &tb, &mut self.ptt);
            }
        }
    }

    /// The end of the streams: the frames still held.
    pub fn flush(&mut self, out: &mut Vec<i16>) {
        if let Some((a, b)) = &mut self.rs {
            let ra = a.flush();
            let tb = b.flush();
            Self::put(out, &ra, &tb, &mut self.ptt);
            self.ptt.clear();
        }
    }
}

/// Free space for an unprivileged user on the file system holding `dir`, bytes (None: not
/// known on this platform or the call failed).
pub fn free_space(dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a valid C string and `s` a valid out-pointer
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)]
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
        }
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let (mut a, mut t, mut f) = (0u64, 0u64, 0u64);
        // SAFETY: `w` is NUL-terminated and the out-pointers are valid
        if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut a, &mut t, &mut f) } == 0 {
            return None;
        }
        Some(a)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = dir;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_never_blocks_and_counts_drops() {
        let (tap, rx) = Tap::new(2);
        assert!(tap.send(Event::Flush));
        assert!(tap.send(Event::Flush));
        assert!(!tap.send(Event::Flush));
        assert_eq!(tap.dropped(), 1);
        drop(rx);
        assert!(!tap.send(Event::Flush));
        assert!(!tap.is_open());
        assert_eq!(tap.dropped(), 1);
    }

    #[test]
    fn composer_keeps_alignment_at_12k() {
        // an impulse at input 4000 and a PTT edge at 4000: output 1000 in both channels
        let mut c = Composer::new(12000);
        let n = 48000;
        let mut rx = vec![0f32; n];
        rx[4000] = 1.0;
        let tx = rx.clone();
        let ptt: Vec<bool> = (0..n).map(|i| (4000..8000).contains(&i)).collect();
        let mut out = Vec::new();
        for k in (0..n).step_by(480) {
            c.feed(&rx[k..k + 480], &tx[k..k + 480], &ptt[k..k + 480], &mut out);
        }
        c.flush(&mut out);
        assert_eq!(out.len(), 3 * n / 4);
        let ch = |c: usize| out.iter().skip(c).step_by(3).copied().collect::<Vec<i16>>();
        let (a, b, p) = (ch(0), ch(1), ch(2));
        let peak = (0..a.len()).max_by_key(|&i| a[i].abs()).unwrap();
        assert_eq!(peak, 1000);
        assert_eq!(a, b);
        assert_eq!(p.iter().position(|&v| v == PTT_HIGH), Some(1000));
        assert_eq!(p.iter().rposition(|&v| v == PTT_HIGH), Some(1999));
        assert!(p.iter().all(|&v| v == 0 || v == PTT_HIGH));
    }

    #[test]
    fn composer_48k_is_the_samples() {
        let mut c = Composer::new(48000);
        let mut out = Vec::new();
        c.feed(&[0.5, -1.0], &[0.0, 2.0], &[false, true], &mut out);
        c.flush(&mut out);
        assert_eq!(out, vec![16384, 0, 0, -32767, 32767, 32767]);
    }
}
