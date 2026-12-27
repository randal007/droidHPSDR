//! The offline receiver (`rx_file`): a connect request rendered by the modem's own transmitter
//! is answered (PENDING, the answer sent) on the ideal and cpu clocks; a recording of a
//! caller's whole session (2300 Hz, 6000 random bytes; the calls read from its host command
//! log) delivers every byte of the payload; a caller's repeated requests are each answered
//! while the handshake is due; a 5 s transmission on a gated input is not its noise, and the
//! listener hears the caller after it; a request inside a stretch of voice is answered and
//! another station's request in the same mode is not. The recordings are `sessions/...` of the recorded test
//! data (`$VERITYRF_TESTDATA`); the cases that need them are skipped without them.

use std::path::PathBuf;

use verityrf_host::iface::{BurstSpec, Dsp, LinkSetup};
use verityrf_host::modem_dsp::ModemDsp;
use verityrf_host::rx_file::{self, RxClock, RxOptions};

/// `rel` in the recorded test data (`$VERITYRF_TESTDATA`); None, with a note, when absent.
fn testdata(rel: &str) -> Option<PathBuf> {
    let p = std::env::var_os("VERITYRF_TESTDATA").map(|d| PathBuf::from(d).join(rel));
    match p {
        Some(p) if p.exists() => Some(p),
        _ => {
            eprintln!("skipped: needs {rel} in the recorded test data (VERITYRF_TESTDATA)");
            None
        }
    }
}

/// `secs` of noise 60 dB under full scale.
fn noise(secs: f64, seed: &mut u32) -> Vec<f32> {
    (0..(secs * rx_file::RATE) as usize).map(|_| {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed as f32 / u32::MAX as f32 - 0.5) * 2e-3
    }).collect()
}

#[test]
fn a_rendered_request_is_answered() {
    for bw in [2300u32, 500, 2750] {
        let mut d = ModemDsp::default();
        d.warm = false;
        d.link(&LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call: true, others: Vec::new() });
        let req = d.render(&BurstSpec::Control { name: "request".into() }, 0.19).audio;
        let mut seed = 7;
        let mut x = noise(3.0, &mut seed);
        let at = x.len() as f64 / rx_file::RATE;
        x.extend(req.iter().zip(noise(req.len() as f64 / rx_file::RATE, &mut seed)).map(|(a, b)| a + b));
        x.extend(noise(3.0, &mut seed));
        for clock in [RxClock::Ideal, RxClock::Cpu] {
            let o = RxOptions { bw, mycalls: vec!["N0CALL".into()], clock, tail: 1.0, warm: false, ..RxOptions::default() };
            let r = rx_file::run(x.clone(), &o).unwrap();
            let ctx = format!("{bw} Hz {clock:?}");
            let b = r.bursts.iter().find(|b| b.what == "control request").unwrap_or_else(|| panic!("{ctx}: {:?}", r.bursts));
            let (b0, _) = b.span.unwrap();
            assert!((b0 - at).abs() < 0.05, "{ctx}: request at {b0} s, sent at {at} s");
            if clock == RxClock::Ideal {
                // (the cpu clock's lateness is this computer's)
                assert!(b.late.unwrap() < b.deadline.unwrap(), "{ctx}: {b:?}");
            }
            assert!(r.lines.iter().any(|(_, l)| l == "PENDING"), "{ctx}: {:?}", r.lines);
            let on = r.lines.iter().find(|(_, l)| l == "PTT ON").unwrap_or_else(|| panic!("{ctx}: no answer"));
            assert!(on.0 > b.span.unwrap().1, "{ctx}");
            assert_eq!(r.render.n, 1, "{ctx}");
            assert!(r.hear.secs > 0.0 && r.monitor.n > 0 && r.work() <= r.elapsed + 0.05, "{ctx}: {r:?}");
            assert!(r.text(true).contains("control request"), "{ctx}");
        }
    }
}

#[test]
fn a_recorded_session_is_delivered() {
    let Some(dir) = testdata("sessions/hf2300_registered_6000_random") else { return };
    let (log, payload) = (std::fs::read_to_string(dir.join("host_commands.log")).unwrap(),
                          std::fs::read(dir.join("payload.bin")).unwrap());
    // "... > CONNECT CALLER LISTENER"
    let calls: Vec<&str> = log.lines().find_map(|l| l.split("> CONNECT ").nth(1)).unwrap().split_whitespace().collect();
    let x = rx_file::load(dir.join("caller.wav").to_str().unwrap(), 0).unwrap();
    let o = RxOptions { bw: 2300, mycalls: vec![calls[1].to_string()], clock: RxClock::Ideal, ..RxOptions::default() };
    let r = rx_file::run(x, &o).unwrap();
    assert!(r.lines.iter().any(|(_, l)| l.starts_with("CONNECTED ")), "{}", r.text(true));
    assert_eq!(r.delivered, payload, "{}", r.text(true));
    assert!(r.bursts.iter().all(|b| !b.missed()), "{}", r.text(true));
}

