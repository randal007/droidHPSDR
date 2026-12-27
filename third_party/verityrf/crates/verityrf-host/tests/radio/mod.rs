//! A simulated radio per station for engine-to-engine link tests: what one station's sound
//! card plays goes through its interface and transmitter, the channel, and the other station's
//! receiver, interface and sound card before it reaches that station's input. Both directions,
//! every random draw from a seed.
//!
//! Transmit side: the sound card's own sample clock (`ppm`) and write jitter, an output latency
//! the engine does not know of, the interface's drive into the radio and its clipping, pre-
//! emphasis, the deviation gain and limiter, the transmit audio filter, and the carrier keyed by
//! the station's hardware PTT (a [`SimPtt`] handed to the engine's `Output`) after the PTT
//! command latency and the radio's keying delay, or by VOX.
//!
//! Receive side: FM discriminator noise and clicks (`snr_db`, relative to [`REF_RMS`]), the
//! squelch (closed or open, with its opening delay, opening burst and tail burst), de-emphasis,
//! the receive audio filter, the receiver muted while its station transmits and for `mute_s`
//! after (digital zero; further fade-out and zero windows; a low-frequency switching thump), hum
//! and DC offset, the receive level into the sound card clipped at full scale, dropouts of
//! digital silence, the sound card's own sample clock and the arrival jitter of its blocks.
//! HF: the receiver tuned off the transmitter (`rx_offset_hz`: every received tone moved by it).

#![allow(dead_code)]

use std::f64::consts::PI;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use verityrf_audio::output::{run_writer, OutputShared, CHUNK};
use verityrf_audio::ptt::Ptt;
use verityrf_audio::{now, sleep_until, Input, Output, RATE};

/// The RMS the FM noise S/N and the deviation limiter are measured against: the FM engine's
/// transmit audio at its default drive (narrow and wide: 0.155-0.157, peaks 0.65-0.77).
pub const REF_RMS: f64 = 0.155;
/// The same for the HF engine's transmit audio (0.094-0.109, peaks ~0.3).
pub const HF_REF_RMS: f64 = 0.10;
/// The sound card's own noise floor (always present unless the radio mutes to digital zero).
const FLOOR_RMS: f64 = 3e-4;
/// `Radio::agc_idle`: the receiver's noise right after a signal, dB under the noise under it.
const AGC_HELD_DB: f64 = 18.0;
const FS: f64 = RATE as f64;

/// A deterministic generator (SplitMix64 for the state, uniform and Gaussian draws).
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn uni(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Standard normal.
    pub fn gauss(&mut self) -> f64 {
        let u = self.uni().max(1e-300);
        let v = self.uni();
        (-2.0 * u.ln()).sqrt() * (2.0 * PI * v).cos()
    }
}

/// A second-order section (direct form I).
#[derive(Clone, Default)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn rbj(b: [f64; 3], a0: f64, a: [f64; 2]) -> Self {
        Self { b: [b[0] / a0, b[1] / a0, b[2] / a0], a: [a[0] / a0, a[1] / a0], ..Default::default() }
    }
    /// Butterworth-Q low-pass at `f` Hz.
    pub fn lowpass(f: f64) -> Self {
        let w = 2.0 * PI * f / FS;
        let (c, al) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        Self::rbj([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0], 1.0 + al, [-2.0 * c, 1.0 - al])
    }
    /// Butterworth-Q high-pass at `f` Hz.
    pub fn highpass(f: f64) -> Self {
        let w = 2.0 * PI * f / FS;
        let (c, al) = (w.cos(), w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2));
        Self::rbj([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0], 1.0 + al, [-2.0 * c, 1.0 - al])
    }
    /// First order: H(s) = (1 + s t1) / (1 + s t2) by the bilinear transform, scaled to unit
    /// gain at 1 kHz.
    pub fn shelf(t1: f64, t2: f64) -> Self {
        let k = 2.0 * FS;
        let w = 2.0 * PI * 1000.0;
        let g = ((1.0 + (w * t2).powi(2)) / (1.0 + (w * t1).powi(2))).sqrt();
        let a0 = 1.0 + k * t2;
        Self { b: [g * (1.0 + k * t1) / a0, g * (1.0 - k * t1) / a0, 0.0], a: [(1.0 - k * t2) / a0, 0.0],
               ..Default::default() }
    }
    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// The top of an FM receiver's audio (its discriminator noise above it is filtered out), Hz.
