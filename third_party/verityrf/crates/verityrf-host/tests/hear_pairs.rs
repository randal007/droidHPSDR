//! The hearing on a pair of frames at every FSK level of each mode: one transmission holding
//! one preamble and both frames' data (as `tx::frame_audio` renders a pair), on a simulated
//! stream with a low noise floor around it (3 s before it). Both frames must decode CRC-good: the second as the
//! heard frame, the first as the pair's first.

use std::cell::{Cell, RefCell, RefMut};

use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::{Link, PreambleStream};
use verityrf_modem::rx::Stage;
use verityrf_modem::tx;
use vara_dsp::tables::{Family, Tables};

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;

/// A stream that delivers `all` block by block as its clock passes them.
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
            let at = (n + BLOCK) as f64 / RATE;
            c.push_block(&self.all[n..n + BLOCK], at);
        }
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
        if need <= self.t.get() + timeout {
            self.t.set(self.t.get().max(need));
        } else {
            self.t.set(self.t.get() + timeout);
        }
        self.feed();
        self.core.borrow().n >= n
    }
    fn decoded(&self, stage: Stage) {
        self.t.set(self.t.get() + if stage == Stage::Cheap { 0.06 } else { 0.25 });
        self.feed();
    }
    fn limits(&self) -> bool {
        false
    }
}

#[test]
fn fsk_pairs_heard_whole() {
    let mut failed = Vec::new();
    for bw in [2300u32, 500, 2750] {
        let t = Tables::shared(&bw.to_string()).unwrap();
        for p in t.levels(None).iter().filter(|p| p.family == Family::Fsk) {
            let l = p.level;
            let body1: Vec<u8> = (0..p.k / 8 - 2).map(|i| (i * 7 + l) as u8).collect();
            let body2: Vec<u8> = (0..p.k / 8 - 2).map(|i| (i * 11 + 3) as u8).collect();
            let f1 = tx::frame_bytes(&body1, p).unwrap();
            let f2 = tx::frame_bytes(&body2, p).unwrap();
            let mut st = PreambleStream::with_state(0x2a5c31 + l as u32);
            let (a, _) = tx::frame_audio(&f1, p, t, &mut st, 48000, tx::AMP, false, Some(&f2)).unwrap();
            let mut all = vec![0f32; 144000];
            all.extend(a.iter().map(|&v| v as f32));
            all.extend(std::iter::repeat_n(0f32, 96000));
            // a noise floor 60 dB under the signal, 3 s of it first (the input's floor window)
            let mut seed = 0x1234_5678u32;
            for v in &mut all {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *v += (seed as f32 / u32::MAX as f32 - 0.5) * 2e-4;
            }
            let sim = Sim { core: RefCell::new(InputCore::link()), all, t: Cell::new(0.0) };
            let mut h = Hearing::default();
            h.use_mode(bw, false);
            let setup = LinkSetup { caller: "N1CALL".into(), listener: "N0CALL".into(), bw, we_call: false, others: Vec::new() };
            let lk = Link::new("N1CALL", "N0CALL", bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
            h.set_book(link_book(&lk, &setup));
            h.link = Some(lk);
            let req = HearRequest {
                since: Some(0),
                until: 6.0,
                frames: true,
                levels: vec![l as i32],
                prefer: Some(l as i32),
                pair: true,
                pair_wait: true,
                state: Some(ListenerState::Data),
                ..Default::default()
            };
            let got = h.hear(&sim, &req, &|| false);
            let ok = match &got {
                Some(Heard::Frame { frame: Some(second), pair: Some(PairHeard { first: Some(first), failed: false }), .. }) => {
                    first.crc_ok && first.data == f1 && second.crc_ok && second.data == f2
                }
                _ => false,
            };
            if !ok {
                failed.push(format!("{bw} L{l}: {got:?}"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