/// A caller that repeats its request 1.3 s after each one ends (as a caller does when the
/// answer has not reached it): the first, full request at 2.0 s; a repeat (`caller f0 m26`)
/// whose first 0.25 s were lost (sent while the listener answered), not named; then two whole
/// repeats. Each whole repeat is named and answered with PENDING, the burst after its gap not
/// taken into a frame's span.
#[test]
fn repeated_requests_are_each_answered() {
    let bw = 2300;
    let mut d = ModemDsp::default();
    d.warm = false;
    d.link(&LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call: true, others: Vec::new() });
    let req = d.render(&BurstSpec::Control { name: "request".into() }, 0.19).audio;
    let rep = d.render(&BurstSpec::Control { name: "caller f0 m26".into() }, 0.19).audio;
    let rate = rx_file::RATE;
    let mut seed = 11;
    let mut x = noise(2.0, &mut seed);
    let put = |x: &mut Vec<f32>, b: &[f32], seed: &mut u32| -> (f64, f64) {
        let at = x.len() as f64 / rate;
        x.extend(b.iter().zip(noise(b.len() as f64 / rate, seed)).map(|(a, n)| a + n));
        (at, x.len() as f64 / rate)
    };
    let (_, e1) = put(&mut x, &req, &mut seed);
    // the listener's answer to it ends about 1.3 s after it: the repeat keyed then is heard
    // from 0.25 s in
    x.extend(noise(1.3 + 0.25, &mut seed));
    let cut = (0.25 * rate) as usize;
    put(&mut x, &rep[cut..], &mut seed);
    let mut whole = Vec::new();
    for _ in 0..2 {
        x.extend(noise(1.3, &mut seed));
        whole.push(put(&mut x, &rep, &mut seed));
    }
    x.extend(noise(3.0, &mut seed));
    let o = RxOptions { bw, mycalls: vec!["N0CALL".into()], clock: RxClock::Ideal, tail: 1.0, warm: false,
                        ..RxOptions::default() };
    let r = rx_file::run(x, &o).unwrap();
    let text = r.text(true);
    assert!(r.lines.iter().any(|(t, l)| l == "PENDING" && *t > e1 && *t < e1 + 1.0), "{text}");
    for (a, b) in whole {
        let named = r.bursts.iter().any(|h| h.what == "control caller f0 m26"
                                           && h.span.is_some_and(|(b0, _)| (b0 - a).abs() < 0.05));
        assert!(named, "repeat at {a:.2} s not named:\n{text}");
        let answered = r.lines.iter().any(|(t, l)| l == "PENDING" && *t > b && *t < b + 0.7);
        assert!(answered, "repeat ending {b:.2} s not answered:\n{text}");
    }
}

