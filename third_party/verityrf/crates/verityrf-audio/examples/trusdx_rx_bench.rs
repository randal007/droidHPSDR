//! The (tr)uSDX receive path's CPU per stage, on synthetic bytes: the stream parser, the
//! bytes to levels, the resampler to the stream rate and the input's feed, each timed over the
//! same reads (32-byte pieces, as a USB serial chip delivers them).
//!
//!   cargo run --release -p verityrf-audio --example trusdx_rx_bench --no-default-features [-- SECS]

use std::time::Instant;

use verityrf_audio::input::Input;
use verityrf_audio::trusdx::{level, rx_resampler, Parser, RX_RATE};

fn main() {
    let secs: f64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(20.0);
    let n = (secs * RX_RATE as f64) as usize;
    let mut bytes = b"US".to_vec();
    let mut seed = 1u64;
    for i in 0..n {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let noise = ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 8.0;
        let v = 0x80 as f64 + 20.0 * (i as f64 * 0.7).sin() + noise;
        let b = v.round().clamp(0.0, 255.0) as u8;
        bytes.push(if b == b';' { b':' } else { b });
    }
    let input = Input::link();
    let mut parser = Parser::new();
    let mut res = rx_resampler();
    let (mut t_parse, mut t_level, mut t_res, mut t_feed) = (0.0, 0.0, 0.0, 0.0);
    let (mut audio, mut replies) = (Vec::new(), Vec::new());
    let mut out_n = 0usize;
    let all = Instant::now();
    for piece in bytes.chunks(32) {
        let t = Instant::now();
        audio.clear();
        parser.feed(piece, &mut audio, &mut replies);
        let t1 = Instant::now();
        let x: Vec<f64> = audio.iter().map(|&b| level(b) as f64).collect();
        let t2 = Instant::now();
        let y: Vec<f32> = res.process(&x).into_iter().map(|v| v as f32).collect();
        let t3 = Instant::now();
        input.feed_at(&y, 0.0);
        let t4 = Instant::now();
        out_n += y.len();
        t_parse += (t1 - t).as_secs_f64();
        t_level += (t2 - t1).as_secs_f64();
        t_res += (t3 - t2).as_secs_f64();
        t_feed += (t4 - t3).as_secs_f64();
    }
    let total = all.elapsed().as_secs_f64();
    let pct = |t: f64| 100.0 * t / secs;
    println!("{secs} s of stream ({n} bytes, {out_n} samples out): {:.1}% of one core in all", pct(total));
    println!("  parse    {:6.2}%", pct(t_parse));
    println!("  levels   {:6.2}%", pct(t_level));
    println!("  resample {:6.2}%", pct(t_res));
    println!("  feed     {:6.2}%", pct(t_feed));
}