const NOISE_TOP: f64 = 7000.0;
/// 750 µs emphasis, flat again above ~8 kHz.
const EMPH_T1: f64 = 750e-6;
const EMPH_T2: f64 = 20e-6;

pub fn pre_emphasis() -> Biquad {
    Biquad::shelf(EMPH_T1, EMPH_T2)
}
pub fn de_emphasis() -> Biquad {
    Biquad::shelf(EMPH_T2, EMPH_T1)
}

/// A band-pass of `order` (2 or 4) high-pass and low-pass sections each side.
fn band(lo: f64, hi: f64, sections: usize) -> Vec<Biquad> {
    let mut v = Vec::new();
    for _ in 0..sections {
        v.push(Biquad::highpass(lo));
        v.push(Biquad::lowpass(hi));
    }
    v
}

/// How the transmitter is keyed.
#[derive(Clone, Copy, Debug)]
pub enum Keying {
    /// The engine's hardware PTT: keyed `lead` s before the audio and released `tail` s after
    /// (the engine's settings), `latency` s of command latency the engine is told of.
    Ptt { lead: f64, tail: f64, latency: f64 },
    /// VOX: the carrier comes up `attack` s after the audio first exceeds the threshold and
    /// drops `hang` s after it last did; the engine has no PTT device.
    Vox { attack: f64, hang: f64 },
}

/// The squelch.
#[derive(Clone, Copy, Debug)]
pub enum Squelch {
    /// Open: no carrier is heard as open-squelch noise (`noise_rms`).
    Open,
    /// Closed: no carrier is silence; the audio opens `open_s` after the carrier (`burst_s`
    /// of noise first, the rest muted) and a burst of noise `tail_s` long follows the carrier.
    Closed { open_s: f64, burst_s: f64, tail_s: f64 },
}

/// A receive window after the station's own transmission (see `Radio::after_tx`).
#[derive(Clone, Copy, Debug)]
pub struct Fade {
    pub fade: f64,
    pub zero: f64,
    pub until: f64,
}

