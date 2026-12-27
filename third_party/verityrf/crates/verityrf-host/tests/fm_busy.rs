//! The FM engine's BUSY lines on an open-squelch receiver, in real time: band-limited noise
//! with slow level changes, clicks and digital-silence gaps gives no BUSY ON; another
//! station's VARA FM frames heard over that noise give BUSY ON within half a second, and BUSY
//! OFF follows `busy_hold` after they end. With the busy detection off, voice-like audio is
//! not busy but the frames still are.

use std::sync::{Arc, Mutex};
use std::thread;

use rustfft::num_complex::Complex64;
use rustfft::FftPlanner;
use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_fm::frame::ConnectFrame;
use verityrf_fm::level::{Bandwidth, Record};
use verityrf_fm::modulator::Modulator;
use verityrf_fm::rx::sense::Sensitivity;
use verityrf_host::fm_engine::{FmEngine, FmEngineConfig};
use verityrf_host::hub::Hub;
use verityrf_host::Host;

const FS: f64 = 48_000.0;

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

fn filter(x: &[f64], h: impl Fn(f64) -> f64) -> Vec<f64> {
    let n = x.len().next_power_of_two() * 2;
    let mut p = FftPlanner::new();
    let (fw, bw) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
    let mut b: Vec<Complex64> = x.iter().map(|&v| Complex64::new(v, 0.0)).chain(std::iter::repeat(Complex64::default())).take(n).collect();
    fw.process(&mut b);
    for (k, z) in b.iter_mut().enumerate() {
        let f = (if k <= n / 2 { k as f64 } else { n as f64 - k as f64 }) * FS / n as f64;
        *z *= h(f) / n as f64;
    }
    bw.process(&mut b);
    b[..x.len()].iter().map(|z| z.re).collect()
}

fn scale_to(x: &mut [f64], dbfs: f64) {
    let r = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
    let k = 10f64.powf(dbfs / 20.0) / r.max(1e-30);
    x.iter_mut().for_each(|v| *v *= k);
}

/// De-emphasised open-squelch noise to 3.5 kHz at -41 dBFS, +-5 dB slow level changes,
/// clicks, and 50-300 ms of digital silence every 0.5-2.5 s.
fn noise(secs: f64, seed: u64) -> Vec<f64> {
    let n = (secs * FS) as usize;
    let mut g = Lcg(seed);
    let w: Vec<f64> = (0..n).map(|_| g.gauss()).collect();
    let mut x = filter(&w, |f| {
        let de = 1.0 / (1.0 + (f / 500.0).powi(2)).sqrt();
        let hp = 1.0 / (1.0 + (200.0 / f.max(1.0)).powi(4)).sqrt();
        let lp = 1.0 / (1.0 + (f / 3300.0).powi(12)).sqrt();
        de * hp * lp
    });
    scale_to(&mut x, -41.0);
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f64 / FS;
        *v *= 10f64.powf(5.0 * (0.6 * (1.3 * t).sin() + 0.4 * (3.1 * t + 1.0).sin()) / 20.0);
    }
    let mut t = 0;
    while t + 200 < n {
        t += (-(g.uni().ln()) * FS / 2.0) as usize + 1;
        if t + 100 < n {
            for k in 0..100 {
                x[t + k] += 0.2 * (-(k as f64) / 12.0).exp();
            }
        }
    }
    let mut i = (0.5 * FS) as usize;
    while i < n {
        let e = (i + ((0.05 + 0.25 * g.uni()) * FS) as usize).min(n);
        x[i..e].iter_mut().for_each(|v| *v = 0.0);
        i = e + ((0.5 + 2.0 * g.uni()) * FS) as usize;
    }
    x
}

fn frames(seed: u64) -> Vec<f64> {
    let f = ConnectFrame::connect("N0CALL", "N1CALL", "", "", true, false).to_bytes().unwrap();
    let mut g = Lcg(seed);
    let mut x = Vec::new();
    for _ in 0..2 {
        x.extend(Modulator::new(Bandwidth::Narrow).transmission(Record::CONNECT, 0, &[&f], 21, -5.0, &mut |n| g.next() % n));
    }
    let mut y = filter(&x, |f| 1.0 / (1.0 + (f / 500.0).powi(2)).sqrt());
    scale_to(&mut y, -41.0);
    y
}