/// The listener's answers to a connect request and to its bare repeat at 2300 Hz: the full
/// response 0.99-1.02 s long, starting 0.11-0.12 s after the request's end; the short
/// `listener f1 m18` 0.69 s. The answer gap is the default `modem.turnaround`.
#[test]
fn connect_answers_are_timed_by_the_listener_turnaround() {
    assert_eq!(verityrf_host::config::Config::default().modem.turnaround, verityrf_host::protocol::LISTENER_TURNAROUND);
    let bw = 2300;
    let mut d = ModemDsp::default();
    d.warm = false;
    d.link(&LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call: true, others: Vec::new() });
    let req = d.render(&BurstSpec::Control { name: "request".into() }, 0.19).audio;
    let rep = d.render(&BurstSpec::Control { name: "caller f0 m26".into() }, 0.19).audio;
    let rate = rx_file::RATE;
    let mut seed = 5;
    let mut x = noise(2.0, &mut seed);
    let mut put = |x: &mut Vec<f32>, b: &[f32]| -> f64 {
        x.extend(b.iter().zip(noise(b.len() as f64 / rate, &mut seed)).map(|(a, n)| a + n));
        x.len() as f64 / rate
    };
    let e1 = put(&mut x, &req);
    // the caller's repeat 1.3 s after the listener's answer would have ended
    x.extend(noise(1.15 + 1.3, &mut 9));
    let e2 = put(&mut x, &rep);
    x.extend(noise(3.0, &mut 13));
    let o = RxOptions { bw, mycalls: vec!["N0CALL".into()], clock: RxClock::Ideal, tail: 1.0, warm: false,
                        ..RxOptions::default() };
    let r = rx_file::run(x, &o).unwrap();
    let text = r.text(true);
    let answer = |after: f64| -> (f64, f64) {
        let on = r.lines.iter().find(|(t, l)| l == "PTT ON" && *t > after).unwrap_or_else(|| panic!("no answer after {after:.2} s:\n{text}")).0;
        let off = r.lines.iter().find(|(t, l)| l == "PTT OFF" && *t > on).unwrap().0;
        (on - after, off - on)
    };
    let (gap, len) = answer(e1);
    assert!((0.10..=0.16).contains(&gap), "full response {gap:.3} s after the request (expected 0.11-0.12):\n{text}");
    assert!((0.98..=1.03).contains(&len), "full response {len:.3} s long (expected 0.99-1.02):\n{text}");
    // a one-round answer ends 1.15-1.19 s after the request
    assert!(gap + len <= 1.19, "full response ends {:.3} s after the request:\n{text}", gap + len);
    let (gap, len) = answer(e2);
    assert!((0.10..=0.16).contains(&gap), "short response {gap:.3} s after the repeat:\n{text}");
    assert!((0.67..=0.71).contains(&len), "short response {len:.3} s long (expected 0.69):\n{text}");
}

/// The transmissions of a recording on a gated input: runs of 10 ms blocks holding sound,
/// stream seconds.
fn transmissions(x: &[f32]) -> Vec<(f64, f64)> {
    let mut tx = Vec::new();
    let mut on: Option<usize> = None;
    for (i, b) in x.chunks(480).enumerate() {
        match (b.iter().any(|&v| v != 0.0), on) {
            (true, None) => on = Some(i),
            (false, Some(a)) => {
                tx.push((a as f64 * 0.01, i as f64 * 0.01));
                on = None;
            }
            _ => {}
        }
    }
    tx
}

/// A caller on a gated input (digital zero between its transmissions) sends a 5.0 s
/// transmission, its handshake frame again one level down: its level is not taken for the
/// input's noise, and the next transmission has its onset at the gate's level.
/// `sessions/hf2300_gated_long_handshake/caller.wav`: the pre-2027 tables at 2300 Hz, 5.0 s
/// from 15.2 s, the next at 21.71 s. Skipped without the recording.
#[test]
fn a_long_transmission_on_a_gated_input_is_not_its_noise() {
    let Some(dir) = testdata("sessions/hf2300_gated_long_handshake") else { return };
    let mut x = rx_file::load(dir.join("caller.wav").to_str().unwrap(), 0).unwrap();
    x.truncate(30 * 48000);
    let tx = transmissions(&x);
    let k = tx.iter().position(|t| t.1 - t.0 > 4.9).expect("a 5 s transmission");
    let (s2, _) = tx[k + 1];
    let mut c = verityrf_audio::InputCore::link();
    let at = (s2 * 48000.0) as usize;
    for b in x[..at + 4800].chunks(verityrf_audio::BLOCK) {
        c.push_block(b, 0.0);
    }
    assert!(!c.noise_own && c.threshold() <= verityrf_audio::input::GATE, "threshold {} noise {}", c.threshold(), c.noise);
    let o = c.onset(at as i64 - 9600);
    assert!(o.is_some_and(|o| (o - at as i64).abs() < 960), "onset {o:?} vs {at}");
}

