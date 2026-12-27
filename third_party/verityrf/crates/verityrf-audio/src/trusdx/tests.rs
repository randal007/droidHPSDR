use super::sim::{Radio, SimConfig};
use super::*;
use crate::output::{Edge, Output};
use crate::ptt::Guarded;

#[test]
fn replies_come_apart_from_samples() {
    let mut p = Parser::new();
    let (mut a, mut r) = (Vec::new(), Vec::new());
    p.feed(b"UA2;US\x80\x81", &mut a, &mut r);
    assert_eq!(a, vec![0x80, 0x81]);
    assert_eq!(r, vec!["UA2"]);
    assert!(p.in_audio());
    p.feed(b"\x82;ID020;E;FA00007074000;US\x83", &mut a, &mut r);
    assert_eq!(a, vec![0x80, 0x81, 0x82, 0x83]);
    assert_eq!(r, vec!["UA2", "ID020", "E", "FA00007074000"]);
    assert_eq!(p.errors, 1);
    // a piece split anywhere
    let mut p = Parser::new();
    let (mut a2, mut r2) = (Vec::new(), Vec::new());
    for b in b"MD2;U" .iter().chain(b"S\x90\x91;FA0001;") {
        p.feed(&[*b], &mut a2, &mut r2);
    }
    assert_eq!(a2, vec![0x90, 0x91]);
    assert_eq!(r2, vec!["MD2", "FA0001"]);
    assert_eq!(describe_replies(&["ID020".into(), "FA00007074000".into(), "MD2".into()]).unwrap(),
               "ID 020, VFO A 7.074000 MHz, mode USB");
}

#[test]
fn a_stream_joined_part_way_is_samples() {
    let mut p = Parser::new();
    let (mut a, mut r) = (Vec::new(), Vec::new());
    p.feed(&[0xc0; 70], &mut a, &mut r);
    assert_eq!(a.len(), 70);
    assert!(p.in_audio() && r.is_empty());
    p.feed(b";E;", &mut a, &mut r);
    assert_eq!((r.len(), p.errors), (1, 1));
}

#[test]
fn sample_bytes() {
    assert_eq!(byte(0.0), SILENCE);
    assert_eq!(level(SILENCE), 0.0);
    assert_eq!(byte(2.0), 0xff);
    assert_eq!(byte(-2.0), 0x00);
    for i in 0..=255u8 {
        let v = level(i);
        assert!((-1.0..1.0).contains(&v));
        let b = byte(v);
        assert_ne!(b, b';');
        if i != b';' {
            assert_eq!(b, i);
        }
    }
}

fn tone(rate: u32, f: f64, n: usize, amp: f64) -> Vec<f64> {
    (0..n).map(|i| amp * (2.0 * std::f64::consts::PI * f * i as f64 / rate as f64).sin()).collect()
}

/// Error of `y` against the tone (at `rate`), dB below it, away from the ends.
fn error_db(y: &[f64], rate: u32, f: f64, amp: f64) -> f64 {
    let ideal = tone(rate, f, y.len(), amp);
    let skip = rate as usize / 10;
    let (mut e, mut s) = (0.0, 0.0);
    for i in skip..y.len() - skip {
        e += (y[i] - ideal[i]).powi(2);
        s += ideal[i].powi(2);
    }
    10.0 * (s / e).log10()
}

#[test]
fn resampling_through_the_radio_rates() {
    // receive: 7825 -> 48000 flat to 3.2 kHz (VARA HF 2750 ends at 2.95, FM narrow at 3.16);
    // transmit: 48000 -> 11520 flat to 4 kHz
    for &(rin, rout, fs) in &[(RX_RATE, RATE, &[300.0, 1500.0, 2950.0, 3200.0][..]),
                              (RATE, TX_RATE, &[300.0, 1500.0, 3000.0, 4000.0][..])] {
        for &f in fs {
            let x = tone(rin, f, rin as usize, 0.5);
            let mut r = if rin == RX_RATE { rx_resampler() } else { Resampler::new(rin, rout) };
            let mut y = Vec::new();
            for c in x.chunks(331) {
                y.extend(r.process(c));
            }
            y.extend(r.flush());
            let db = error_db(&y, rout, f, 0.5);
            assert!(db > 45.0, "{rin}->{rout} {f} Hz: {db:.1} dB");
        }
    }
    // 8-bit quantisation of a tone at half scale, through the receive path: ~ 8-bit's 50 dB
    let x: Vec<f64> = tone(RX_RATE, 1500.0, RX_RATE as usize, 0.5).iter().map(|&v| level(byte(v as f32)) as f64).collect();
    let mut r = rx_resampler();
    let mut y = r.process(&x);
    y.extend(r.flush());
    let db = error_db(&y, RATE, 1500.0, 0.5);
    assert!(db > 40.0 && db < 55.0, "8-bit tone {db:.1} dB");
}

