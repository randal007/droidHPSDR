//! HF bursts from a transmitter keyed before its audio comes: for 0.2-0.4 s after the key the
//! other station hears that transmitter's own noise (broadband over the voice band, with lines
//! at 1 and 2 kHz and harmonics of 243.5 Hz), 6-9 dB over the receiver's noise and so over the
//! onset level, then the burst 12-14 dB over the noise with that noise under it, then 0.2 s of
//! the noise again before the key is released. The energy onset is the noise's, not the
//! burst's: the connect request, its retry and a link's control bursts are named within 0.15 s
//! of their end, and frames of each family are decoded.

use std::cell::{Cell, RefCell, RefMut};
use std::f64::consts::PI;

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::{Link, PreambleStream};
use verityrf_modem::name::Name;
use verityrf_modem::rx::FrameRx;
use verityrf_modem::tx;

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;
const SYM: usize = 2048;
/// The receiver's noise, RMS (-46.5 dBFS).
const NOISE: f64 = 0.0047;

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

struct Rng(u64);

impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        (-2.0 * self.uniform().ln()).sqrt() * (2.0 * PI * self.uniform()).cos()
    }
}

/// White noise of RMS `sd`.
fn noise(n: usize, sd: f64, rng: &mut Rng) -> Vec<f64> {
    (0..n).map(|_| sd * rng.gauss()).collect()
}

/// A keyed transmitter's noise of RMS `sd`, `n` samples: 80 random tones over 250-2250 Hz
/// (two thirds of the power), lines at 1000 and 2000 Hz and at 243.5, 487 and 730.5 Hz.
fn keyed_noise(n: usize, sd: f64, rng: &mut Rng) -> Vec<f64> {
    let mut comps: Vec<(f64, f64, f64)> = (0..80)
        .map(|_| (250.0 + 2000.0 * rng.uniform(), 1.0, 2.0 * PI * rng.uniform()))
        .collect();
    for f in [1000.0, 2000.0, 243.5, 487.0, 730.5] {
        comps.push((f, 4.0, 2.0 * PI * rng.uniform()));
    }
    let p: f64 = comps.iter().map(|c| c.1 * c.1 / 2.0).sum();
    let g = sd / p.sqrt();
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE;
            g * comps.iter().map(|&(f, a, ph)| a * (2.0 * PI * f * t + ph).sin()).sum::<f64>()
        })
        .collect()
}

/// The control burst `tones`, RMS 1.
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

/// dB to an amplitude ratio.
fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// `x` (RMS 1) as keyed after a lead: the receiver's noise throughout; `lead` s of keyed noise
/// `lead_db` over the noise, then `x` `sig_db` over the noise with the keyed noise 12 dB under
/// `x`, then 0.2 s of keyed noise 2 dB over the noise; `before` s of noise first, 2 s after.
/// (samples, x's start, x's end).
fn keyed(x: &[f64], before: f64, lead: f64, lead_db: f64, sig_db: f64, seed: u64) -> (Vec<f64>, usize, usize) {
    let mut rng = Rng(seed | 1);
    let (n0, nl, nt, n2) = ((before * RATE) as usize, (lead * RATE) as usize, (0.2 * RATE) as usize, (2.0 * RATE) as usize);
    let len = n0 + nl + x.len() + nt + n2;
    let mut out = noise(len, NOISE, &mut rng);
    let s = NOISE * amp(sig_db);
    let k = keyed_noise(nl + x.len() + nt, 1.0, &mut rng);
    for i in 0..nl + x.len() + nt {
        let lvl = if i < nl {
            NOISE * amp(lead_db)
        } else if i < nl + x.len() {
            s * amp(-12.0)
        } else {
            NOISE * amp(2.0)
        };
        out[n0 + i] += lvl * k[i];
    }
    for (o, v) in out[n0 + nl..].iter_mut().zip(x) {
        *o += s * v;
    }
    (out, n0 + nl, n0 + nl + x.len())
}

fn hearing(bw: u32, we_call: bool) -> Hearing {
    let s = LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call, others: Vec::new() };
    let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.weak_links = false;
    h.use_mode(bw, true);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    h
}