/// The HF listener on a gated input links on the caller's second handshake, 5.0 s long, and
/// hears and answers the caller's next burst: `sessions/hf2300_2027_gated_long_handshake/`
/// (the 2027 tables at 2300 Hz; its L4 handshake with a 10.7 ms dropout 0.98 s in, the L3
/// handshake from 8.65 s, `START LEVEL 6` at 14.39 s). The calls are read from its host command
/// log; without the recording the case is skipped.
#[test]
fn the_listener_hears_the_caller_after_a_long_handshake() {
    let Some(dir) = testdata("sessions/hf2300_2027_gated_long_handshake") else { return };
    let log = std::fs::read_to_string(dir.join("host_commands.log")).unwrap();
    let mut x = rx_file::load(dir.join("caller.wav").to_str().unwrap(), 0).unwrap();
    x.truncate(20 * 48000);
    let tx = transmissions(&x);
    let k = tx.iter().position(|t| t.1 - t.0 > 4.9).expect("a 5 s transmission");
    let (s2, e2) = tx[k + 1];
    let calls: Vec<&str> = log.lines().find_map(|l| l.split("> CONNECT ").nth(1)).unwrap().split_whitespace().collect();
    let o = RxOptions { bw: 2300, mycalls: vec![calls[1].to_string()], clock: RxClock::Ideal, tail: 2.0, warm: false,
                        set: vara_dsp::table_set::TableSet::Y2027, ..RxOptions::default() };
    let r = rx_file::run(x, &o).unwrap();
    let text = r.text(true);
    assert!(r.lines.iter().any(|(t, l)| l.starts_with("CONNECTED ") && *t < s2), "no link:\n{text}");
    let heard = r.bursts.iter().any(|b| b.span.is_some_and(|(a, _)| (a - s2).abs() < 0.3) && b.what.starts_with("control "));
    assert!(heard, "the burst at {s2:.2}-{e2:.2} s not heard:\n{text}");
    assert!(r.lines.iter().any(|(t, l)| l == "PTT ON" && *t > e2 && *t < e2 + 0.6), "the burst ending {e2:.2} s not answered:\n{text}");
}

/// `secs` of voice-like sound at 48 kHz, RMS about `rms`: the harmonics of a pitch gliding
/// between 110 and 180 Hz up to 3 kHz, shaped by two formants (700 and 1200 Hz), its level
/// rising and falling four times a second, never silent.
fn voice(secs: f64, rms: f32) -> Vec<f32> {
    let rate = rx_file::RATE;
    let n = (secs * rate) as usize;
    let mut phase = vec![0f64; 28];
    let formant = |f: f64| (-((f - 700.0) / 250.0).powi(2)).exp() + 0.7 * (-((f - 1200.0) / 300.0).powi(2)).exp() + 0.05;
    let mut x = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate;
        let f0 = 145.0 + 35.0 * (2.0 * std::f64::consts::PI * 0.37 * t).sin();
        let env = 0.6 + 0.4 * (2.0 * std::f64::consts::PI * 4.0 * t).sin();
        let mut v = 0.0;
        for (h, p) in phase.iter_mut().enumerate() {
            let f = f0 * (h + 1) as f64;
            *p += 2.0 * std::f64::consts::PI * f / rate;
            if f < 3000.0 {
                v += formant(f) * p.sin();
            }
        }
        x.push((env * v) as f32);
    }
    let r = (x.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
    x.into_iter().map(|v| v * rms / r).collect()
}

#[test]
fn a_request_amid_voice_is_answered_and_another_stations_is_not() {
    // a request inside a stretch of voice as loud as it (no energy onset of its own), and a
    // request in the same mode to another station: the first is answered, the second not
    for bw in [500u32, 2300] {
        let render = |to: &str| {
            let mut d = ModemDsp::default();
            d.warm = false;
            d.link(&LinkSetup { caller: "N1CALL".into(), listener: to.into(), bw, we_call: true, others: Vec::new() });
            d.render(&BurstSpec::Control { name: "request".into() }, 0.19).audio
        };
        let (mine, other) = (render("N0CALL"), render("N2CALL"));
        let rms = |v: &[f32]| (v.iter().map(|a| a * a).sum::<f32>() / v.len() as f32).sqrt();
        let mut seed = 9;
        let mut x = noise(2.0, &mut seed);
        let v = voice(14.0, rms(&mine));
        let (at, other_at) = (3.0, 9.0);
        x.extend(v.iter().zip(noise(14.0, &mut seed)).map(|(a, b)| a + b));
        x.extend(noise(4.0, &mut seed));
        for (req, t) in [(&mine, at), (&other, other_at)] {
            let s = (t * rx_file::RATE) as usize;
            for (i, r) in req.iter().enumerate() {
                x[s + i] += r;
            }
        }
        let o = RxOptions { bw, mycalls: vec!["N0CALL".into()], clock: RxClock::Ideal, tail: 1.0, warm: false, ..RxOptions::default() };
        let r = rx_file::run(x, &o).unwrap();
        let reqs: Vec<f64> = r.bursts.iter().filter(|b| b.what.contains("request") || b.what.contains("m26")).filter_map(|b| b.span.map(|s| s.0)).collect();
        assert_eq!(reqs.len(), 1, "{bw} Hz: {:?}", r.bursts);
        assert!((reqs[0] - at).abs() < 0.1, "{bw} Hz: request at {} s, sent at {at} s", reqs[0]);
        assert_eq!(r.lines.iter().filter(|(_, l)| l == "PENDING").count(), 1, "{bw} Hz: {:?}", r.lines);
    }
}
