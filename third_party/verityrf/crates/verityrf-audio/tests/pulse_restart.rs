//! Loopback on a PulseAudio null sink across a restart of the server: the output writes into
//! SINK, the input reads SINK.monitor; the server is stopped and started again; both streams
//! are marked dead, opened again, and bursts asked for after it land where they landed before it (both clocks
//! placed again) with the input's position in step with the wall clock.
//! Runs only with VERITYRF_TEST_SINK=<null sink name> and VERITYRF_TEST_RESTART=<shell command
//! that stops the server and starts it again with that sink> (the caller runs a private server).

#![cfg(all(feature = "pulse", target_os = "linux"))]

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{CHUNK, TLENGTH_MS};
use verityrf_audio::{now, pulse, Input, Output, RATE};

/// A 1 kHz burst `secs` long played `gap` s after now: how far from the asked time it landed
/// on the monitor, s.
fn burst(out: &Output, input: &Input, secs: f64, gap: f64) -> f64 {
    let n = (secs * RATE as f64) as usize;
    let audio: Vec<f32> = (0..n)
        .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / RATE as f32).sin())
        .collect();
    let t_ref = now();
    let (s, e) = out.play(audio, Some(t_ref), gap, |_| {});
    assert_eq!(e - s, n as i64);
    thread::sleep(Duration::from_millis(200));
    let on = input.onset(input.sample_at(t_ref)).expect("burst on the monitor");
    input.time_of(on) - (t_ref + gap)
}

#[test]
fn server_restart_is_recovered() {
    let (Ok(sink), Ok(restart)) = (std::env::var("VERITYRF_TEST_SINK"), std::env::var("VERITYRF_TEST_RESTART")) else {
        eprintln!("VERITYRF_TEST_SINK / VERITYRF_TEST_RESTART not set: skipped");
        return;
    };
    let input = Arc::new(Input::new(0.02, 4.0));
    pulse::start_input(Some(&format!("{sink}.monitor")), input.clone()).unwrap();
    assert!(input.wait(RATE as i64, 3.0));
    let (t0, n0) = (now(), input.n());
    let (sh, _h) = pulse::start_output(Some(&sink), TLENGTH_MS, CHUNK, None, Some(input.clone())).unwrap();
    let out = Output::new(sh.clone(), None);
    thread::sleep(Duration::from_millis(1000));
    // (without a monitor of the output its own latency beyond the device queue is not
    // measured: the bursts land a constant few tens of ms from asked)
    let mut before = 0.0;
    for k in 0..3 {
        let err = burst(&out, &input, 0.3, 0.1);
        eprintln!("before: burst {k} landed {err:+.4} s from asked");
        assert!(err.abs() < 0.06);
        before += err / 3.0;
    }

    let behind0 = (now() - t0) - (input.n() - n0) as f64 / RATE as f64;
    eprintln!("input position {behind0:+.3} s from the wall clock before the restart");
    assert!(std::process::Command::new("sh").args(["-c", &restart]).status().unwrap().success());
    let deadline = now() + 3.0;
    while now() < deadline && (input.alive() || sh.running()) {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!input.alive() && !sh.running(), "not marked dead");
    let deadline = now() + 20.0;
    while now() < deadline && !(input.alive() && sh.running()) {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(input.alive() && sh.running(), "not back");
    thread::sleep(Duration::from_millis(1000));
    let behind = (now() - t0) - (input.n() - n0) as f64 / RATE as f64;
    eprintln!("input position {behind:+.3} s from the wall clock after it");
    assert!((behind - behind0).abs() < 0.3);
    for k in 0..3 {
        let err = burst(&out, &input, 0.3, 0.1);
        eprintln!("after: burst {k} landed {err:+.4} s from asked");
        assert!((err - before).abs() < 0.02,
                "burst {k} after the restart landed {err:+.4} s from asked, {before:+.4} before it");
    }
}
