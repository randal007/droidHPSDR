//! Channel sensing against open-squelch FM noise: the noise (slow level changes, clicks,
//! digital-silence gaps, squelch flapping) is never busy; VARA FM frames, control frames and
//! voice-like audio are, within half a second, at each sensitivity as described.

use num_complex::Complex64;
use rustfft::FftPlanner;

use verityrf_fm::control::Codebook;
use verityrf_fm::frame::ConnectFrame;
use verityrf_fm::level::{Bandwidth, Record};
use verityrf_fm::modulator::Modulator;
use verityrf_fm::rx::front::FrontEnd;
use verityrf_fm::rx::sense::{ChannelSense, SenseView, Sensitivity};
use verityrf_fm::rx::Track;
use verityrf_fm::station::Station;

const FS: f64 = 48_000.0;
const BLOCK: usize = 480;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn uni(&mut self) -> f64 {
        (self.next() as f64 + 0.5) / 2_147_483_648.0
    }
    fn gauss(&mut self) -> f64 {
        (-2.0 * self.uni().ln()).sqrt() * (2.0 * std::f64::consts::PI * self.uni()).cos()
    }
}

/// The open-squelch spectrum of an FM narrow receiver (dB at Hz).
const NOISE_SHAPE: [(f64, f64); 18] = [
    (0.0, -75.0), (100.0, -60.0), (150.0, -55.0), (250.0, -53.0), (500.0, -48.0), (750.0, -54.0),
    (1000.0, -59.0), (1250.0, -68.0), (1500.0, -82.0), (1750.0, -69.0), (2000.0, -66.0), (2250.0, -66.0),
    (2500.0, -69.0), (2750.0, -78.0), (3000.0, -102.0), (3250.0, -86.0), (3500.0, -97.0), (3750.0, -120.0),
];

/// A handheld's open-squelch spectrum with no de-emphasis roll-off (dB at Hz).
const BROAD_SHAPE: [(f64, f64); 10] = [
    (0.0, -60.0), (250.0, -45.0), (500.0, -36.0), (1000.0, -40.0), (2000.0, -44.0), (3000.0, -48.0),
    (4000.0, -50.0), (5000.0, -52.0), (6000.0, -54.0), (24000.0, -80.0),
];

fn interp_db(f: f64) -> f64 {
    interp(&NOISE_SHAPE, f)
}

fn interp(shape: &[(f64, f64)], f: f64) -> f64 {
    let f = f.abs();
    for w in shape.windows(2) {
        let ((f0, d0), (f1, d1)) = (w[0], w[1]);
        if f <= f1 {
            return d0 + (d1 - d0) * (f - f0) / (f1 - f0);
        }
    }
    -120.0
}

/// `x` through a zero-phase filter of magnitude `h(f)`.
fn filter(x: &[f64], h: impl Fn(f64) -> f64) -> Vec<f64> {
    let n = x.len().next_power_of_two() * 2;
    let mut p = FftPlanner::new();
    let (fw, bw) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mut b: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).chain(std::iter::repeat(Complex64::default())).take(n).collect();
    fw.process(&mut b);
    for (k, z) in b.iter_mut().enumerate() {
        let f = if k <= n / 2 { k as f64 } else { k as f64 - n as f64 } * FS / n as f64;
        *z *= h(f) / n as f64;
    }
    bw.process(&mut b);
    b[..x.len()].iter().map(|z| z.re).collect()
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn scale_to(x: &mut [f64], dbfs: f64) {
    let k = 10f64.powf(dbfs / 20.0) / rms(x).max(1e-30);
    x.iter_mut().for_each(|v| *v *= k);
}