/// The control burst `name` keyed after a `lead` s lead: (what was heard, s after the burst's
/// end it was known).
fn hear_control(bw: u32, name: &str, we_call: bool, lead: f64, lead_db: f64, seed: u64) -> (String, f64) {
    let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let nm: Name = name.parse().unwrap();
    let (x, _, end) = keyed(&burst(&lk.message(&nm).unwrap()), 2.0, lead, lead_db, 13.0, seed);
    let len = x.len() as f64 / RATE;
    let mut h = hearing(bw, we_call);
    let sim = Sim::new(x.iter().map(|&v| v as f32).collect());
    sim.advance_to(0.2);
    let req = HearRequest { since: Some(0), until: len - 0.5, frames: false, ..Default::default() };
    let got = h.hear(&sim, &req, &|| false);
    let late = sim.now() - end as f64 / RATE;
    let what = match got {
        Some(Heard::Control { name, .. }) => name.to_string(),
        Some(Heard::Frame { .. }) => "frame".into(),
        None => "nothing".into(),
    };
    (what, late)
}

/// Named as itself (a request also as its retry) within 0.15 s of its end.
fn check_control(bw: u32, name: &str, we_call: bool) {
    let names: &[&str] = if name == "request" { &["request", "caller f0 m26"] } else { &[name] };
    let mut got = Vec::new();
    for (k, &(lead, lead_db)) in [(0.2, 9.0), (0.3, 7.0), (0.4, 8.0)].iter().enumerate() {
        let (what, late) = hear_control(bw, name, we_call, lead, lead_db, 0x5eed + k as u64);
        got.push((lead, what.clone(), (late * 1000.0).round() / 1000.0));
        assert!(names.contains(&what.as_str()) && late <= 0.15, "{bw} Hz {name}: (lead s, heard, s after its end) {got:?}");
    }
}

#[test]
fn request_after_keyed_noise() {
    check_control(2300, "request", false);
    check_control(2300, "caller f0 m26", false);
    check_control(500, "request", false);
}

#[test]
fn link_bursts_after_keyed_noise() {
    check_control(2300, "caller f1 m55", false);
    check_control(2300, "caller f0 m49", false);
    check_control(2300, "response", true);
    check_control(500, "listener f1 m14", true);
}

/// A frame at level `l` keyed `gap` s after the end of this station's answer, with a `lead` s
/// lead: decoded, (CRC good, its start found, s).
fn hear_frame(bw: u32, l: usize, lead: f64, seed: u64) -> (bool, f64) {
    let frx = FrameRx::new(bw, 8, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut st = PreambleStream::with_state(0x2468ac ^ seed as u32);
    let p = frx.tables.level(l);
    let body: Vec<u8> = (0..p.k / 8 - 2).map(|i| ((i * 7 + l) & 0xff) as u8).collect();
    let f = tx::render_frame(&body, None, p, frx.tables, &mut st, RATE as usize, tx::AMP).unwrap();
    let rms = (f.iter().map(|v| v * v).sum::<f64>() / f.len() as f64).sqrt();
    let f: Vec<f64> = f.iter().map(|v| v / rms).collect();
    // this station's answer (digital zeros while it transmits), the other's key 0.2 s after
    // its end
    let (gap, answer) = (0.2, 0.5);
    let (mut x, start, _) = keyed(&f, 1.5 + answer + gap, lead, 8.0, 13.0, seed);
    let (a0, a1) = ((1.5 * RATE) as usize, ((1.5 + answer) * RATE) as usize);
    x[a0..a1].iter_mut().for_each(|v| *v = 0.0);
    let len = x.len() as f64 / RATE;
    let mut h = hearing(bw, false);
    let sim = Sim::new(x.iter().map(|&v| v as f32).collect());
    sim.core.borrow_mut().mark_own(a0 as i64, a1 as i64);
    sim.advance_to(a1 as f64 / RATE);
    let after = a1 as i64;
    let req = HearRequest { since: Some(after), until: len - 0.5, after: Some(after), frames: true,
                            levels: vec![l as i32], state: Some(ListenerState::Data), ..Default::default() };
    match h.hear(&sim, &req, &|| false) {
        Some(Heard::Frame { frame: Some(fr), b0, .. }) => (fr.crc_ok && fr.level == l as i32, (b0 - start as i64) as f64 / RATE),
        _ => (false, f64::NAN),
    }
}

#[test]
fn frames_after_keyed_noise() {
    let mut got = Vec::new();
    // FSK, PSK, OFDM
    for (k, &l) in [3usize, 4, 7, 10, 14].iter().enumerate() {
        for (j, lead) in [0.2, 0.35].into_iter().enumerate() {
            let (ok, at) = hear_frame(2300, l, lead, 0x77 + (2 * k + j) as u64);
            got.push((l, lead, ok, (at * 1000.0).round() / 1000.0));
        }
    }
    assert!(got.iter().all(|g| g.2), "(level, lead s, decoded, start found - start s) {got:?}");
}