struct Bench {
    radio: Radio,
    input: Arc<Input>,
    dev: Trusdx,
}

fn bench(cfg: SimConfig) -> Bench {
    bench_with(cfg, Options::default())
}

fn bench_with(cfg: SimConfig, opts: Options) -> Bench {
    let radio = Radio::new(cfg);
    let (rd, wr) = radio.wires();
    let input = Arc::new(Input::link());
    let dev = Trusdx::with_wires("sim", rd, wr, opts, input.clone()).unwrap();
    Bench { radio, input, dev }
}

#[test]
fn receive_timing_and_restart() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let b = bench(SimConfig { rx_ppm: 150.0, ..SimConfig::default() });
    assert!(b.input.wait(RATE as i64 / 2, 2.0), "no input");
    // a tone burst on the air, its start's wall time against the input's clock
    thread::sleep(Duration::from_millis(300));
    let n0 = b.input.n();
    let t_air = now();
    b.radio.hear(&tone(RX_RATE, 1000.0, RX_RATE as usize / 4, 0.5).iter().map(|&v| v as f32).collect::<Vec<_>>());
    thread::sleep(Duration::from_millis(500));
    let on = b.input.onset(n0).expect("burst heard");
    let err = b.input.time_of(on) - t_air;
    // the radio steps 2 ms; the burst starts within one step of t_air
    assert!(err > -0.002 && err < 0.006, "onset off by {err:.4} s");
    // the input keeps the wall clock's pace
    let (n1, t1) = (b.input.n(), now());
    thread::sleep(Duration::from_millis(1000));
    let rate = (b.input.n() - n1) as f64 / (now() - t1);
    assert!((rate / RATE as f64 - 1.0).abs() < 0.02, "input rate {rate}");
    // a stream that stops is asked for again; the input is filled with silence meanwhile
    let before = b.radio.commands().iter().filter(|c| *c == "UA2").count();
    b.dev.command("UA0;", 0.05).unwrap();
    let n2 = b.input.n();
    thread::sleep(Duration::from_secs_f64(RESTART + 0.6));
    assert!(b.dev.restarts() >= 1);
    assert_eq!(b.radio.commands().iter().filter(|c| *c == "UA2").count(), before + 1);
    let filled = (b.input.n() - n2) as f64 / RATE as f64;
    assert!(filled > RESTART, "input grew {filled:.2} s");
}

#[test]
fn query_replies_while_streaming() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let b = bench(SimConfig::default());
    thread::sleep(Duration::from_millis(100));
    let r = b.dev.command("ID;FA;MD;", 0.1).unwrap();
    assert_eq!(r, vec!["ID020", "FA00007074000", "MD2"]);
    // and from a closed port's worth of wires
    let radio = Radio::new(SimConfig::default());
    let (mut rd, mut wr) = radio.wires();
    let r = query_wires(rd.as_mut(), wr.as_mut(), 0.5).unwrap();
    assert_eq!(describe_replies(&r).unwrap(), "ID 020, VFO A 7.074000 MHz, mode USB");
    assert_eq!(r.last().map(|x| &x[..2]), Some("IF"));
    key_wires(wr.as_mut(), 0.1).unwrap();
    thread::sleep(Duration::from_millis(30));
    assert_eq!(&radio.commands()[radio.commands().len() - 3..], &["UA0", "TX0", "RX"]);
    assert!(!radio.keyed());
    let played = radio.played();
    assert!((played.len() as i64 - TX_RATE as i64 / 10).abs() < 20, "{} samples", played.len());
}