/// One station's radio, interface and sound card.
#[derive(Clone, Debug)]
pub struct Radio {
    pub keying: Keying,
    /// PTT command to carrier beyond what the engine is told of (command latency), s.
    pub ptt_delay: f64,
    /// The radio's transmit delay after PTT (relay, synthesiser), s.
    pub key_delay: f64,
    /// PTT released to the carrier off, s.
    pub unkey_delay: f64,
    /// Output latency the engine does not know of: its audio reaches the radio this much
    /// later than the output model places it, s.
    pub out_latency: f64,
    /// Drive into the radio's audio input (clipped at the input's full scale, ±1).
    pub tx_drive: f64,
    /// The transmitter pre-emphasises (a microphone input; a data port does not).
    pub pre_emph: bool,
    /// Deviation gain, and the deviation limiter's level in units of REF_RMS (None: no limiter).
    pub dev_gain: f64,
    pub dev_limit: Option<f64>,
    /// Transmit audio filter (Hz, two sections each side), None: flat.
    pub tx_band: Option<(f64, f64)>,
    /// Discriminator noise in the audio band, dB under REF_RMS (None: none), and clicks per s.
    pub snr_db: Option<f64>,
    pub clicks: f64,
    pub squelch: Squelch,
    /// Open-squelch / tail-burst noise RMS.
    pub noise_rms: f64,
    pub de_emph: bool,
    pub rx_band: Option<(f64, f64)>,
    /// Receive muted (digital zero) for this long after this station's own transmission, s
    /// (from the PTT release, or VOX's carrier off).
    pub mute_s: f64,
    /// Further receive windows after the release: each fades out at 100 dB/s from `fade`,
    /// is digital zero from `zero` to `until` (s after the release).
    pub after_tx: Vec<Fade>,
    /// Receive audio while muted (its station transmitting and `mute_s` after), RMS: the
    /// codec's own floor (0: digital zero).
    pub rx_floor: f64,
    /// HF: the receiver's noise after the mute (an AGC held down by its own transmission):
    /// (dB down at first, s to full), rising linearly in dB; a signal is heard at its level.
    pub agc: Option<(f64, f64)>,
    /// HF: a receiver whose AGC holds signals near its own noise: with no signal (and from its
    /// own transmission's end) its noise is `.0` dB over the `snr_db` noise (the receiver at
    /// full gain), under a signal the `snr_db` noise (the AGC turned down by the signal), after
    /// a signal `AGC_HELD_DB` under that, rising `.1` dB/s back to the full-gain noise. None:
    /// the `snr_db` noise throughout.
    pub agc_idle: Option<(f64, f64)>,
    /// The switching thump: (s after the release, length s), a low-frequency burst at
    /// -12 dBFS RMS (None: none).
    pub thump: Option<(f64, f64)>,
    /// 50 Hz hum amplitude and DC offset at the sound card input.
    pub hum: f64,
    pub dc: f64,
    /// Receive level into the sound card (clipped at ±1).
    pub rx_gain: f64,
    /// Dropouts of digital silence: mean interval (s; 0: none), length range (s).
    pub dropout_every: f64,
    pub dropout_len: (f64, f64),
    /// Sound card sample clock offset, ppm (both directions of this station).
    pub ppm: f64,
    /// Receive block arrival jitter, s (uniform 0..jitter, in order).
    pub jitter: f64,
    /// Sound card write return jitter, s (uniform 0..write_jitter; the playback clock is steady).
    pub write_jitter: f64,
    /// HF: no emphasis, squelch or FM noise; an SSB receiver's band noise instead (`snr_db`).
    pub hf: bool,
    /// HF: the received audio moved this many Hz (the receiver tuned off the transmitter).
    pub rx_offset_hz: f64,
    /// The station's `modem.turnaround` (HF), s; None: the engine's default.
    pub turnaround: Option<f64>,
}

impl Radio {
    /// A clean radio on a data port: hardware PTT with the engine's default lead and tail,
    /// a 30 ms receive recovery after transmit, a closed squelch with a short opening, flat audio.
    pub fn ideal() -> Self {
        Radio {
            keying: Keying::Ptt { lead: 0.05, tail: 0.02, latency: 0.0 },
            ptt_delay: 0.0, key_delay: 0.0, unkey_delay: 0.0, out_latency: 0.0,
            tx_drive: 1.0, pre_emph: false, dev_gain: 1.0, dev_limit: None, tx_band: None,
            snr_db: None, clicks: 0.0,
            squelch: Squelch::Closed { open_s: 0.02, burst_s: 0.0, tail_s: 0.0 }, noise_rms: 0.25,
            de_emph: false, rx_band: None, mute_s: 0.03, after_tx: Vec::new(), rx_floor: 0.0, agc: None, agc_idle: None, thump: None, hum: 0.0, dc: 0.0, rx_gain: 1.0,
            dropout_every: 0.0, dropout_len: (0.05, 0.3), ppm: 0.0, jitter: 0.0, write_jitter: 0.0, hf: false,
            rx_offset_hz: 0.0, turnaround: None,
        }
    }
    /// An HF transceiver through an SSB filter-less interface: as `ideal`, no squelch.
    pub fn ideal_hf() -> Self {
        Radio { squelch: Squelch::Open, noise_rms: FLOOR_RMS, hf: true, ..Self::ideal() }
    }
}

