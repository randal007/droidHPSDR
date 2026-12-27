//! The received audio over a WebSocket (`GET /audio` on the status port), for listening to the
//! radio from the interface.
//!
//! Each binary message the modem sends holds the next stretch of the input: mono, 16-bit
//! little-endian samples at [`RATE`] Hz, low-passed and taken from the 48 kHz input, about 50 ms
//! per message. The stream starts at the input's current sample; a client more than
//! [`MAX_BEHIND`] seconds behind skips ahead to the present. The modem ignores what the client
//! sends (pings answered, a close ends the stream).

use std::io::Write;
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::Input;
use verityrf_web::ws::{self, Message};
use verityrf_web::Conn;

/// The stream's sample rate.
pub const RATE: u32 = 16_000;
/// Input samples per output sample (48 kHz to 16 kHz).
const STEP: usize = (verityrf_audio::RATE / RATE) as usize;
/// Low-pass taps (windowed sinc).
const TAPS: usize = 63;
/// The low-pass's cutoff, Hz.
const CUTOFF: f64 = 7_000.0;
/// How often a message is sent.
const EVERY: Duration = Duration::from_millis(50);
/// The most the stream lags the input, seconds, before it skips ahead.
pub const MAX_BEHIND: f64 = 1.0;
/// Where a skip ahead restarts, seconds before the input's current sample.
const RESTART: f64 = 0.1;
/// How often the modem pings the client.
const PING_EVERY: Duration = Duration::from_secs(30);

/// A 48 kHz → [`RATE`] decimator: a windowed-sinc low-pass taken at every [`STEP`]th sample.
pub struct Decimator {
    taps: Vec<f32>,
    buf: Vec<f32>,
}

impl Default for Decimator {
    fn default() -> Self {
        let fs = verityrf_audio::RATE as f64;
        let mid = (TAPS - 1) as f64 / 2.0;
        let mut taps: Vec<f64> = (0..TAPS)
            .map(|i| {
                let x = i as f64 - mid;
                let sinc = if x == 0.0 { 2.0 * CUTOFF / fs } else { (2.0 * std::f64::consts::PI * CUTOFF / fs * x).sin() / (std::f64::consts::PI * x) };
                let w = 0.54 - 0.46 * (2.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64).cos();
                sinc * w
            })
            .collect();
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Decimator { taps: taps.into_iter().map(|t| t as f32).collect(), buf: Vec::new() }
    }
}

impl Decimator {
    /// Feed 48 kHz samples; the 16-bit output samples they complete, appended to `out`.
    pub fn push(&mut self, x: &[f32], out: &mut Vec<i16>) {
        self.buf.extend_from_slice(x);
        let mut i = 0;
        while i + TAPS <= self.buf.len() {
            let y: f32 = self.buf[i..i + TAPS].iter().zip(&self.taps).map(|(a, b)| a * b).sum();
            out.push((y.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16);
            i += STEP;
        }
        self.buf.drain(..i);
    }
}

/// Serve one audio WebSocket on `conn` until the client closes or stops reading.
pub fn serve(mut conn: Conn, input: Arc<Input>) {
    let head = match ws::handshake(&conn.req) {
        Ok(h) => h,
        Err(r) => {
            conn.respond(&r);
            return;
        }
    };
    if conn.stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let _ = conn.reader.get_ref().set_read_timeout(None);
    let _ = conn.stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(w) = conn.stream.try_clone() else { return };
    let w = Arc::new(Mutex::new(w));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (w, done) = (w.clone(), done.clone());
        let reader = conn.reader;
        let _ = thread::Builder::new().name("verityrf-rx-audio-read".into()).spawn(move || {
            let mut reader = reader;
            let mut rd = ws::Reader::server(&mut reader);
            loop {
                match rd.next() {
                    Ok(Message::Ping(p)) => {
                        let _ = w.lock().unwrap().write_all(&ws::frame_bytes(ws::OP_PONG, &p, None));
                    }
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            done.store(true, Ordering::Relaxed);
        });
    }
    let rate = verityrf_audio::RATE as f64;
    let mut pos = input.n();
    let mut dec = Decimator::default();
    let mut out: Vec<i16> = Vec::new();
    let mut since_ping = Duration::ZERO;
    let mut code = 1000;
    while !done.load(Ordering::Relaxed) {
        thread::sleep(EVERY);
        let n = input.n();
        if n < pos || (n - pos) as f64 > MAX_BEHIND * rate {
            pos = (n - (RESTART * rate) as i64).max(0);
            dec = Decimator::default();
        }
        let x = input.audio(pos, n);
        pos += x.len() as i64;
        out.clear();
        dec.push(&x, &mut out);
        let mut msg = Vec::with_capacity(out.len() * 2);
        for s in &out {
            msg.extend_from_slice(&s.to_le_bytes());
        }
        let mut s = w.lock().unwrap();
        if !msg.is_empty() && ws::send_binary(&mut *s, &msg).is_err() {
            code = 0;
            break;
        }
        since_ping += EVERY;
        if since_ping >= PING_EVERY {
            since_ping = Duration::ZERO;
            if s.write_all(&ws::frame_bytes(ws::OP_PING, b"", None)).is_err() {
                code = 0;
                break;
            }
        }
    }
    let mut s = w.lock().unwrap();
    if code != 0 {
        let _ = ws::send_close_reason(&mut *s, code, "");
    }
    let _ = s.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, n: usize) -> Vec<f32> {
        (0..n).map(|i| (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / verityrf_audio::RATE as f64).sin()) as f32).collect()
    }

    fn rms(v: &[i16]) -> f64 {
        (v.iter().map(|&s| (s as f64 / i16::MAX as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    #[test]
    fn one_output_sample_per_step_in_pieces() {
        let mut d = Decimator::default();
        let mut out = Vec::new();
        let x = tone(1000.0, 48_000);
        for c in x.chunks(481) {
            d.push(c, &mut out);
        }
        assert!((out.len() as i64 - (48_000 - TAPS as i64 + 1) / STEP as i64).abs() <= 1, "{}", out.len());
    }

    #[test]
    fn the_passband_keeps_its_level_and_the_stopband_is_cut() {
        for (hz, lo, hi) in [(1000.0, 0.34, 0.37), (5000.0, 0.33, 0.37), (12_000.0, 0.0, 0.01)] {
            let mut d = Decimator::default();
            let mut out = Vec::new();
            d.push(&tone(hz, 48_000), &mut out);
            let r = rms(&out[100..]);
            assert!(r >= lo && r <= hi, "{hz} Hz: rms {r}");
        }
    }
}