/// A burst through the output on the radio: the CAT sequence, where the sound lands, and
/// the edges.
#[test]
fn keying_sequence_and_transmit_timing() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let b = bench(SimConfig::default());
    thread::sleep(Duration::from_millis(200));
    assert_eq!(b.radio.commands(), vec!["RX", "UA2"]);
    let out = Output::new(b.dev.shared.clone(), Some(Box::new(b.dev.ptt(0.05, 0.02))));
    let burst: Vec<f32> = tone(RATE, 1500.0, RATE as usize / 2, 0.5).iter().map(|&v| v as f32).collect();
    let mut edges = Vec::new();
    let t_ref = now();
    let (s, e) = out.play(burst.clone(), Some(t_ref), 0.3, |ed| edges.push((ed, now())));
    assert_eq!(e - s, burst.len() as i64);
    assert_eq!(out.late(), 0);
    thread::sleep(Duration::from_millis(100));
    let cmds = b.radio.commands();
    assert_eq!(cmds, vec!["RX", "UA2", "UA0", "TX0", "RX", "UA2"], "{cmds:?}");
    assert!(!b.radio.keyed());
    let played = b.radio.played();
    let first = played.iter().find(|p| p.1.abs() > 0.05).expect("sound played").0;
    let last = played.iter().rev().find(|p| p.1.abs() > 0.05).unwrap().0;
    // sound on the air where the output put it (the line's byte time and the 1 ms
    // resampler edge), the whole burst played
    let want = out.on_air(s);
    assert!((first - want).abs() < 0.004, "first sound {:.4} s off", first - want);
    assert!(((last - first) - 0.5).abs() < 0.003, "played {:.4} s", last - first);
    assert!((want - (t_ref + 0.3)).abs() < 0.002, "on air {:.4}", want - t_ref);
    // the key was down before the sound and the last sound left before the unkey
    let n_before = played.iter().take_while(|p| p.0 < first).count();
    assert!(n_before as f64 / TX_RATE as f64 > 0.04, "keyed {} samples ahead", n_before);
    let after_last = played.iter().filter(|p| p.0 > last).count();
    assert!((after_last as f64) < 0.06 * TX_RATE as f64, "{after_last} samples after the sound");
    assert_eq!(edges.iter().map(|x| x.0).collect::<Vec<_>>(), vec![Edge::On, Edge::Off]);
    assert!((edges[0].1 - want).abs() < 0.01);
    // a second burst at once: keyed again
    b.radio.clear_played();
    out.play(burst[..4800].to_vec(), None, 0.0, |_| {});
    thread::sleep(Duration::from_millis(100));
    assert_eq!(b.radio.commands().len(), 10);
    assert!(b.radio.played().iter().any(|p| p.1.abs() > 0.05));
    // close: unkeyed, stream stopped
    b.dev.close();
    thread::sleep(Duration::from_millis(30));
    assert_eq!(&b.radio.commands()[10..], &["RX", "UA0"]);
}

#[test]
fn max_ptt_releases_the_radio() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let b = bench(SimConfig::default());
    thread::sleep(Duration::from_millis(100));
    let g = Guarded::new(Box::new(b.dev.ptt(0.05, 0.02)), 1.0, None);
    let out = Output::new(b.dev.shared.clone(), Some(Box::new(g)));
    let burst = vec![0.3f32; 3 * RATE as usize];
    let t0 = now();
    let o = std::thread::spawn(move || {
        out.play(burst, None, 0.0, |_| {});
        out
    });
    while !b.radio.keyed() && now() - t0 < 3.0 {
        thread::sleep(Duration::from_millis(5));
    }
    let tk = now();
    assert!(b.radio.keyed(), "not keyed");
    while b.radio.keyed() && now() - tk < 5.0 {
        thread::sleep(Duration::from_millis(5));
    }
    // released no sooner than the limit after the burst began, while the 3 s burst is still
    // playing
    let held = now() - tk;
    assert!(!b.radio.keyed(), "still keyed after {held:.2} s");
    assert!(now() - t0 > 1.0, "released {:.2} s after the burst began", now() - t0);
    assert!(!o.is_finished(), "released after {held:.2} s, at the burst's end");
    let out = o.join().unwrap();
    // nothing keys it again until the next burst; the stream is back
    assert!(!b.radio.keyed());
    assert_eq!(b.radio.commands().iter().filter(|c| *c == "TX0").count(), 1);
    drop(out);
}

#[test]
fn a_lost_port_stops_the_input() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let b = bench(SimConfig::default());
    assert!(b.input.wait(4800, 2.0));
    b.radio.unplug();
    let t = now();
    while b.input.alive() && now() - t < 1.0 {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!b.input.alive());
}