/// Moves audio up by a fixed frequency as it streams: the real part of its analytic signal (a
/// windowed FIR Hilbert transform, the direct path delayed to match) times exp(2 pi i f t).
struct Shifter {
    taps: Vec<f64>,
    hist: Vec<f64>,
    k: usize,
    ph: f64,
    step: f64,
}

impl Shifter {
    const LEN: usize = 255;

    fn new(hz: f64) -> Self {
        let m = (Self::LEN / 2) as i64;
        let taps = (0..Self::LEN as i64).map(|i| {
            let n = i - m;
            let w = 0.54 - 0.46 * (2.0 * PI * i as f64 / (Self::LEN - 1) as f64).cos();
            if n % 2 == 0 { 0.0 } else { w * 2.0 / (PI * n as f64) }
        }).collect();
        Shifter { taps, hist: vec![0.0; Self::LEN], k: 0, ph: 0.0, step: 2.0 * PI * hz / FS }
    }

    fn run(&mut self, x: f64) -> f64 {
        self.hist[self.k] = x;
        self.k = (self.k + 1) % Self::LEN;
        // hist[k] is now the oldest sample
        let mut im = 0.0;
        for (j, &h) in self.taps.iter().enumerate() {
            if h != 0.0 {
                im += h * self.hist[(self.k + Self::LEN - 1 - j) % Self::LEN];
            }
        }
        let re = self.hist[(self.k + Self::LEN - 1 - Self::LEN / 2) % Self::LEN];
        self.ph = (self.ph + self.step) % (2.0 * PI);
        re * self.ph.cos() - im * self.ph.sin()
    }
}

/// Times this station's transmitter changed state, from its PTT or its VOX.
#[derive(Default)]
pub struct Air {
    /// (t, on): PTT set (or VOX carrier) changes.
    events: Mutex<Vec<(f64, bool)>>,
}

impl Air {
    fn push(&self, t: f64, on: bool) {
        self.events.lock().unwrap().push((t, on));
    }
    /// The state at `t` with each ON delayed `d_on` and each OFF `d_off`: (on, time of the
    /// last change before `t` (-inf: none)).
    fn state(&self, t: f64, d_on: f64, d_off: f64) -> (bool, f64) {
        let ev = self.events.lock().unwrap();
        // the latest change in effect by `t` (changes are far apart against the delays)
        for &(te, on) in ev.iter().rev() {
            let te = te + if on { d_on } else { d_off };
            if te <= t {
                return (on, te);
            }
        }
        (false, f64::NEG_INFINITY)
    }
    /// PTT ON/OFF lines as recorded: (t, on).
    pub fn events(&self) -> Vec<(f64, bool)> {
        self.events.lock().unwrap().clone()
    }
}

/// The engine's hardware PTT: records each change on the station's `Air`.
pub struct SimPtt {
    air: Arc<Air>,
    lead: f64,
    tail: f64,
    latency: f64,
}