/// Open-squelch noise: shaped, -41 dBFS, slow level changes of +-5 dB, clicks at ~2 per s.
fn fm_noise(secs: f64, seed: u64) -> Vec<f64> {
    let n = (secs * FS) as usize;
    let mut g = Lcg(seed);
    let white: Vec<f64> = (0..n).map(|_| g.gauss()).collect();
    let mut x = filter(&white, |f| 10f64.powf(interp_db(f) / 20.0));
    scale_to(&mut x, -41.0);
    let (a, b, c) = (g.uni() * 6.3, g.uni() * 6.3, g.uni() * 6.3);
    let tau = 2.0 * std::f64::consts::PI;
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f64 / FS;
        let db = 5.0 * (0.5 * (tau * 0.13 * t + a).sin() + 0.3 * (tau * 0.41 * t + b).sin() + 0.2 * (tau * 0.9 * t + c).sin());
        *v *= 10f64.powf(db / 20.0);
    }
    let mut t = 0usize;
    loop {
        t += (-(g.uni().ln()) * FS / 2.0) as usize + 1;
        if t + 100 >= n {
            break;
        }
        let amp = 0.1 + 0.3 * g.uni();
        let sign = if g.uni() < 0.5 { -1.0 } else { 1.0 };
        for k in 0..100 {
            x[t + k] += sign * amp * (-(k as f64) / 12.0).exp();
        }
    }
    x
}

/// Digital silence over `x` in runs: (silence, sound) lengths drawn from the ranges, s.
fn gaps(x: &mut [f64], silence: (f64, f64), sound: (f64, f64), seed: u64) {
    let mut g = Lcg(seed);
    let mut i = (sound.0 * FS) as usize;
    while i < x.len() {
        let s = ((silence.0 + (silence.1 - silence.0) * g.uni()) * FS) as usize;
        let e = (i + s).min(x.len());
        x[i..e].iter_mut().for_each(|v| *v = 0.0);
        i = e + ((sound.0 + (sound.1 - sound.0) * g.uni()) * FS) as usize;
    }
}

/// A flat-sent data signal heard through the receiver's de-emphasis (750 us) and 3.5 kHz
/// low-pass.
fn deemphasis(x: &[f64]) -> Vec<f64> {
    filter(x, |f| {
        let de = 1.0 / (1.0 + (f / 212.0).powi(2)).sqrt();
        let lp = 1.0 / (1.0 + (f / 3500.0).powi(8)).sqrt();
        de * lp * 3.0
    })
}

fn vara_frame(bw: Bandwidth, seed: u64) -> Vec<f64> {
    let f = ConnectFrame::connect("N0CALL", "N1CALL", "", "", true, bw == Bandwidth::Wide).to_bytes().unwrap();
    let mut g = Lcg(seed);
    let mut x = Vec::new();
    for _ in 0..3 {
        x.extend(Modulator::new(bw).transmission(Record::CONNECT, 0, &[&f], 21, -5.0, &mut |n| g.next() % n));
    }
    x
}

fn ctrl_frame() -> Vec<f64> {
    let cb = Codebook::for_link("N0CALL", "N1CALL");
    cb.audio(5, 28, -5.0)
}

/// Voice-like audio: a 100-160 Hz pitch with harmonics to 3.4 kHz shaped by formants that
/// change every 180 ms, in syllables at ~4 per s with short pauses.
fn voice(secs: f64, seed: u64) -> Vec<f64> {
    let n = (secs * FS) as usize;
    let mut g = Lcg(seed);
    let tau = 2.0 * std::f64::consts::PI;
    let mut out = vec![0.0; n];
    let mut ph = 0.0f64;
    let seg = (0.18 * FS) as usize;
    let mut formants = [700.0, 1200.0, 2500.0];
    for i in 0..n {
        if i % seg == 0 {
            formants = [300.0 + 600.0 * g.uni(), 900.0 + 1300.0 * g.uni(), 2200.0 + 800.0 * g.uni()];
        }
        let t = i as f64 / FS;
        let f0 = 130.0 + 25.0 * (tau * 0.7 * t).sin();
        ph += tau * f0 / FS;
        let syl = (tau * 4.0 * t).sin();
        let env = if syl > -0.6 { (syl + 0.6) / 1.6 } else { 0.0 };
        let mut v = 0.0;
        let mut k = 1.0;
        while k * f0 < 3400.0 {
            let f = k * f0;
            let a: f64 = formants.iter().map(|&fm| 1.0 / (1.0 + ((f - fm) / 120.0).powi(2))).sum::<f64>() * 300.0 / f.max(300.0);
            v += a * (k * ph).sin();
            k += 1.0;
        }
        out[i] = v * env;
    }
    out
}