/// A tone from one station's output through both simulated radios into the other's input:
/// the 8-bit paths' noise and nothing else (no gaps, slips or clipping).
#[test]
fn a_tone_through_two_radios() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (ra, rb) = Radio::pair(SimConfig::default());
    let ia = Arc::new(Input::link());
    let ib = Arc::new(Input::link());
    let (r1, w1) = ra.wires();
    let (r2, w2) = rb.wires();
    let da = Trusdx::with_wires("a", r1, w1, Options::default(), ia.clone()).unwrap();
    let _db = Trusdx::with_wires("b", r2, w2, Options::default(), ib.clone()).unwrap();
    thread::sleep(Duration::from_millis(500));
    let out = Output::new(da.shared.clone(), Some(Box::new(da.ptt(0.05, 0.02))));
    let n0 = ib.n();
    let f = 1500.0;
    let burst: Vec<f32> = tone(RATE, f, 2 * RATE as usize, 0.19).iter().map(|&v| v as f32).collect();
    out.play(burst, None, 0.0, |_| {});
    thread::sleep(Duration::from_millis(300));
    let on = ib.onset(n0).unwrap();
    let x: Vec<f64> = ib.audio(on + 4800, on + 4800 + RATE as i64).iter().map(|&v| v as f64).collect();
    // least squares sine at f
    let (mut cc, mut ss, mut cs, mut xc, mut xs) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE as f64;
        let (c, s_) = (ph.cos(), ph.sin());
        cc += c * c;
        ss += s_ * s_;
        cs += c * s_;
        xc += v * c;
        xs += v * s_;
    }
    let det = cc * ss - cs * cs;
    let a = (xc * ss - xs * cs) / det;
    let bb = (xs * cc - xc * cs) / det;
    let (mut e, mut p) = (0.0, 0.0);
    let mut worst = (0usize, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let ph = 2.0 * std::f64::consts::PI * f * i as f64 / RATE as f64;
        let m = a * ph.cos() + bb * ph.sin();
        e += (v - m).powi(2);
        p += m * m;
        if (v - m).abs() > worst.1 {
            worst = (i, (v - m).abs());
        }
    }
    let (amp, snr) = ((a * a + bb * bb).sqrt(), 10.0 * (p / e).log10());
    assert!((amp / 0.19 - 1.0).abs() < 0.03, "amplitude {amp:.4}");
    assert!(snr > 30.0, "S/N {snr:.1} dB");
    assert!(worst.1 < 0.02, "worst error {worst:?}");
}


/// Firmware that gives no reply to `ID;`: the radio known by its other answers, at once (the
/// `IF` reply ends the query), on a serial port by itself and through the open device.
#[test]
fn a_radio_silent_to_id_is_known_by_its_other_answers() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = SimConfig { answers_id: false, ..SimConfig::default() };
    let radio = Radio::new(cfg.clone());
    let (mut rd, mut wr) = radio.wires();
    let t = now();
    let r = query_wires(rd.as_mut(), wr.as_mut(), QUERY_WAIT).unwrap();
    assert!(now() - t < 0.4, "query took {:.2} s", now() - t);
    assert_eq!(describe_query("p", &r).unwrap(), "p: the (tr)uSDX answered: VFO A 7.074000 MHz, mode USB (no reply to ID;)");
    // IF alone
    assert_eq!(describe_replies(&["IF00014074000     +00000000002000000".into()]).unwrap(),
               "frequency 14.074000 MHz (IF) (no reply to ID;)");
    assert!(describe_query("p", &[]).unwrap_err().to_string().contains("no answer"));
    // the open device asked while it streams, through its PTT's check
    let b = bench(cfg);
    assert!(b.input.wait(RATE as i64 / 4, 2.0));
    let mut p = b.dev.ptt(0.05, 0.02);
    let t = now();
    let m = p.check().unwrap();
    assert!(now() - t < 0.4, "check took {:.2} s", now() - t);
    assert!(m.starts_with("sim: the (tr)uSDX answered: VFO A 7.074000 MHz, mode USB (no reply to ID;)"), "{m}");
    assert!(!b.radio.keyed());
    assert!(b.input.wait(b.input.n() + RATE as i64 / 10, 1.0), "the stream goes on");
}

