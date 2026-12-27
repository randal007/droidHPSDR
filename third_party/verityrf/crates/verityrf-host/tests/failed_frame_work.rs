//! The receive work of an HF 2300 frame whose levels hold PSK and OFDM ones (after a failed
//! frame the receive machine expects any level from its bottom to one over its own): an OFDM
//! burst (cyclic guard correlation over `OFDM_GUARD_CORR`) is tried at OFDM levels only, a PSK
//! burst still at PSK levels. A failed top-level OFDM frame is tried at no PSK level and its
//! window falls behind its input by a bounded time; an OFDM L10 frame when L9 was commanded is
//! decoded at L10 with no L9 try; a PSK L9 frame when L10 was commanded is decoded at L9.
use std::cell::{Cell, RefCell, RefMut};
use std::f64::consts::PI;
use std::time::Instant;

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::{Link, PreambleStream};
use verityrf_modem::rx::FrameRx;
use verityrf_modem::tx;

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;
/// The receiver's noise, RMS (white over the whole 24 kHz).
const NOISE: f64 = 0.01;
/// Seconds a failed top-level frame's window may fall behind its input (release build): its
/// tries without PSK take 0.2-0.35 s on a loaded machine, with the PSK L9 try 0.35-0.55 s.
const FAILED_WORK: f64 = 0.45;

/// The stream in real time while the hearing works, its idle waits skipped: the input in is
/// what arrived by now (wall time worked plus the waits).
struct Sim {
    core: RefCell<InputCore>,
    all: Vec<f32>,
    t0: Instant,
    skip: Cell<f64>,
}

impl Sim {
    fn feed(&self) {
        let now = self.now();
        let mut c = self.core.borrow_mut();
        loop {
            let n = c.n as usize;
            if n + BLOCK > self.all.len() || (n + BLOCK) as f64 / RATE > now {
                break;
            }
            c.push_block(&self.all[n..n + BLOCK], (n + BLOCK) as f64 / RATE);
        }
    }
}

impl Ear for Sim {
    type Core<'a> = RefMut<'a, InputCore>;
    fn core(&self) -> Self::Core<'_> {
        self.feed();
        self.core.borrow_mut()
    }
    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64() + self.skip.get()
    }
    fn wait(&self, n: i64, timeout: f64) -> bool {
        self.feed();
        if self.core.borrow().n >= n {
            return true;
        }
        let need = ((n + B - 1).div_euclid(B) * B) as f64 / RATE;
        let now = self.now();
        self.skip.set(self.skip.get() + (need - now).clamp(0.0, timeout));
        self.feed();
        self.core.borrow().n >= n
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

/// 3 s of noise, a `level` frame `over` dB over the noise's whole power, 2 s of noise.
fn input(level: usize, over: f64, seed: u64) -> Vec<f32> {
    let frx = FrameRx::new(2300, 8, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let p = frx.tables.level(level);
    let body: Vec<u8> = (0..p.k / 8 - 2).map(|i| ((i * 29 + level) & 0xff) as u8).collect();
    let mut st = PreambleStream::with_state(0x1357 + seed as u32);
    let f = tx::render_frame(&body, None, p, frx.tables, &mut st, RATE as usize, tx::AMP).unwrap();
    let rms = (f.iter().map(|v| v * v).sum::<f64>() / f.len() as f64).sqrt();
    let g = NOISE * 10f64.powf(over / 20.0) / rms;
    let mut nz = Noise(0x9e37_79b9_7f4a_7c15 ^ seed);
    let mut x: Vec<f64> = (0..(3.0 * RATE) as usize).map(|_| NOISE * nz.gauss()).collect();
    x.extend(f.iter().map(|v| g * v + NOISE * nz.gauss()));
    x.extend((0..(2.0 * RATE) as usize).map(|_| NOISE * nz.gauss()));
    x.iter().map(|&v| v as f32).collect()
}

/// The frame heard in `all` with `levels` expected (`prefer` commanded): (level, CRC good)
/// of the frame handed out, the levels tried, how far the window that heard it fell behind its
/// input (`Hearing::take_behind`), seconds.
fn hear(all: Vec<f32>, levels: Vec<i32>, prefer: i32) -> (Option<(i32, bool)>, Vec<i32>, f64) {
    let s = LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw: 2300, we_call: false, others: Vec::new() };
    let lk = Link::new("N1CALL", "N0CALL", 2300, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.use_mode(2300, true);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    let end = all.len() as f64 / RATE;
    let sim = Sim { core: RefCell::new(InputCore::link()), all, t0: Instant::now(), skip: Cell::new(2.5) };
    sim.feed();
    while sim.now() < end - 0.5 {
        let req = HearRequest { since: Some((sim.now() * RATE) as i64 - 4800), until: sim.now() + 0.5, frames: true,
                                levels: levels.clone(), prefer: Some(prefer), state: Some(ListenerState::Data),
                                ..Default::default() };
        let got = h.hear(&sim, &req, &|| false);
        let behind = h.take_behind().unwrap_or(0) as f64 / RATE;
        if let Some(Heard::Frame { frame, tried, .. }) = got {
            return (frame.map(|f| (f.level, f.crc_ok)), tried, behind);
        }
    }
    panic!("no frame heard");
}

fn psk(l: i32) -> bool {
    (5..=9).contains(&l)
}

#[test]
fn failed_ofdm_frame_tries_no_psk_level() {
    // L16 under its S/N: fails; the levels of its length (OFDM L15/L16, PSK L8/L9) expected
    let (frame, tried, work) = hear(input(16, 3.0, 1), vec![8, 9, 15, 16], 16);
    eprintln!("L16 failed: {frame:?} tried {tried:?}, behind its input {work:.3} s");
    assert!(frame.is_some_and(|f| !f.1), "{frame:?}");
    assert!(!tried.is_empty() && !tried.iter().any(|&l| psk(l)), "{tried:?}");
    if !cfg!(debug_assertions) {
        assert!(work < FAILED_WORK, "{work:.3} s");
    }
}

#[test]
fn ofdm_frame_when_psk_commanded() {
    let (frame, tried, work) = hear(input(10, 10.0, 2), (5..=10).collect(), 9);
    eprintln!("L10 with L9 commanded: {frame:?} tried {tried:?} behind its input {work:.3} s");
    assert_eq!(frame, Some((10, true)));
    assert!(!tried.iter().any(|&l| psk(l)), "{tried:?}");
}

#[test]
fn psk_frame_when_ofdm_commanded() {
    let (frame, tried, work) = hear(input(9, 10.0, 3), (5..=11).collect(), 10);
    eprintln!("L9 with L10 commanded: {frame:?} tried {tried:?} behind its input {work:.3} s");
    assert_eq!(frame, Some((9, true)));
    assert!(tried.contains(&9), "{tried:?}");
}
