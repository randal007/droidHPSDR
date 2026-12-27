//! Control bursts heard off frequency: the connect request, the connect response and a link's
//! control bursts, each sent with a constant frequency offset (every tone moved by the same
//! number of Hz, phase continuous across symbols), are named with their reading accepted at
//! offsets up to ±100 Hz in each mode, and in noise with their S/N reading as near frequency.

use std::cell::{Cell, RefCell, RefMut};
use std::f64::consts::PI;

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{reading_accepted, Ear, Hearing};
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

/// The control burst `tones` (sync included) with every tone `df` Hz up, the phase running
/// on across symbols, at amplitude `amp`.
fn shifted_burst(tones: &[Vec<u16>], df: f64, amp: f64, t0: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(tones.len() * SYM);
    for (i, sym) in tones.iter().enumerate() {
        for n in 0..SYM {
            let t = (t0 + i * SYM + n) as f64 / RATE;
            let mut s = 0.0;
            for &k in sym {
                s += (2.0 * PI * k as f64 * n as f64 / SYM as f64 + 2.0 * PI * df * t).sin();
            }
            out.push(amp * s / sym.len() as f64);
        }
    }
    out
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

fn hearing(caller: &str, listener: &str, bw: u32, we_call: bool) -> Hearing {
    let s = LinkSetup { caller: caller.into(), listener: listener.into(), bw, we_call, others: Vec::new() };
    let lk = Link::new(caller, listener, bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.weak_links = false;
    h.use_mode(bw, false);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    h
}

/// What one hearing names in the burst `name` sent at `df` Hz (noise `sd` under a 0.3 burst):
/// (name, score, reading).
fn hear_one(bw: u32, name: &str, we_call: bool, df: f64, sd: f64) -> Option<(HeardName, f64, Option<(f64, usize)>)> {
    let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let nm: Name = name.parse().unwrap();
    let tones = lk.message(&nm).unwrap();
    let lead = 24000;
    let mut x = vec![0.0; lead];
    x.extend(shifted_burst(&tones, df, 0.3, lead));
    x.extend(vec![0.0; 3 * 48000]);
    if sd > 0.0 {
        let w = noise(x.len(), sd, 0x9e37_79b9);
        for (v, w) in x.iter_mut().zip(w) {
            *v += w;
        }
    }
    let all: Vec<f32> = x.iter().map(|&v| v as f32).collect();
    let len = all.len() as f64 / RATE;
    let mut h = hearing("N1CALL", "N0CALL", bw, we_call);
    let sim = Sim::new(all);
    sim.advance_to(0.2);
    let req = HearRequest { since: Some(0), until: len - 1.0, frames: false, ..Default::default() };
    match h.hear(&sim, &req, &|| false) {
        Some(Heard::Control { name, score, reading, .. }) => Some((name, score, reading)),
        _ => None,
    }
}

const OFFSETS: [f64; 13] = [0.0, 10.0, -10.0, 30.0, -30.0, 45.0, -45.0, 60.0, -60.0, 85.0, -85.0, 100.0, -100.0];

fn check(bw: u32, name: &str, we_call: bool, sd: f64) {
    // a request is named by its whole tones or by its last 32 (a retry's)
    let names: &[&str] = if name == "request" { &["request", "caller f0 m26"] } else { &[name] };
    let mut bad = Vec::new();
    let mut readings = Vec::new();
    for df in OFFSETS {
        match hear_one(bw, name, we_call, df, sd) {
            Some((n, _, r)) if names.contains(&n.to_string().as_str()) && reading_accepted(&n, r) => readings.push((df, r.map(|r| r.0))),
            other => bad.push((df, other)),
        }
    }
    assert!(bad.is_empty(), "{bw} Hz {name}: not named at {bad:?}");
    if sd == 0.0 {
        return;
    }
    // in noise the reading off frequency is the reading near it
    let mean = |far: bool| {
        let v: Vec<f64> = readings.iter().filter(|(df, _)| (df.abs() > 20.0) == far).map(|(_, r)| r.unwrap()).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    let (near, far) = (mean(false), mean(true));
    assert!((far - near).abs() < 2.5, "{bw} Hz {name}: reading {far:.1} dB off frequency, {near:.1} near it {readings:?}");
}

#[test]
fn request_named_off_frequency() {
    for bw in [500, 2300, 2750] {
        check(bw, "request", false, 0.0);
    }
}

#[test]
fn request_named_off_frequency_in_noise() {
    for bw in [500, 2300, 2750] {
        check(bw, "request", false, 0.12);
    }
}

#[test]
fn response_named_off_frequency() {
    for bw in [500, 2300, 2750] {
        check(bw, "response", true, 0.12);
    }
}

#[test]
fn link_bursts_named_off_frequency() {
    for bw in [500, 2300, 2750] {
        for name in ["listener f1 m14", "listener f2 m3 s1", "listener f0 m49"] {
            check(bw, name, true, 0.12);
        }
    }
}