/// Voice-like audio: a 130 Hz pitch with harmonics under moving formants, in syllables.
fn voice(secs: f64) -> Vec<f64> {
    let n = (secs * FS) as usize;
    let tau = 2.0 * std::f64::consts::PI;
    let mut g = Lcg(5);
    let mut fm = [700.0, 1200.0];
    let mut x: Vec<f64> = (0..n)
        .map(|i| {
            if i % 8640 == 0 {
                fm = [300.0 + 600.0 * g.uni(), 900.0 + 1300.0 * g.uni()];
            }
            let t = i as f64 / FS;
            let env = ((tau * 4.0 * t).sin() + 0.6).max(0.0);
            (1..26).map(|k| {
                let f = 130.0 * k as f64;
                let a: f64 = fm.iter().map(|&c| 1.0 / (1.0 + ((f - c) / 120.0).powi(2))).sum();
                a * (tau * f * t).sin()
            }).sum::<f64>() * env
        })
        .collect();
    scale_to(&mut x, -35.0);
    x
}

/// Play `x` into an FM engine's input in real time; the BUSY lines with their times from
/// the start, and the engine.
fn run(x: &[f64], busy: Sensitivity) -> Vec<(f64, bool)> {
    run_own(x, busy, &[])
}

/// `run` with the spans `own` (s from the start) marked on the input as the station's own
/// transmissions (a tune or PTT test the engine's station does not know of).
fn run_own(x: &[f64], busy: Sensitivity, own: &[(f64, f64)]) -> Vec<(f64, bool)> {
    let hub = Hub::new(Host::new(), None);
    let input = Arc::new(Input::link());
    for &(a, b) in own {
        input.lock().mark_own((a * FS) as i64, (b * FS) as i64);
    }
    let sh = OutputShared::new(0.04, CHUNK, None);
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let cfg = FmEngineConfig { busy, ..FmEngineConfig::default() };
    let e = FmEngine::new(hub.clone(), input.clone(), out, cfg);
    e.start();
    let lines: Arc<Mutex<Vec<(f64, bool)>>> = Arc::default();
    let t0 = now();
    {
        let l = lines.clone();
        hub.subscribe(move |ll| {
            if ll.dir == "<" && ll.text.starts_with("BUSY ") {
                l.lock().unwrap().push((ll.t - t0, ll.text == "BUSY ON"));
            }
        });
    }
    let x: Vec<f32> = x.iter().map(|&v| v as f32).collect();
    let feeder = {
        let input = input.clone();
        thread::spawn(move || {
            for (k, c) in x.chunks(BLOCK).enumerate() {
                sleep_until(t0 + (k + 1) as f64 * BLOCK as f64 / FS);
                input.feed(c);
            }
        })
    };
    feeder.join().unwrap();
    sleep_until(now() + 0.3);
    use verityrf_host::engine::HostEngine;
    e.halt();
    let v = lines.lock().unwrap().clone();
    v
}

#[test]
fn noise_is_not_busy_and_frames_are() {
    let mut x = noise(14.0, 1);
    let at = (8.0 * FS) as usize;
    let f = frames(2);
    let end = (at + f.len()) as f64 / FS;
    for (a, b) in x[at..].iter_mut().zip(&f) {
        *a += b;
    }
    let lines = run(&x, Sensitivity::Normal);
    println!("{lines:?} (frames 8.00..{end:.2} s)");
    assert!(lines.iter().all(|&(t, _)| t > 8.0), "BUSY on the noise: {lines:?}");
    let on = lines.iter().find(|l| l.1).expect("BUSY ON");
    assert!(on.0 < 8.5, "BUSY ON at {:.2} s", on.0);
    let off = lines.iter().find(|l| !l.1).expect("BUSY OFF");
    assert!(off.0 > end + 0.9 && off.0 < end + 1.8, "BUSY OFF at {:.2} s, frames end {end:.2}", off.0);
    assert_eq!(lines.len(), 2, "{lines:?}");
}

#[test]
fn off_hears_frames_only() {
    let mut x = noise(14.0, 3);
    let v = voice(3.0);
    let at = (4.0 * FS) as usize;
    for (a, b) in x[at..].iter_mut().zip(&v) {
        *a += b;
    }
    let at2 = (9.0 * FS) as usize;
    for (a, b) in x[at2..].iter_mut().zip(&frames(4)) {
        *a += b;
    }
    let lines = run(&x, Sensitivity::Off);
    println!("off: {lines:?}");
    assert!(lines.iter().all(|&(t, _)| t > 9.0), "off: BUSY before the frames: {lines:?}");
    assert!(lines.first().is_some_and(|l| l.1 && l.0 < 9.5), "off: {lines:?}");
    let normal = run(&x, Sensitivity::Normal);
    println!("normal: {normal:?}");
    assert!(normal.first().is_some_and(|l| l.1 && l.0 > 4.0 && l.0 < 4.5), "normal: {normal:?}");
}

