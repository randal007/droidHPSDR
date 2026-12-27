//! HF frames from a receiver whose AGC holds its signals near its own noise: after each of this
//! station's answers (digital zero while it transmits) the receiver's noise is loud (full gain,
//! no signal), the other station's frame starts ~0.48 s after the answer's end only a few dB
//! over it (the AGC turns the receiver down as it arrives), and the receiver is near-silent
//! after it (the AGC held down). The link's first frames come 10 dB over that noise, the later
//! ones 3.5-4 dB (OFDM, PSK at high levels) and 6.5-7 dB: every one is decoded where it must
//! start after the answer, the levels the receive machine expects given.

use std::cell::{Cell, RefCell, RefMut};
use std::f64::consts::PI;

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::{Link, PreambleStream};
use verityrf_modem::rx::FrameRx;
use verityrf_modem::tx;

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;

struct Sim {
    core: RefCell<InputCore>,
    all: Vec<f32>,
    t: Cell<f64>,
}

impl Sim {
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

struct Noise(u64);

impl Noise {
    fn gauss(&mut self) -> f64 {
        let mut u = || {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        (-2.0 * u().ln()).sqrt() * (2.0 * PI * u()).cos()
    }
}

/// This station's answer, s.
const ANSWER: f64 = 0.4;
/// The end of this station's answer to the frame's start, s.
const GAP: f64 = 0.48;
/// The frame's end to this station's next answer, s.
const TURN: f64 = 0.3;
/// The receiver's full-gain noise, RMS.
const IDLE: f64 = 0.01;

/// (level, dB over the full-gain noise) of each frame, in order.
const FRAMES: [(usize, f64); 12] = [(4, 10.0), (4, 10.0), (5, 7.0), (6, 7.0), (8, 4.0), (10, 4.0), (14, 3.5), (14, 3.5), (9, 4.0), (6, 6.5), (8, 4.0), (8, 4.0)];

/// The input and, per frame, (this station's answer's start, its end, the frame's start).
fn input() -> (Vec<f32>, Vec<(f64, f64, f64)>) {
    let frx = FrameRx::new(2300, 8, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut st = PreambleStream::with_state(0x2468ac);
    let mut nz = Noise(0x9e37_79b9_7f4a_7c15);
    // the receiver idle before the link: its full-gain noise
    let mut x: Vec<f64> = (0..(20.0 * RATE) as usize).map(|_| IDLE * nz.gauss()).collect();
    let mut spans = Vec::new();
    for (k, &(l, over)) in FRAMES.iter().enumerate() {
        let p = frx.tables.level(l);
        let body: Vec<u8> = (0..p.k / 8 - 2).map(|i| ((i * 13 + k) & 0xff) as u8).collect();
        let f = tx::render_frame(&body, None, p, frx.tables, &mut st, RATE as usize, tx::AMP).unwrap();
        let rms = (f.iter().map(|v| v * v).sum::<f64>() / f.len() as f64).sqrt();
        let g = IDLE * 10f64.powf(over / 20.0) / rms;
        let a0 = x.len() as f64 / RATE;
        x.extend(std::iter::repeat_n(0.0, (ANSWER * RATE) as usize));
        let a1 = x.len() as f64 / RATE;
        x.extend((0..(GAP * RATE) as usize).map(|_| IDLE * nz.gauss()));
        let f0 = x.len() as f64 / RATE;
        // under the signal the noise 25 dB under it; after it the AGC held down
        let under = IDLE * 10f64.powf((over - 25.0) / 20.0);
        x.extend(f.iter().map(|v| g * v + under * nz.gauss()));
        x.extend((0..(TURN * RATE) as usize).map(|_| 0.02 * IDLE * nz.gauss()));
        spans.push((a0, a1, f0));
    }
    x.extend(std::iter::repeat_n(0.0, (ANSWER * RATE) as usize));
    x.extend((0..(2.0 * RATE) as usize).map(|_| IDLE * nz.gauss()));
    (x.iter().map(|&v| v as f32).collect(), spans)
}

#[test]
fn frames_near_the_receivers_noise() {
    let (all, spans) = input();
    let s = LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw: 2300, we_call: false, others: Vec::new() };
    let lk = Link::new("N1CALL", "N0CALL", 2300, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.weak_links = false;
    h.use_mode(2300, true);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    let sim = Sim { core: RefCell::new(InputCore::link()), all, t: Cell::new(0.0) };
    for &(a0, a1, _) in &spans {
        sim.core.borrow_mut().mark_own((a0 * RATE) as i64, (a1 * RATE) as i64);
    }
    let mut got = Vec::new();
    for (k, &(_, a1, f0)) in spans.iter().enumerate() {
        let next = spans.get(k + 1).map_or(f0 + 6.0, |s| s.0);
        sim.advance_to(a1);
        let after = (a1 * RATE) as i64;
        let (l, _) = FRAMES[k];
        let mut heard = None;
        // the listener's windows: 0.5 s each, the answer's end only in the first
        let mut first = true;
        while heard.is_none() && sim.now() < next - 0.1 {
            let req = HearRequest { since: Some(after), until: sim.now() + 0.5, after: first.then_some(after), frames: true,
                                    levels: vec![(l as i32 - 1).max(1), l as i32], state: Some(ListenerState::Data),
                                    ..Default::default() };
            first = false;
            heard = h.hear(&sim, &req, &|| false);
        }
        let ok = matches!(&heard, Some(Heard::Frame { frame: Some(f), .. }) if f.crc_ok && f.level == l as i32);
        got.push((l, ok, heard.map(|h| match h {
            Heard::Frame { frame, b0, .. } => format!("frame {:?} at {:+.3} s", frame.map(|f| (f.level, f.crc_ok)),
                                                     b0 as f64 / RATE - f0),
            Heard::Control { name, .. } => format!("control {name}"),
        })));
        sim.advance_to(next);
    }
    assert!(got.iter().all(|g| g.1), "{got:?}");
}