fn add(x: &mut [f64], y: &[f64], at: usize) {
    for (a, b) in x[at..].iter_mut().zip(y) {
        *a += b;
    }
}

/// Busy per 10 ms block.
fn sense_run(x: &[f64], sens: Sensitivity, bw: Bandwidth) -> Vec<bool> {
    sense_views(x, sens, bw).iter().map(|v| v.busy).collect()
}

fn sense_views(x: &[f64], sens: Sensitivity, bw: Bandwidth) -> Vec<SenseView> {
    let mut front = FrontEnd::new();
    let mut buf = Track::new(72_000);
    let mut s = ChannelSense::new(bw);
    s.set_sensitivity(sens);
    x.chunks(BLOCK)
        .map(|c| {
            let (m0, y) = front.process(c);
            if !y.is_empty() {
                buf.append(m0, y);
            }
            s.update(&buf);
            s.view()
        })
        .collect()
}

struct Stats {
    frac: f64,
    ons: usize,
}

fn stats(b: &[bool]) -> Stats {
    let ons = b.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(b.first() == Some(&true));
    Stats { frac: b.iter().filter(|&&v| v).count() as f64 / b.len().max(1) as f64, ons }
}

/// Seconds from block `at` to the first busy block (None: never within `within` s).
fn latency(b: &[bool], at: usize, within: f64) -> Option<f64> {
    let end = (at + (within * 100.0) as usize).min(b.len());
    (at..end).find(|&i| b[i]).map(|i| (i - at) as f64 / 100.0)
}

const ALL: [Sensitivity; 4] = [Sensitivity::Off, Sensitivity::Low, Sensitivity::Normal, Sensitivity::High];

fn quiet_case(name: &str, x: &[f64]) {
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for s in ALL {
            let v = sense_views(x, s, bw);
            let b: Vec<bool> = v.iter().map(|v| v.busy).collect();
            let st = stats(&b);
            let ofdm = v.iter().filter(|v| v.ofdm_busy).count();
            let hot = v.iter().map(|v| v.hot).max().unwrap_or(0);
            println!("{name} {bw:?} {s:?}: busy {:.1} % of the time, {} BUSY ON (OFDM {ofdm} blocks, most hot frames {hot})",
                     100.0 * st.frac, st.ons);
            assert_eq!(st.ons, 0, "{name} {bw:?} {s:?} busy {:.3}", st.frac);
        }
    }
}

#[test]
fn open_squelch_noise_is_not_busy() {
    quiet_case("noise", &fm_noise(30.0, 1));
}

#[test]
fn noise_with_digital_silence_gaps_is_not_busy() {
    let mut x = fm_noise(30.0, 2);
    gaps(&mut x, (0.05, 0.3), (0.3, 2.5), 3);
    quiet_case("gaps", &x);
}

#[test]
fn noise_with_near_silent_dropouts_is_not_busy() {
    // dropouts that are not exact zeros: a faint hiss at -85 dBFS
    let mut x = fm_noise(30.0, 8);
    let mut d = vec![1.0; x.len()];
    gaps(&mut d, (0.03, 0.3), (0.2, 1.5), 9);
    let mut g = Lcg(10);
    for (v, k) in x.iter_mut().zip(&d) {
        if *k == 0.0 {
            *v = 5.6e-5 * g.gauss();
        }
    }
    quiet_case("dropouts", &x);
}

#[test]
fn steady_broadband_noise_is_not_busy() {
    let mut g = Lcg(32);
    let white: Vec<f64> = (0..30 * 48_000).map(|_| g.gauss()).collect();
    let mut x = filter(&white, |f| 10f64.powf(interp(&BROAD_SHAPE, f) / 20.0));
    scale_to(&mut x, -35.5);
    gaps(&mut x, (0.02, 0.1), (0.3, 1.0), 33);
    quiet_case("broadband", &x);
}

