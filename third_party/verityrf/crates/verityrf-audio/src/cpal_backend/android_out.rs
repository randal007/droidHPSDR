//! The transmit stream on Android, opened on Oboe directly: a low-latency stream whose
//! callback places each buffer on the device's own presentation clock (the frame position
//! and time of `getTimestamp` against the frames written) and counts the device's underruns.
//! cpal's Oboe output opens the stream without a performance mode (the shared mixer's path,
//! which asks for 40 ms buffers in pairs every 80 ms) and hands its callback the timestamp
//! without its frame position, so the buffer's distance from playback is not known there.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use oboe::{AudioOutputCallback, AudioOutputStreamSafe, AudioStreamBase, AudioStreamBuilder,
           AudioStreamSafe, DataCallbackResult, Output, PerformanceMode, SampleRateConversionQuality,
           SharingMode, Stereo};

use super::Sig;
use crate::output::OutputShared;
use crate::{now, RATE};

pub type Stream = oboe::AudioStreamAsync<Output, Writer>;

/// `CLOCK_MONOTONIC`, the clock `getTimestamp` is asked on.
const MONOTONIC: i32 = libc::CLOCK_MONOTONIC as i32;
/// A timestamp putting the buffer further than this from playback is not used, s.
const MAX_QUEUED: f64 = 1.0;

fn monotonic() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid out-pointer
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
}

/// The stream's callback: renders the mixer's next buffer and reports where it plays.
pub struct Writer {
    shared: Arc<OutputShared>,
    sig: Arc<Sig>,
    epoch: u64,
    mono: Vec<f32>,
    /// The device's underrun count at the last callback (None before the first).
    xruns: Option<i32>,
}

impl AudioOutputCallback for Writer {
    type FrameType = (f32, Stereo);

    fn on_error_after_close(&mut self, _s: &mut dyn AudioOutputStreamSafe, e: oboe::Error) {
        self.sig.fail(self.epoch, &format!("{e:?}"));
    }

    fn on_audio_ready(&mut self, s: &mut dyn AudioOutputStreamSafe, data: &mut [(f32, f32)])
                      -> DataCallbackResult {
        let t_cb = std::time::Instant::now();
        self.sig.data();
        let n = data.len();
        let before = self.shared.rendered();
        if let Ok(x) = s.get_xrun_count() {
            if let Some(prev) = self.xruns.filter(|&p| x > p) {
                // the device played silence before this buffer: the clock is placed afresh
                self.shared.ran_dry(before);
                self.sig.xruns.fetch_add((x - prev) as u64, Ordering::Relaxed);
                self.shared.count_underruns((x - prev) as u64);
            }
            self.xruns = Some(x);
        }
        self.mono.resize(n, 0.0);
        self.shared.render(&mut self.mono);
        for (f, &v) in data.iter_mut().zip(&self.mono) {
            *f = (v, v);
        }
        let t = now();
        // the frames written before this buffer, this buffer, then playback at the timestamp's
        // frame and time
        let written = s.get_frames_written();
        let queued = match s.get_timestamp(MONOTONIC) {
            Ok(ts) if ts.timestamp > 0 => {
                let q = (written + n as i64 - ts.position) as f64 / RATE as f64
                    + ts.timestamp as f64 * 1e-9 - monotonic();
                Some(q).filter(|q| (0.0..=MAX_QUEUED).contains(q))
            }
            _ => None,
        };
        // before the first timestamp: the buffer behind a full device buffer
        let queued = queued.unwrap_or((s.get_buffer_size_in_frames().max(0) as usize + n) as f64 / RATE as f64);
        self.shared.report(self.shared.rendered(), t, queued);
        self.shared.note_callback(t_cb.elapsed());
        DataCallbackResult::Continue
    }
}

/// Open the output `name` (None or "default": the system's) as a low-latency stereo f32 stream
/// at 48 kHz, its buffer at the output's `tlength` (two bursts at the least); not started.
pub fn build(name: Option<&str>, shared: Arc<OutputShared>, sig: Arc<Sig>, epoch: u64) -> std::io::Result<Stream> {
    let _name = crate::KeepThreadName;
    let id = match name.filter(|n| !n.is_empty() && *n != "default") {
        Some(n) => Some(super::android_device_id(false, n)?
            .ok_or_else(|| std::io::Error::other(format!("no output device {n:?}")))?),
        None => None,
    };
    let tlength = shared.tlength;
    shared.set_counts_underruns();
    let cb = Writer { shared, sig, epoch, mono: Vec::new(), xruns: None };
    let mut b = AudioStreamBuilder::default()
        .set_output()
        .set_format::<f32>()
        .set_stereo()
        .set_sample_rate(RATE as i32)
        .set_performance_mode(PerformanceMode::LowLatency)
        .set_sharing_mode(SharingMode::Shared)
        .set_sample_rate_conversion_quality(SampleRateConversionQuality::Medium)
        .set_format_conversion_allowed(true)
        .set_channel_conversion_allowed(true);
    if let Some(id) = id {
        b = b.set_device_id(id);
    }
    let mut s = b.set_callback(cb).open_stream().map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let burst = s.get_frames_per_burst().max(1);
    let want = ((tlength * RATE as f64) as i32).max(2 * burst);
    let got = s.set_buffer_size_in_frames(want).unwrap_or_else(|_| s.get_buffer_size_in_frames());
    log::info!("output: {:?} {:?} {:?}, {} Hz, device {}, bursts of {burst} frames, buffer {got} of {} frames",
               s.get_audio_api(), s.get_performance_mode(), s.get_sharing_mode(), s.get_sample_rate(),
               s.get_device_id(), s.get_buffer_capacity_in_frames());
    Ok(s)
}
