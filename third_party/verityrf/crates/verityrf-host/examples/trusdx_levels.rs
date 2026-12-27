//! Which VARA HF and VARA FM narrow levels decode through a (tr)uSDX's 8-bit audio, at what
//! S/N: each level's frame from this modem's transmitter, through the paths below, decoded by
//! its receiver; per path the lowest S/N (2500 Hz noise bandwidth, 3 dB steps) at which both of
//! two noise seeds decode, and whether it decodes with no noise at all.
//!
//! Paths: `ideal` (48 kHz float, noise added); `rx-20` / `rx-30` (the receiving radio: the
//! air resampled to 7825 S/s, noise added, scaled so that signal and noise sit at -20 / -30
//! dBFS RMS, quantised to 8 bits, resampled to 48 kHz); `tx` (the transmission through the
//! radio's input: resampled to 11520 S/s and quantised to 8 bits at `modem.amp`'s peak, 0.19,
//! then as `ideal`); `tx+rx-20` (both, at the default peak); `tx.9+rx-20` (both, peak 0.9).
//!
//! `quiet` instead: `ideal` against the receiving radio at -40, -45 and -50 dBFS.
//!
//! Run: `cargo run --release -p verityrf-host --example trusdx_levels [hf|fm] [BW...] [quiet]`.

use verityrf_audio::resample::Resampler;
use verityrf_audio::trusdx::{byte, level, rx_resampler, RX_RATE, TX_RATE};
use verityrf_modem::link::PreambleStream;
use verityrf_modem::rx::{top_level, FrameRx, Stage};
use verityrf_modem::tx;

const RATE: u32 = 48000;
const BW_REF: f64 = 2500.0;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn gauss(&mut self) -> f64 {
        let u1 = (self.next() as f64 + 1.0) / 2_147_483_649.0;
        let u2 = self.next() as f64 / 2_147_483_648.0;
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }
}

fn resample(x: &[f64], mut r: Resampler) -> Vec<f64> {
    let mut y = r.process(x);
    y.extend(r.flush());
    y
}

fn quantise(x: &[f64]) -> Vec<f64> {
    x.iter().map(|&v| level(byte(v as f32)) as f64).collect()
}

fn power(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64
}

/// Noise of `snr` dB below the signal (power `ps`) in 2500 Hz, at sample rate `rate`.
fn add_noise(x: &mut [f64], ps: f64, snr: Option<f64>, rate: u32, seed: u64) {
    let Some(snr) = snr else { return };
    let n2500 = ps / 10f64.powf(snr / 10.0);
    let sigma = (n2500 * (rate as f64 / 2.0) / BW_REF).sqrt();
    let mut g = Lcg(seed);
    for v in x.iter_mut() {
        *v += sigma * g.gauss();
    }
}

#[derive(Clone, Copy)]
enum Path {
    Ideal,
    Rx(f64),
    Tx(f64),
    TxRx(f64, f64),
}

impl Path {
    fn name(self) -> String {
        match self {
            Path::Ideal => "ideal".into(),
            Path::Rx(d) => format!("rx{d:.0}"),
            Path::Tx(p) if p < 0.5 => "tx".into(),
            Path::Tx(p) => format!("tx{p:.1}"),
            Path::TxRx(p, d) if p < 0.5 => format!("tx+rx{d:.0}"),
            Path::TxRx(p, d) => format!("tx{p:.1}+rx{d:.0}"),
        }
    }
}

/// The frame `a` (48 kHz, with silence either side) through `path` at `snr`, back at 48 kHz.
/// `on`: the frame's span, where the signal power is taken.
fn through(a: &[f64], on: (usize, usize), path: Path, snr: Option<f64>, seed: u64) -> Vec<f64> {
    let peak = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let (tx_peak, rx_db) = match path {
        Path::Ideal => (None, None),
        Path::Rx(d) => (None, Some(d)),
        Path::Tx(p) => (Some(p), None),
        Path::TxRx(p, d) => (Some(p), Some(d)),
    };
    // the transmitting side: 8 bits at 11520 S/s into the radio, the radio's own rate on air
    let (air, air_rate) = match tx_peak {
        Some(p) => {
            let x: Vec<f64> = a.iter().map(|v| v * p / peak).collect();
            (quantise(&resample(&x, Resampler::new(RATE, TX_RATE))), TX_RATE)
        }
        None => (a.to_vec(), RATE),
    };
    let scale = |n: usize, r: u32| n * r as usize / RATE as usize;
    match rx_db {
        None => {
            let mut x = if air_rate == RATE { air } else { resample(&air, Resampler::new(air_rate, RATE)) };
            x.resize(a.len(), 0.0);
            let ps = power(&x[on.0..on.1]);
            add_noise(&mut x, ps, snr, RATE, seed);
            x
        }
        Some(db) => {
            let mut x = resample(&air, Resampler::new(air_rate, RX_RATE));
            let (s0, s1) = (scale(on.0, RX_RATE), scale(on.1, RX_RATE).min(x.len()));
            let ps = power(&x[s0..s1]);
            add_noise(&mut x, ps, snr, RX_RATE, seed);
            let total = power(&x[s0..s1]);
            let g = 10f64.powf(db / 20.0) / total.sqrt();
            let q: Vec<f64> = quantise(&x.iter().map(|v| v * g).collect::<Vec<_>>());
            let mut y = resample(&q, rx_resampler());
            y.resize(a.len(), 0.0);
            y
        }
    }
}

