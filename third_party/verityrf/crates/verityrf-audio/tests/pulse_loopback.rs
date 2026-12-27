//! Loopback on a PulseAudio null sink: the output writes into SINK, the input reads
//! SINK.monitor. Each burst asked for `gap` s after a wall time must be found on the input at
//! that time (both on the input's clock), with its real start reported, no underrun (the
//! burst's length on the input equals its length written), and PTT ON / OFF on the audio.
//! Runs only with VERITYRF_TEST_SINK=<null sink name> (the caller loads and unloads it).

#![cfg(all(feature = "pulse", target_os = "linux"))]

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{Edge, CHUNK, PTT_OFF_LAG, TLENGTH_MS};
use verityrf_audio::{now, pulse, Input, Output, RATE};

#[test]
fn null_sink_loopback() {
    let Ok(sink) = std::env::var("VERITYRF_TEST_SINK") else {
        eprintln!("VERITYRF_TEST_SINK not set: skipped");
        return;
    };
    let input = Arc::new(Input::new(0.02, 4.0));
    pulse::start_input(Some(&format!("{sink}.monitor")), input.clone()).unwrap();
    assert!(input.wait(RATE as i64, 3.0));
    let (sh, _h) = pulse::start_output(Some(&sink), TLENGTH_MS, CHUNK, Some(70), Some(input.clone()))
        .unwrap();
    // the monitor of the test's own sink is the input here
    let out = Output::new(sh, None).with_monitor(input.clone());
    let out = &*out;
    thread::sleep(Duration::from_millis(1500));
    let mut errs = Vec::new();
    for k in 0..14 {
        let n = (0.2 + 0.1 * k as f64) * RATE as f64;
        let audio: Vec<f32> = (0..n as usize)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / RATE as f32).sin())
            .collect();
        let len = audio.len() as i64;
        let t_ref = now();
        let gap = 0.1 + 0.02 * k as f64;
        let mut edges = Vec::new();
        let (s, e) = out.play(audio, Some(t_ref), gap, |ed| edges.push((ed, now())));
        assert_eq!(e - s, len);
        thread::sleep(Duration::from_millis(200));
        let since = input.sample_at(t_ref);
        let on = input.onset(since).expect("burst on the monitor");
        let landed = input.time_of(on);
        // its end: the first block after the onset back under the threshold
        let thr = input.threshold();
        let mut b = on + 480;
        let x = input.audio(on, on + len + 4800);
        let mut last = 0;
        for (i, v) in x.iter().enumerate() {
            if v.abs() as f64 > thr { last = i; }
        }
        b = b.max(on + last as i64 + 1);
        let err = landed - (t_ref + gap);
        let len_err = (b - on) - len;
        let ptt_on = edges[0].1 - out.on_air(s);
        let ptt_off = edges[1].1 - out.on_air(e);
        assert_eq!(edges[0].0, Edge::On);
        eprintln!("burst {k}: landed {:+.4} s from asked, length {:+} samples, PTT ON {:+.4} OFF {:+.4}",
                  err, len_err, ptt_on, ptt_off - PTT_OFF_LAG);
        assert!(len_err.abs() <= 30, "underrun or overrun: {len_err} samples");
        if k < 2 {
            // before the monitor's first measurements: `time_of` alone (the device queue)
            assert!(err.abs() < 0.025, "burst {k} asked vs landed {err}");
            continue;
        }
        errs.push(err);
        // (edge callbacks on a loaded host run a few ms late at worst)
        assert!(ptt_on.abs() < 0.01 && (ptt_off - PTT_OFF_LAG).abs() < 0.03,
                "PTT ON {ptt_on} OFF {ptt_off}");
    }
    let worst = errs.iter().fold(0f64, |a, b| a.max(b.abs()));
    eprintln!("worst asked-vs-landed {:.4} s, late {}, extra {:.4} s, glitches {:?}", worst,
              out.late(), out.extra(), out.glitches());
    assert!(out.glitches().is_empty());
    assert!(worst < 0.005, "asked vs landed {worst}");
    assert_eq!(out.late(), 0);
}