#[test]
fn squelch_flapping_is_not_busy() {
    let mut x = fm_noise(30.0, 4);
    gaps(&mut x, (0.2, 2.0), (0.2, 2.0), 5);
    quiet_case("flapping", &x);
}

#[test]
fn clipped_broadband_noise_is_not_busy() {
    // the sound card clips at full scale, a -20 dB input gain follows
    let mut g = Lcg(31);
    let white: Vec<f64> = (0..30 * 48_000).map(|_| g.gauss()).collect();
    let mut x = filter(&white, |f| 10f64.powf(interp(&BROAD_SHAPE, f) / 20.0));
    scale_to(&mut x, 2.0);
    x.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0) * 0.1);
    println!("clipped: {:.1} dBFS", 20.0 * rms(&x).log10());
    quiet_case("clipped", &x);
}

#[test]
fn noise_at_other_levels_is_not_busy() {
    for (db, seed) in [(-20.0, 6), (-60.0, 7)] {
        let mut x = fm_noise(20.0, seed);
        scale_to(&mut x, db);
        quiet_case(&format!("noise {db} dBFS"), &x);
    }
}

/// A signal heard over the noise from 10 s on at `snr` dB (in-band, against the noise at
/// `quieting` dB under its level).
fn signal_case(sig: &[f64], snr: f64, quieting: f64, seed: u64) -> (Vec<f64>, usize) {
    let mut x = fm_noise(10.0 + sig.len() as f64 / FS + 3.0, seed);
    let at = 10 * 48_000;
    let mut s = sig.to_vec();
    scale_to(&mut s, -41.0 + snr);
    if quieting > 0.0 {
        let k = 10f64.powf(-quieting / 20.0);
        x[at..at + s.len()].iter_mut().for_each(|v| *v *= k);
    }
    add(&mut x, &s, at);
    (x, at / BLOCK)
}

#[test]
fn vara_fm_frames_are_busy_quickly() {
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        let sig = deemphasis(&vara_frame(bw, 9));
        for (snr, q) in [(0.0, 0.0), (10.0, 10.0), (-3.0, 0.0)] {
            let (x, at) = signal_case(&sig, snr, q, 11);
            for s in ALL {
                let b = sense_run(&x, s, bw);
                let l = latency(&b, at, 1.0);
                let before = stats(&b[..at]);
                println!("vara {bw:?} snr {snr} quieting {q} {s:?}: busy after {l:?} s, noise before {} ON", before.ons);
                assert_eq!(before.ons, 0);
                if snr >= 0.0 || s == Sensitivity::High {
                    assert!(l.is_some_and(|l| l < 0.5), "{bw:?} {snr} {s:?} {l:?}");
                }
            }
        }
    }
}

#[test]
fn control_frames_and_voice_are_busy() {
    let ctrl = deemphasis(&ctrl_frame());
    let v = voice(4.0, 12);
    let bw = Bandwidth::Narrow;
    for (name, sig, snr, q) in [("ctrl", &ctrl, 6.0, 6.0), ("voice", &v, 6.0, 0.0), ("voice", &v, 10.0, 10.0), ("voice", &v, 0.0, 0.0)] {
        let (x, at) = signal_case(sig, snr, q, 13);
        let mut lat = Vec::new();
        for s in ALL {
            let b = sense_run(&x, s, bw);
            let l = latency(&b, at, 1.5);
            let during = stats(&b[at..at + sig.len() / BLOCK]);
            println!("{name} snr {snr} quieting {q} {s:?}: busy after {l:?} s, {:.0} % of the signal", 100.0 * during.frac);
            assert_eq!(stats(&b[..at]).ons, 0);
            lat.push(l);
        }
        // Off: never by energy; High at least as quick as Normal, Normal as Low
        assert!(lat[0].is_none(), "{name} {snr} off");
        let key = |l: Option<f64>| l.unwrap_or(9.0);
        assert!(key(lat[3]) <= key(lat[2]) && key(lat[2]) <= key(lat[1]), "{name} {snr} {lat:?}");
        if snr >= 6.0 {
            assert!(lat[2].is_some_and(|l| l < 0.5), "{name} {snr} normal {lat:?}");
        }
    }
}