fn hf(bws: &[u32], paths: &[Path]) {
    for &bw in bws {
        let mut frx = FrameRx::new(bw, 8, vara_dsp::table_set::TableSet::Pre2027).expect("tables");
        let tables = frx.tables;
        println!("VARA HF {bw}: lowest S/N (dB, 2500 Hz) where two seeds decode; '-' none up to 45 dB; * = fails with no noise");
        println!("{:>5} {}", "level", paths.iter().map(|p| format!("{:>12}", p.name())).collect::<String>());
        for l in 1..=top_level(bw) {
            let p = tables.level(l);
            let body: Vec<u8> = (0..p.k / 8 - 2).map(|i| ((i * 7 + l) & 0xff) as u8).collect();
            let mut st = PreambleStream::with_state(0x123456);
            let f = tx::render_frame(&body, None, p, tables, &mut st, RATE as usize, tx::AMP).expect("render");
            let pad = RATE as usize / 2;
            let mut a = vec![0.0; pad];
            a.extend_from_slice(&f);
            a.extend(std::iter::repeat_n(0.0, pad));
            let on = (pad, pad + f.len());
            let mut ok = |x: &[f64]| {
                let (r, _) = frx.decode(x, on.0, on.1, &[l], None, Stage::All, Some(3.0));
                r.is_some_and(|r| r.frame.crc_ok && r.frame.level == l)
            };
            let mut row = format!("{l:>5}");
            let mut start = -18.0;
            for &path in paths {
                let clean = ok(&through(&a, on, path, None, 1));
                let mut found = None;
                let mut snr = start;
                while snr <= 45.0 {
                    if (1..=2).all(|s| ok(&through(&a, on, path, Some(snr), s * 7919 + l as u64))) {
                        found = Some(snr);
                        break;
                    }
                    snr += 3.0;
                }
                if let (Path::Ideal, Some(s)) = (path, found) {
                    start = s - 3.0;
                }
                let cell = match found {
                    Some(s) => format!("{s:.0}"),
                    None => "-".into(),
                };
                row += &format!("{:>12}", format!("{cell}{}", if clean { "" } else { "*" }));
            }
            println!("{row}");
        }
        println!();
    }
}

fn fm(paths: &[Path]) {
    use verityrf_fm::codec::seal;
    use verityrf_fm::control::call_hash;
    use verityrf_fm::level::{Bandwidth, Record};
    use verityrf_fm::modulator::Modulator;
    use verityrf_fm::rx::receiver::{Event, Receiver};
    let bw = Bandwidth::Narrow;
    let key = call_hash("N1CALL");
    println!("VARA FM narrow: lowest S/N (dB, 2500 Hz) where two seeds decode; '-' none up to 45 dB; * = fails with no noise");
    println!("{:>5} {}", "level", paths.iter().map(|p| format!("{:>12}", p.name())).collect::<String>());
    for l in 1..=bw.levels() {
        let r = Record::data(l);
        let p = bw.params(r);
        let frame = seal((0..p.frame_bytes() - 2).map(|j| (j * 31 + l) as u8).collect());
        let mut g = Lcg(l as u64);
        let x = Modulator::new(bw).transmission(r, key, &[&frame], 25, -5.0, &mut |m| g.next() % m);
        let pad = RATE as usize / 2;
        let mut a = vec![0.0; pad];
        a.extend_from_slice(&x);
        a.extend(std::iter::repeat_n(0.0, RATE as usize));
        let on = (pad, pad + x.len());
        let ok = |y: &[f64]| {
            let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], 1);
            let mut ev = Vec::new();
            for c in y.chunks(960) {
                ev.extend(rx.feed(c));
            }
            ev.iter().any(|e| matches!(e, Event::Tx(t) if t.complete && t.frames.first().is_some_and(|f| f.bytes == frame)))
        };
        let mut row = format!("{l:>5}");
        let mut start = -6.0;
        for &path in paths {
            let clean = ok(&through(&a, on, path, None, 1));
            let mut found = None;
            let mut snr = start;
            while snr <= 45.0 {
                if (1..=2).all(|s| ok(&through(&a, on, path, Some(snr), s * 7919 + l as u64))) {
                    found = Some(snr);
                    break;
                }
                snr += 3.0;
            }
            if let (Path::Ideal, Some(s)) = (path, found) {
                start = s - 3.0;
            }
            let cell = match found {
                Some(s) => format!("{s:.0}"),
                None => "-".into(),
            };
            row += &format!("{:>12}", format!("{cell}{}", if clean { "" } else { "*" }));
        }
        println!("{row}");
    }
    println!();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quiet = args.iter().any(|a| a == "quiet");
    let paths: Vec<Path> = if quiet {
        vec![Path::Ideal, Path::Rx(-40.0), Path::Rx(-45.0), Path::Rx(-50.0)]
    } else {
        vec![Path::Ideal, Path::Rx(-20.0), Path::Rx(-30.0), Path::Tx(0.19), Path::TxRx(0.19, -20.0),
             Path::TxRx(0.9, -20.0)]
    };
    let what = args.first().map(String::as_str).unwrap_or("hf");
    if what == "fm" {
        fm(&paths);
        return;
    }
    let bws: Vec<u32> = args.iter().skip(1).filter_map(|a| a.parse().ok()).collect();
    hf(if bws.is_empty() { &[500, 2300, 2750] } else { &bws }, &paths);
}