/// Frequency of the tone in `x` (at RATE) from its first and last upward zero crossings.
fn tone_hz(x: &[f32]) -> f64 {
    let ups: Vec<f64> = x.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, w)| i as f64 + (-w[0] / (w[1] - w[0])) as f64).collect();
    (ups.len() - 1) as f64 / ((ups[ups.len() - 1] - ups[0]) / RATE as f64)
}

/// A radio sampling 3000 ppm slow: the rate is measured, the resampler follows it, and a tone
/// on the air comes into the input at its own frequency.
#[test]
fn receive_follows_the_radios_real_rate() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = SimConfig { rx_ppm: -3000.0, ..SimConfig::default() };
    let real = cfg.rx_rate();
    let b = bench_with(cfg, Options { rate_slew: 0.01, ..Options::default() });
    assert!(b.input.wait(RATE as i64 / 2, 2.0), "no input");
    let t0 = now();
    while b.dev.measured_rate().is_none() && now() - t0 < 6.0 {
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_millis(500));
    let m = b.dev.measured_rate().expect("rate measured");
    assert!((m / real - 1.0).abs() < 500e-6, "measured {m:.2}, real {real:.2}");
    // a reader starved for a while (the port's buffer overflowing meanwhile): the rate stays
    b.radio.starve(0.4, 1000);
    thread::sleep(Duration::from_millis(900));
    let m = b.dev.measured_rate().expect("rate measured");
    assert!((m / real - 1.0).abs() < 500e-6, "after a stall: measured {m:.2}, real {real:.2}");
    assert!((b.dev.applied_rate() / m - 1.0).abs() < 50e-6, "applied {:.2}", b.dev.applied_rate());
    // a 1000 Hz tone (in wall time) on the air
    let n0 = b.input.n();
    let x: Vec<f32> = (0..real as usize).map(|i| (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / real).sin()) as f32).collect();
    b.radio.hear(&x);
    thread::sleep(Duration::from_millis(1200));
    let on = b.input.onset(n0).expect("tone heard");
    let y = b.input.audio(on + 2400, on + 2400 + 38400);
    let f = tone_hz(&y);
    assert!((f - 1000.0).abs() < 0.5, "tone at {f:.2} Hz (uncorrected: {:.2})", 1000.0 * RX_RATE as f64 / real);
}

/// A line 8000 ppm slow: the transmit side measures it while keyed, and the next
/// transmission is resampled to it: its sound lasts as long as the output's and starts where
/// the output put it.
#[test]
fn transmit_follows_the_lines_real_rate() {
    let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = SimConfig { tx_ppm: -8000.0, ..SimConfig::default() };
    let line = cfg.line_rate();
    let b = bench(cfg);
    thread::sleep(Duration::from_millis(200));
    let out = Output::new(b.dev.shared.clone(), Some(Box::new(b.dev.ptt(0.05, 0.02))));
    let burst = |secs: f64| -> Vec<f32> { tone(RATE, 1500.0, (secs * RATE as f64) as usize, 0.5).iter().map(|&v| v as f32).collect() };
    let sound = |p: &[(f64, f32)]| -> (f64, f64) {
        (p.iter().find(|p| p.1.abs() > 0.05).expect("sound played").0, p.iter().rev().find(|p| p.1.abs() > 0.05).unwrap().0)
    };
    // nominal at first: the sound is stretched by the slow line
    let (_s, _) = out.play(burst(3.5), None, 0.0, |_| {});
    thread::sleep(Duration::from_millis(100));
    let (first, last) = sound(&b.radio.played());
    assert!((last - first) - 3.5 > 0.02, "played {:.4} s", last - first);
    let m = b.dev.measured_tx_rate().expect("line rate measured");
    assert!((m / line - 1.0).abs() < 300e-6, "measured {m:.1}, real {line:.1}");
    // then at the measured rate
    b.radio.clear_played();
    let (s, _) = out.play(burst(2.0), None, 0.1, |_| {});
    thread::sleep(Duration::from_millis(100));
    let (first, last) = sound(&b.radio.played());
    assert!(((last - first) - 2.0).abs() < 0.003, "played {:.4} s", last - first);
    let want = out.on_air(s);
    assert!((first - want).abs() < 0.004, "first sound {:.4} s off", first - want);
}
