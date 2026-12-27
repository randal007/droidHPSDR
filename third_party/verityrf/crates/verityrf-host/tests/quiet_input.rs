//! Control bursts heard at any input level: the connect request, the connect response and a
//! link's control burst in white noise at a fixed S/N (signal RMS over noise RMS at the input)
//! are named the same with the input at -20, -40, -50 and -60 dBFS, on the link input's own
//! onset rule, also when the input starts in digital silence; noise alone at -100 dBFS (under
//! the link input's least onset level) gives no onset.

use std::cell::{Cell, RefCell, RefMut};
use std::f64::consts::PI;

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::Link;
use verityrf_modem::name::Name;

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;
const SYM: usize = 2048;

struct Sim {
    core: RefCell<InputCore>,
    all: Vec<f32>,
    t: Cell<f64>,
}

impl Sim {
    fn new(all: Vec<f32>) -> Sim {
        Sim { core: RefCell::new(InputCore::link()), all, t: Cell::new(0.0) }
    }
    fn feed(&self) {
        let mut c = self.core.borrow_mut();
        loop {
            let n = c.n as usize;
            if n + BLOCK > self.all.len() || (n + BLOCK) as f64 / RATE > self.t.get() {
                break;
            }
            c.push_block(&self.all[n..n + BLOCK], (n + BLOCK) as f64 / RATE);
        }
    }
    fn advance_to(&self, t: f64) {
        self.t.set(self.t.get().max(t));
        self.feed();
    }
}

impl Ear for Sim {
    type Core<'a> = RefMut<'a, InputCore>;
    fn core(&self) -> Self::Core<'_> {
        self.core.borrow_mut()
    }
    fn now(&self) -> f64 {
        self.t.get()
    }
    fn wait(&self, n: i64, timeout: f64) -> bool {
        if self.core.borrow().n >= n {
            return true;
        }
        let need = ((n + B - 1).div_euclid(B) * B) as f64 / RATE;
        self.t.set(if need <= self.t.get() + timeout { self.t.get().max(need) } else { self.t.get() + timeout });
        self.feed();
        self.core.borrow().n >= n
    }
    fn limits(&self) -> bool {
        false
    }
}

/// The control burst `tones` (sync included), RMS 1.
fn burst(tones: &[Vec<u16>]) -> Vec<f64> {
    let mut out = Vec::with_capacity(tones.len() * SYM);
    for sym in tones {
        for n in 0..SYM {
            let s: f64 = sym.iter().map(|&k| (2.0 * PI * k as f64 * n as f64 / SYM as f64).sin()).sum();
            out.push(s / sym.len() as f64);
        }
    }
    let r = (out.iter().map(|v| v * v).sum::<f64>() / out.len() as f64).sqrt();
    out.iter().map(|v| v / r).collect()
}

/// Gaussian noise of standard deviation `sd` (xorshift + Box-Muller, fixed seed).
fn noise(n: usize, sd: f64, seed: u64) -> Vec<f64> {
    let mut s = seed | 1;
    let mut u = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (0..n).map(|_| sd * (-2.0 * u().ln()).sqrt() * (2.0 * PI * u()).cos()).collect()
}

fn hearing(bw: u32, we_call: bool) -> Hearing {
    let s = LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call, others: Vec::new() };
    let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.weak_links = false;
    h.use_mode(bw, false);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    h
}

/// The input: `silence` s of digital zeros, then noise, with the burst `name` at signal RMS
/// `level_db` dBFS and S/N `snr_db` 2 s into the noise; (input, burst start).
fn input(bw: u32, name: &str, level_db: f64, snr_db: f64, silence: f64) -> (Vec<f32>, usize) {
    let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let nm: Name = name.parse().unwrap();
    let sig = 10f64.powf(level_db / 20.0);
    let x0 = burst(&lk.message(&nm).unwrap());
    let quiet = (silence * RATE) as usize;
    let lead = quiet + 2 * 48000;
    let len = lead + x0.len() + 3 * 48000;
    let mut x = vec![0.0; len];
    let w = noise(len - quiet, sig / 10f64.powf(snr_db / 20.0), 0x9e37_79b9);
    x[quiet..].copy_from_slice(&w);
    for (v, s) in x[lead..].iter_mut().zip(&x0) {
        *v += sig * s;
    }
    (x.iter().map(|&v| v as f32).collect(), lead)
}

/// What a hearing names in `input` (name and score rounded to 0.01).
fn hear(bw: u32, we_call: bool, all: Vec<f32>) -> Option<(String, i64)> {
    let len = all.len() as f64 / RATE;
    let mut h = hearing(bw, we_call);
    let sim = Sim::new(all);
    sim.advance_to(0.2);
    let req = HearRequest { since: Some(0), until: len - 1.0, frames: false, ..Default::default() };
    match h.hear(&sim, &req, &|| false) {
        Some(Heard::Control { name, score, .. }) => Some((name.to_string(), (score * 100.0).round() as i64)),
        _ => None,
    }
}

const LEVELS: [f64; 4] = [-20.0, -40.0, -50.0, -60.0];

/// The burst is heard the same at every level; at `snr_db` >= 10 it is named.
fn check(bw: u32, name: &str, we_call: bool, snr_db: f64, silence: f64) {
    let names: &[&str] = if name == "request" { &["request", "caller f0 m26"] } else { &[name] };
    let got: Vec<_> = LEVELS.iter().map(|&l| hear(bw, we_call, input(bw, name, l, snr_db, silence).0)).collect();
    assert!(got.iter().all(|g| g.as_ref().map(|g| &g.0) == got[0].as_ref().map(|g| &g.0)),
            "{bw} Hz {name} at {snr_db} dB: by level {LEVELS:?}: {got:?}");
    if snr_db >= 10.0 {
        assert!(got.iter().all(|g| g.as_ref().is_some_and(|g| names.contains(&g.0.as_str()))),
                "{bw} Hz {name} at {snr_db} dB: by level {LEVELS:?}: {got:?}");
    }
}

#[test]
fn request_heard_at_any_level() {
    for bw in [500, 2300, 2750] {
        for snr in [15.0, 5.0] {
            check(bw, "request", false, snr, 0.0);
        }
    }
}

#[test]
fn link_bursts_heard_at_any_level() {
    for bw in [500, 2300] {
        for snr in [15.0, 5.0] {
            check(bw, "response", true, snr, 0.0);
            check(bw, "listener f1 m14", true, snr, 0.0);
        }
    }
}

#[test]
fn request_heard_at_any_level_after_digital_silence() {
    for bw in [500, 2300] {
        check(bw, "request", false, 15.0, 1.5);
    }
}

#[test]
fn burst_onset_at_any_level() {
    // the onset is where the burst starts, at every level
    for l in LEVELS {
        let (all, start) = input(2300, "request", l, 15.0, 0.0);
        let mut c = InputCore::link();
        for b in all.chunks(BLOCK) {
            c.push_block(b, 0.0);
        }
        let o = c.onset(48000).expect("no onset");
        assert!((o - start as i64).abs() < 2 * B, "{l} dBFS: onset {o} vs {}", start);
    }
}

#[test]
fn no_onset_under_the_least_level() {
    let mut c = InputCore::link();
    for b in noise(5 * 48000, 1e-5, 7).chunks(BLOCK) {
        let v: Vec<f32> = b.iter().map(|&v| v as f32).collect();
        c.push_block(&v, 0.0);
    }
    assert_eq!(c.onset(0), None);
}