#[test]
fn station_signal_follows_the_sense() {
    let bw = Bandwidth::Narrow;
    let sig = deemphasis(&vara_frame(bw, 21));
    let (x, at) = signal_case(&sig, 0.0, 0.0, 22);
    let mut st = Station::new(verityrf_fm::arq::Config::new(bw, "N2CALL"));
    let b: Vec<bool> = x.chunks(BLOCK).map(|c| {
        st.process(c);
        st.signal()
    }).collect();
    assert_eq!(stats(&b[..at]).ons, 0);
    let l = latency(&b, at, 1.0);
    assert!(l.is_some_and(|l| l < 0.5), "{l:?}");
    let v = st.sense();
    assert!(v.floor_db.is_some() && v.level_db.is_some());
}

/// A closed squelch: white hiss at `dbfs` through 16-bit quantization.
fn closed_squelch(secs: f64, dbfs: f64, seed: u64) -> Vec<f64> {
    let mut g = Lcg(seed);
    let k = 10f64.powf(dbfs / 20.0);
    (0..(secs * FS) as usize).map(|_| (k * g.gauss() * 32768.0).round() / 32768.0).collect()
}

/// Busy blocks of a station fed `x` (its `signal()`: the sense or a frame heard).
fn station_run(x: &[f64], bw: Bandwidth) -> Vec<bool> {
    let mut st = Station::new(verityrf_fm::arq::Config::new(bw, "N2CALL"));
    x.chunks(BLOCK).map(|c| {
        st.process(c);
        st.signal()
    }).collect()
}

#[test]
fn closed_squelch_with_clicks_is_not_busy() {
    // -100 dBFS hiss, 5-20 ms clicks every 0.3-3 s at up to -20 dBFS, digital zero runs
    let mut x = closed_squelch(30.0, -100.0, 40);
    let mut g = Lcg(41);
    let mut t = (0.5 * FS) as usize;
    while t + 1000 < x.len() {
        let len = ((0.005 + 0.015 * g.uni()) * FS) as usize;
        let amp = 1e-3 + 0.1 * g.uni();
        let f = 200.0 + 3000.0 * g.uni();
        for k in 0..len {
            let e = (-(k as f64) / (len as f64 / 4.0)).exp();
            x[t + k] += amp * e * (2.0 * std::f64::consts::PI * f * k as f64 / FS).sin();
        }
        t += ((0.3 + 2.7 * g.uni()) * FS) as usize;
    }
    let mut zeros = vec![1.0; x.len()];
    gaps(&mut zeros, (0.05, 0.5), (0.5, 3.0), 42);
    x.iter_mut().zip(&zeros).for_each(|(v, k)| *v *= k);
    quiet_case("closed+clicks", &x);
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        assert_eq!(stats(&station_run(&x, bw)).ons, 0, "station {bw:?}");
    }
    // the hiss alone at other levels
    for (db, seed) in [(-90.0, 43), (-110.0, 44), (-120.0, 45)] {
        quiet_case(&format!("closed {db} dBFS"), &closed_squelch(20.0, db, seed));
    }
}

#[test]
fn squelch_tails_on_a_closed_squelch_are_brief_at_most() {
    // open-squelch noise for 0.2-0.5 s every 2-4 s over a closed squelch's -100 dBFS hiss
    let mut x = closed_squelch(50.0, -100.0, 50);
    let noise = fm_noise(50.0, 51);
    let mut g = Lcg(52);
    let mut bursts = Vec::new();
    let mut t = 3 * 48_000;
    for len in [0.2, 0.25, 0.28, 0.35, 0.45, 0.5, 0.22, 0.4, 0.29, 0.3, 0.5, 0.26] {
        let n = (len * FS) as usize;
        x[t..t + n].copy_from_slice(&noise[t..t + n]);
        bursts.push((t / BLOCK, (t + n) / BLOCK, len));
        t += n + ((2.0 + 2.0 * g.uni()) * FS) as usize;
    }
    assert!(t < x.len());
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for s in ALL {
            let b = sense_run(&x, s, bw);
            let mut prev_end = 0;
            for &(a, e, len) in &bursts {
                assert_eq!(stats(&b[prev_end..a]).ons, 0, "{bw:?} {s:?}: busy between bursts");
                // the burst and the half second after it
                let w = &b[a..(e + 50).min(b.len())];
                let st = stats(w);
                println!("{bw:?} {s:?} tail {len:.2} s: {} ON, busy {:.2} s", st.ons, w.iter().filter(|&&v| v).count() as f64 / 100.0);
                assert!(st.ons <= 1, "{bw:?} {s:?} tail {len}: {} ON", st.ons);
                if len < 0.3 && s != Sensitivity::High {
                    assert_eq!(st.ons, 0, "{bw:?} {s:?} tail {len}");
                }
                assert!(!b[(e + 15).min(b.len() - 1)], "{bw:?} {s:?} tail {len}: busy after it");
                prev_end = e + 50;
            }
        }
    }
}