impl Ptt for SimPtt {
    fn set(&mut self, on: bool) -> io::Result<()> {
        self.air.push(now(), on);
        Ok(())
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn latency(&self) -> f64 {
        self.latency
    }
    fn describe(&self) -> String {
        "simulated radio".into()
    }
}

/// One station's ends: its input and output for the engine, its transmitter's history.
pub struct End {
    /// The transmit audio's (sum of squares, samples, peak) over chunks with signal.
    pub level: Arc<Mutex<(f64, u64, f32)>>,
    pub input: Arc<Input>,
    pub output: Arc<Output>,
    pub air: Arc<Air>,
    shared: Arc<OutputShared>,
}

/// A running pair of radios.
pub struct Link {
    pub a: End,
    pub b: End,
    stop: Arc<AtomicBool>,
}

impl End {
    /// RMS and peak of this station's transmit audio (at its sound card output).
    pub fn tx_level(&self) -> (f64, f32) {
        let l = self.level.lock().unwrap();
        ((l.0 / l.1.max(1) as f64).sqrt(), l.2)
    }
}

impl Link {
    /// Stop both writers and lines.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.a.shared.stop();
        self.b.shared.stop();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A sound card writer paced at its own sample clock (`ppm` off the wall clock), each write
/// returning up to `jitter` s late; `sink` gets each chunk with the time its first sample
/// plays (on the card's clock: the jitter is in the writes only).
fn spawn_writer(shared: Arc<OutputShared>, ppm: f64, jitter: f64, seed: u64,
                mut sink: Box<dyn FnMut(&[f32], f64) + Send>) {
    thread::Builder::new().name("radio-writer".into()).spawn(move || {
        let t0 = now();
        let chunk = shared.chunk as f64 / (FS * (1.0 + ppm * 1e-6));
        let mut k = 0u64;
        let mut rng = Rng::new(seed);
        let s2 = shared.clone();
        run_writer(&shared, |x| {
            k += 1;
            let due = t0 + k as f64 * chunk;
            sleep_until(due - s2.tlength + rng.uni() * jitter);
            sink(x, due);
            Ok(())
        }, || None);
    }).expect("writer");
}

/// The state of one direction: `tx`'s transmitter into `rx`'s receiver.
struct Line {
    tx: Radio,
    rx: Radio,
    tx_air: Arc<Air>,
    rx_air: Arc<Air>,
    rng: Rng,
    tx_band: Vec<Biquad>,
    rx_band: Vec<Biquad>,
    pre: Biquad,
    de: Biquad,
    /// Shapes white noise into discriminator noise (rising with frequency), then the receiver's
    /// audio bandwidth (7 kHz).
    noise_shape: Biquad,
    noise_lp: [Biquad; 2],
    noise_gain: f64,
    hum_ph: f64,
    vox_last: f64,
    vox_on: bool,
    vox_first: f64,
    dropout_left: usize,
    next_dropout: f64,
    /// Resampler: input history and the fractional position of the next output sample.
    hist: Vec<f64>,
    pos: f64,
    step: f64,
    /// The time the last processed sample was on the air.
    t: f64,
    /// The receiver's tuning offset (HF), None: on frequency.
    shift: Option<Shifter>,
    /// The last time a signal reached the receiver (`Radio::agc_idle`).
    sig_t: f64,
}

impl Line {
    fn new(tx: Radio, rx: Radio, tx_air: Arc<Air>, rx_air: Arc<Air>, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut ns = pre_emphasis();
        // the noise shaping's gain over 300-3000 Hz (measured on 2 s of noise)
        let mut chk = band(300.0, 3000.0, 2);
        let mut r2 = Rng::new(seed ^ 77);
        let mut acc = 0.0;
        let n = 2 * RATE as usize;
        let mut lp = [Biquad::lowpass(NOISE_TOP), Biquad::lowpass(NOISE_TOP)];
        for i in 0..n {
            let mut v = ns.run(r2.gauss());
            let u = lp[0].run(v);
            v = lp[1].run(u);
            for f in chk.iter_mut() {
                v = f.run(v);
            }
            if i > RATE as usize / 4 {
                acc += v * v;
            }
        }
        let noise_gain = 1.0 / (acc / (n - RATE as usize / 4) as f64).sqrt();
        ns = pre_emphasis();
        let next_dropout = if rx.dropout_every > 0.0 { now() + rx.dropout_every * (0.5 + rng.uni()) } else { f64::INFINITY };
        let step = (1.0 + tx.ppm * 1e-6) / (1.0 + rx.ppm * 1e-6);
        let shift = (rx.hf && rx.rx_offset_hz != 0.0).then(|| Shifter::new(rx.rx_offset_hz));
        Line {
            tx_band: tx.tx_band.map(|(l, h)| band(l, h, 2)).unwrap_or_default(),
            rx_band: rx.rx_band.map(|(l, h)| band(l, h, 2)).unwrap_or_default(),
            tx, rx, tx_air, rx_air, rng, pre: pre_emphasis(), de: de_emphasis(), noise_shape: ns,
            noise_lp: [Biquad::lowpass(NOISE_TOP), Biquad::lowpass(NOISE_TOP)], noise_gain,
            hum_ph: 0.0, vox_last: f64::NEG_INFINITY, vox_on: false, vox_first: f64::NEG_INFINITY,
            dropout_left: 0, next_dropout, hist: Vec::new(), pos: 1.0, step: 1.0 / step, t: 0.0,
            shift, sig_t: f64::NEG_INFINITY,
        }
    }