#[test]
fn own_transmissions_and_their_guard_are_not_busy() {
    // the radio's audio of the station's own transmission (voice-like, busy when heard from
    // another station) from 4 s to 5.6 s and on through the guard after it: no BUSY; another
    // station's frames at 9 s: BUSY ON as before
    let mut x = noise(14.0, 3);
    let at = (4.0 * FS) as usize;
    for (a, b) in x[at..].iter_mut().zip(&voice(3.0)) {
        *a += b;
    }
    let at2 = (9.0 * FS) as usize;
    for (a, b) in x[at2..].iter_mut().zip(&frames(4)) {
        *a += b;
    }
    let lines = run_own(&x, Sensitivity::Normal, &[(4.0, 5.6)]);
    println!("own: {lines:?}");
    assert!(lines.iter().all(|&(t, _)| t > 9.0), "BUSY on its own transmission: {lines:?}");
    assert!(lines.first().is_some_and(|l| l.1 && l.0 < 9.5), "{lines:?}");
}

/// A closed squelch: -100 dBFS hiss through 16-bit quantization, 5-20 ms clicks every
/// 0.3-3 s, and 0.1-0.28 s squelch tails of open-squelch noise every 2-4 s.
fn closed_squelch(secs: f64, seed: u64) -> Vec<f64> {
    let n = (secs * FS) as usize;
    let mut g = Lcg(seed);
    let mut x: Vec<f64> = (0..n).map(|_| (1e-5 * g.gauss() * 32768.0).round() / 32768.0).collect();
    let mut t = (0.5 * FS) as usize;
    while t + 1000 < n {
        let len = ((0.005 + 0.015 * g.uni()) * FS) as usize;
        let amp = 1e-3 + 0.1 * g.uni();
        for k in 0..len {
            x[t + k] += amp * (-(k as f64) / (len as f64 / 4.0)).exp() * (0.3 * k as f64).sin();
        }
        t += ((0.3 + 2.7 * g.uni()) * FS) as usize;
    }
    let tail = noise(secs, seed + 1);
    let mut t = (1.5 * FS) as usize;
    while t + ((0.3 * FS) as usize) < n {
        let len = ((0.1 + 0.18 * g.uni()) * FS) as usize;
        x[t..t + len].copy_from_slice(&tail[t..t + len]);
        t += len + ((2.0 + 2.0 * g.uni()) * FS) as usize;
    }
    x
}

#[test]
fn closed_squelch_is_not_busy_and_busy_never_toggles_faster_than_busy_hold() {
    // 10 s of closed squelch, a station's frames over its quieted noise, the squelch closed
    // again for 1.4 s, the frames again, then closed
    let f = frames(6);
    let mut open = noise(f.len() as f64 / FS, 7);
    open.iter_mut().zip(&f).for_each(|(a, b)| *a = 0.1 * *a + b);
    let mut x = closed_squelch(10.0, 8);
    let at1 = x.len() as f64 / FS;
    x.extend(&open);
    let end1 = x.len() as f64 / FS;
    x.extend(closed_squelch(1.4, 9));
    let at2 = x.len() as f64 / FS;
    x.extend(&open);
    x.extend(closed_squelch(3.0, 10));
    let lines = run(&x, Sensitivity::Normal);
    println!("{lines:?} (frames {at1:.2}..{end1:.2} s and from {at2:.2} s)");
    assert!(lines.iter().all(|&(t, _)| t > at1), "BUSY on the closed squelch: {lines:?}");
    let on = lines.first().expect("BUSY ON");
    assert!(on.1 && on.0 < at1 + 0.5, "BUSY ON at {:.2} s", on.0);
    for w in lines.windows(2) {
        assert_ne!(w[0].1, w[1].1, "{lines:?}");
        assert!(w[1].0 - w[0].0 > 0.98, "BUSY toggled within busy_hold: {lines:?}");
    }
    assert!(lines.last().is_some_and(|l| !l.1), "{lines:?}");
}