#[test]
fn signals_opening_a_closed_squelch_are_busy_quickly() {
    // 10 s of closed squelch, then the squelch opens on a station: its carrier quiets the
    // noise by 20 dB, VARA FM frames (or voice) 10 dB over the quieted noise, then closed again
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for (name, sig) in [("vara", deemphasis(&vara_frame(bw, 60))), ("voice", voice(3.0, 61))] {
            let mut x = closed_squelch(10.0, -100.0, 62);
            let at = x.len();
            let mut open = fm_noise(sig.len() as f64 / FS, 63);
            scale_to(&mut open, -61.0);
            let mut s = sig.clone();
            scale_to(&mut s, -51.0);
            add(&mut open, &s, 0);
            x.extend(open);
            x.extend(closed_squelch(3.0, -100.0, 64));
            for sens in ALL {
                if name == "voice" && sens == Sensitivity::Off {
                    continue;
                }
                let b = sense_run(&x, sens, bw);
                let l = latency(&b, at / BLOCK, 1.0);
                println!("{name} {bw:?} {sens:?} out of a closed squelch: busy after {l:?} s");
                assert_eq!(stats(&b[..at / BLOCK]).ons, 0);
                assert!(l.is_some_and(|l| l < 0.5), "{name} {bw:?} {sens:?} {l:?}");
            }
        }
    }
}

/// 120 s of an FM wide receiver's unsquelched noise from its data port between links (rms
/// -14.6 dBFS, peaks near -3 dBFS), no transmission in it: `noise/fm_wide_receiver_port_48k.f32`
/// (48 kHz, f32 little-endian) of the test data directory (`$VERITYRF_TESTDATA`). It is not
/// busy at any sensitivity but High. Skipped without the recording.
#[test]
fn wide_receiver_port_noise_is_not_busy() {
    let Some(b) = std::env::var_os("VERITYRF_TESTDATA")
        .and_then(|d| std::fs::read(std::path::Path::new(&d).join("noise/fm_wide_receiver_port_48k.f32")).ok())
    else {
        eprintln!("skipped: needs noise/fm_wide_receiver_port_48k.f32 in the test data (VERITYRF_TESTDATA)");
        return;
    };
    let x: Vec<f64> = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64).collect();
    for sens in [Sensitivity::Low, Sensitivity::Normal] {
        let v = sense_views(&x, sens, Bandwidth::Wide);
        // the first 20 s learn the noise
        let tail = &v[2000..];
        let busy = tail.iter().filter(|v| v.busy).count() as f64 / tail.len() as f64;
        let ofdm = tail.iter().filter(|v| v.ofdm_busy).count() as f64 / tail.len() as f64;
        let energy = tail.iter().filter(|v| v.energy_busy).count() as f64 / tail.len() as f64;
        let last = tail.last().unwrap();
        eprintln!("{sens:?}: busy {busy:.3} (ofdm {ofdm:.3}, energy {energy:.3}), level {:?} floor {:?} ofdm metric {:.3} hot {}",
                  last.level_db, last.floor_db, last.ofdm, last.hot);
        assert!(busy < 0.01, "{sens:?}: busy {busy:.3} of the time (ofdm {ofdm:.3}, energy {energy:.3})");
    }
}