    /// (carrier on, time of its last change) at `t`.
    fn carrier(&mut self, t: f64) -> (bool, f64) {
        match self.tx.keying {
            Keying::Ptt { .. } => self.tx_air.state(t, self.tx.ptt_delay + self.tx.key_delay,
                                                    self.tx.ptt_delay + self.tx.unkey_delay),
            Keying::Vox { .. } => self.tx_air.state(t, 0.0, 0.0),
        }
    }

    /// The receiver's own station: (transmitting or muted, when its transmitter last went
    /// off (-inf: never)).
    fn rx_busy(&self, t: f64) -> (bool, f64) {
        let (on, at) = match self.rx.keying {
            // the radio switches to transmit with the PTT line and back with its release
            Keying::Ptt { .. } => self.rx_air.state(t, self.rx.ptt_delay, self.rx.ptt_delay + self.rx.unkey_delay),
            Keying::Vox { .. } => self.rx_air.state(t, 0.0, 0.0),
        };
        if on { (true, f64::NEG_INFINITY) } else { (t - at < self.rx.mute_s, at) }
    }

    /// One chunk of the transmitting station's sound card output, first sample at `t0` on the
    /// air: the samples for the receiving station's sound card.
    fn process(&mut self, x: &[f32], t0: f64) -> Vec<f32> {
        let tx_fs = FS * (1.0 + self.tx.ppm * 1e-6);
        let mut out = Vec::with_capacity(x.len() + 2);
        for (i, &v) in x.iter().enumerate() {
            let t = t0 + i as f64 / tx_fs;
            self.t = t;
            // the interface into the radio
            let mut s = (v as f64 * self.tx.tx_drive).clamp(-1.0, 1.0);
            if let Keying::Vox { attack, hang } = self.tx.keying {
                if s.abs() > 0.02 {
                    if !self.vox_on && t - self.vox_last > hang {
                        self.vox_first = t;
                    }
                    self.vox_last = t;
                }
                let want = t - self.vox_first >= attack && t - self.vox_last <= hang;
                if want != self.vox_on {
                    self.vox_on = want;
                    self.tx_air.push(t, want);
                }
            }
            if self.tx.pre_emph {
                s = self.pre.run(s);
            }
            s *= self.tx.dev_gain;
            if let Some(l) = self.tx.dev_limit {
                s = s.clamp(-l * REF_RMS, l * REF_RMS);
            }
            for f in self.tx_band.iter_mut() {
                s = f.run(s);
            }
            // the channel and the receiver
            let (car, since) = self.carrier(t);
            let n = self.noise_shape.run(self.rng.gauss());
            let u = self.noise_lp[0].run(n);
            let n = self.noise_lp[1].run(u) * self.noise_gain;
            let mut y;
            // the receiver's noise gain after its own transmission (its AGC recovering)
            let (muted, off_at) = self.rx_busy(t);
            let rec = match self.rx.agc {
                Some((depth, secs)) if !muted && (0.0..secs).contains(&(t - off_at - self.rx.mute_s)) => {
                    10f64.powf(-depth * (1.0 - (t - off_at - self.rx.mute_s) / secs) / 20.0)
                }
                _ => 1.0,
            };
            if self.rx.hf {
                y = if car { s } else { 0.0 };
                if let Some(sh) = self.shift.as_mut() {
                    y = sh.run(y);
                }
                if let Some(snr) = self.rx.snr_db {
                    let mut g = rec;
                    if let Some((idle_db, rise)) = self.rx.agc_idle {
                        if car && s.abs() > 1e-3 {
                            self.sig_t = t;
                        }
                        let d = t - self.sig_t;
                        // dB over the noise under a signal
                        let db = if d < 0.05 {
                            0.0
                        } else if off_at > self.sig_t {
                            idle_db
                        } else {
                            (-AGC_HELD_DB + rise * (d - 0.05)).min(idle_db)
                        };
                        g *= 10f64.powf(db / 20.0);
                    }
                    y += g * self.rng.gauss() * HF_REF_RMS * 10f64.powf(-snr / 20.0);
                }
            } else {
                y = if car {
                    let mut y = s;
                    if let Some(snr) = self.rx.snr_db {
                        y += n * REF_RMS * 10f64.powf(-snr / 20.0);
                    }
                    if self.rx.clicks > 0.0 && self.rng.uni() < self.rx.clicks / FS {
                        let sign = if self.rng.uni() < 0.5 { -1.0 } else { 1.0 };
                        y += sign * 0.8;
                    }
                    y
                } else {
                    n * self.rx.noise_rms
                };
                match self.rx.squelch {
                    Squelch::Open => {}
                    Squelch::Closed { open_s, burst_s, tail_s } => {
                        let dt = t - since;
                        if car && dt < open_s {
                            y = if dt < burst_s { n * self.rx.noise_rms } else { 0.0 };
                        } else if !car && dt >= tail_s {
                            y = 0.0;
                        }
                    }
                }
            }
            if self.rx.de_emph {
                y = self.de.run(y);
            }
            for f in self.rx_band.iter_mut() {
                y = f.run(y);
            }
            // the receiver's own transmissions
            if muted {
                y = 0.0;
            }
            let dt = t - off_at;
            let mut zero = muted;
            for w in &self.rx.after_tx {
                if (w.zero..w.until).contains(&dt) {
                    zero = true;
                } else if (w.fade..w.zero).contains(&dt) {
                    y *= 10f64.powf(-5.0 * (dt - w.fade));
                }
            }
            if zero {
                y = 0.0;
            }
            let mut thump = false;
            if let Some((at, len)) = self.rx.thump {
                let ds = dt - at;
                if (0.0..len).contains(&ds) {
                    // a 12 Hz burst under a Hann window, -12 dBFS RMS over its length
                    let w = 0.5 - 0.5 * (2.0 * PI * ds / len).cos();
                    y += 0.25 * 1.633 * w * (2.0 * PI * 12.0 * ds).sin() * 1.414;
                    thump = true;
                }
            }
            if !zero || thump {
                self.hum_ph += 2.0 * PI * 50.0 / FS;
                y += self.rx.hum * self.hum_ph.sin() + self.rx.dc + rec * self.rng.gauss() * FLOOR_RMS;
            }
            if muted && self.rx.rx_floor > 0.0 {
                y = self.rng.gauss() * self.rx.rx_floor;
            }
            y = (y * self.rx.rx_gain).clamp(-1.0, 1.0);
            if self.dropout_left > 0 {
                self.dropout_left -= 1;
                y = 0.0;
            } else if t >= self.next_dropout {
                let (a, b) = self.rx.dropout_len;
                self.dropout_left = ((a + (b - a) * self.rng.uni()) * FS) as usize;
                self.next_dropout = t + self.rx.dropout_every * (0.5 + self.rng.uni());
            }
            // the receiving sound card's clock: 4-point Hermite interpolation
            self.hist.push(y);
            while self.pos + 2.0 < self.hist.len() as f64 {
                let k = self.pos.floor() as usize;
                let f = self.pos - k as f64;
                let (ym1, y0, y1, y2) = (self.hist[k - 1], self.hist[k], self.hist[k + 1], self.hist[k + 2]);
                let c1 = 0.5 * (y1 - ym1);
                let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
                let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
                out.push((((c3 * f + c2) * f + c1) * f + y0) as f32);
                self.pos += self.step;
            }
            let drop = (self.pos.floor() as usize).saturating_sub(1);
            if drop > 0 {
                self.hist.drain(..drop);
                self.pos -= drop as f64;
            }
        }
        out
    }
}

/// Two stations' radios: A's output to B's input and B's to A's.
pub fn link(ra: Radio, rb: Radio, seed: u64) -> Link {
    let stop = Arc::new(AtomicBool::new(false));
    let ia = Arc::new(Input::link());
    let ib = Arc::new(Input::link());
    let aa = Arc::new(Air::default());
    let ab = Arc::new(Air::default());
    let mut ends = Vec::new();
    for (k, (txr, rxr, txa, rxa, to)) in [(ra.clone(), rb.clone(), aa.clone(), ab.clone(), ib.clone()),
                                          (rb.clone(), ra.clone(), ab.clone(), aa.clone(), ia.clone())]
        .into_iter().enumerate()
    {
        let tlength = 0.04;
        let sh = OutputShared::new(tlength, CHUNK, None);
        let (tx, rx) = mpsc::channel::<(f64, Vec<f32>)>();
        let lat = txr.out_latency;
        let (ppm, jit) = (txr.ppm, txr.write_jitter);
        let rx_jit = rxr.jitter;
        let mut line = Line::new(txr.clone(), rxr, txa.clone(), rxa, seed.wrapping_mul(31).wrapping_add(k as u64));
        let st = stop.clone();
        let mut jr = Rng::new(seed ^ (k as u64 + 11));
        thread::Builder::new().name("radio-line".into()).spawn(move || {
            let mut last_feed = 0.0f64;
            while let Ok((t, x)) = rx.recv() {
                if st.load(Ordering::SeqCst) {
                    return;
                }
                sleep_until(t);
                let y = line.process(&x, t);
                // the receiving card's block arrives once complete, up to its jitter late, in order
                let at = (t + x.len() as f64 / FS + jr.uni() * rx_jit).max(last_feed);
                sleep_until(at);
                last_feed = at;
                to.feed(&y);
            }
        }).expect("line");
        let level: Arc<Mutex<(f64, u64, f32)>> = Arc::default();
        let lv = level.clone();
        spawn_writer(sh.clone(), ppm, jit, seed ^ (k as u64 + 5), Box::new(move |x: &[f32], due: f64| {
            if x.iter().all(|v| v.abs() > 0.0) || x.iter().filter(|v| v.abs() > 1e-4).count() == x.len() {
                let mut l = lv.lock().unwrap();
                l.0 += x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>();
                l.1 += x.len() as u64;
                l.2 = l.2.max(x.iter().fold(0f32, |m, v| m.max(v.abs())));
            }
            let _ = tx.send((due + lat, x.to_vec()));
        }));
        assert!(sh.wait_started(2.0));
        let ptt: Option<Box<dyn Ptt>> = match txr.keying {
            Keying::Ptt { lead, tail, latency } => Some(Box::new(SimPtt { air: txa.clone(), lead, tail, latency })),
            Keying::Vox { .. } => None,
        };
        let out = Arc::new(Output::new(sh.clone(), ptt));
        ends.push(End { level, input: if k == 0 { ia.clone() } else { ib.clone() }, output: out, air: txa, shared: sh });
    }
    let b = ends.pop().unwrap();
    let a = ends.pop().unwrap();
    Link { a, b, stop }
}
