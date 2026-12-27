//! Control-burst acceptance: a burst the matcher names stands only with no more missed tone
//! slots than its family allows (f0 12 of 31, f1 2 of 15, f2 2 of 14).
//! Synthetic bursts, and `burst/` of the recorded test data (`$VERITYRF_TESTDATA`): a stretch of
//! recorded caller input replayed on a simulated stream; without it those cases are skipped.

use std::cell::{Cell, RefCell, RefMut};
use std::path::PathBuf;

use serde_json::Value;
use verityrf_audio::{InputCore, BLOCK};
use verityrf_host::hearing::{reading_accepted, Ear, Hearing};
use verityrf_host::iface::*;
use verityrf_host::modem_dsp::link_book;
use verityrf_modem::link::Link;
use verityrf_modem::name::Name;
use verityrf_modem::snr;
use verityrf_modem::tx::control_audio;

const RATE: f64 = 48000.0;
const B: i64 = BLOCK as i64;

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

/// `rel` in the recorded test data (`$VERITYRF_TESTDATA`); None, with a note, when absent.
fn testdata(rel: &str) -> Option<PathBuf> {
    let p = std::env::var_os("VERITYRF_TESTDATA").map(|d| PathBuf::from(d).join(rel));
    match p {
        Some(p) if p.exists() => Some(p),
        _ => {
            eprintln!("skipped: needs {rel} in the recorded test data (VERITYRF_TESTDATA)");
            None
        }
    }
}

fn hearing(caller: &str, listener: &str, bw: u32) -> Hearing {
    let s = LinkSetup { caller: caller.into(), listener: listener.into(), bw, we_call: true, others: Vec::new() };
    let lk = Link::new(caller, listener, bw, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let mut h = Hearing::default();
    h.weak_links = false;
    h.use_mode(bw, false);
    h.set_book(link_book(&lk, &s));
    h.link = Some(lk);
    h
}

/// The burst's tones with the codeword tone of the first `n` tone slots after the sync moved
/// to another candidate of its window.
fn spoil(tones: &[Vec<u16>], family: usize, cls: u8, n: usize) -> Vec<Vec<u16>> {
    let nd = snr::CTL_SYMBOLS[family] - 1;
    let first = tones.len() - nd;
    let mut out = tones.to_vec();
    let mut left = n;
    for (i, sym) in out[first..].iter_mut().enumerate() {
        for k in sym.iter_mut().take(snr::CTL_TONES[family]) {
            if left == 0 {
                return out;
            }
            let base = snr::tone_base(*k, cls, i + 2);
            *k = (base + (*k as i64 - base + 6) % 14) as u16;
            left -= 1;
        }
    }
    out
}

/// The missed tone slots of the burst `sent` read as the burst `tones`.
fn missed(sent: &[Vec<u16>], tones: &[Vec<u16>], family: usize, cls: u8) -> usize {
    let pad = 4096;
    let mut x = vec![0.0; pad];
    x.extend(control_audio(sent, 48000, 0.3));
    x.extend(vec![0.0; pad]);
    snr::control_reading_missed(&x, pad as i64, tones, family, cls, 0.0, Some(0), 48000).1
}

#[test]
fn limits_per_family() {
    for (fam, max) in [(0usize, 12usize), (1, 2), (2, 2)] {
        assert_eq!(snr::ctl_max_missed(fam), max);
    }
    let n = |s: &str| -> HeardName { s.parse().unwrap() };
    assert!(reading_accepted(&n("listener f2 m3 s1"), Some((-3.0, 2))));
    assert!(!reading_accepted(&n("listener f2 m3 s1"), Some((-21.3, 10))));
    assert!(!reading_accepted(&n("listener f1 m14"), Some((0.0, 3))));
    assert!(reading_accepted(&n("listener f0 m49"), Some((-5.5, 12))));
    assert!(!reading_accepted(&n("listener f0 m49"), Some((-5.5, 13))));
    assert!(reading_accepted(&n("listener f2 m3 s1"), None));
    assert!(reading_accepted(&n("request@N2CALL"), Some((-5.5, 31))));
}

#[test]
fn spoiled_qrt_counts_its_missed_slots() {
    let lk = Link::new("Q0CALL", "N0CALL", 2300, vara_dsp::table_set::TableSet::Pre2027).unwrap();
    let nm: Name = "listener f2 m3 s1".parse().unwrap();
    let tones = lk.message(&nm).unwrap();
    let cls = snr::control_class(&nm, 2300).unwrap();
    assert_eq!(missed(&tones, &tones, 2, cls), 0);
    assert!(reading_accepted(&HeardName::link(nm), Some((10.0, 0))));
    for n in [2, 3, 10] {
        let bad = spoil(&tones, 2, cls, n);
        let m = missed(&bad, &tones, 2, cls);
        assert_eq!(m, n, "{n} spoiled slots");
        assert_eq!(reading_accepted(&HeardName::link(nm), Some((10.0, m))), n <= 2);
    }
}

/// The listener's f0 m50 the caller's hearing named `listener f2 m3 s1` (10 missed tone slots)
/// and took as QRT: not heard as anything that ends the link.
#[test]
fn misnamed_qrt_not_heard() {
    let Some(p) = testdata("burst/qrt_misnamed.json.zz") else { return };
    let z = std::fs::read(&p).unwrap();
    let fx: Value = serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec_zlib(&z).unwrap()).unwrap();
    let hx = fx["pcm48"].as_str().unwrap();
    let zz: Vec<u8> = (0..hx.len()).step_by(2).map(|i| u8::from_str_radix(&hx[i..i + 2], 16).unwrap()).collect();
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&zz).unwrap();
    let mut all: Vec<f32> = raw.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    let len = all.len() as f64 / RATE;
    // silence after the stretch: the simulated stream never runs dry within a hearing's waits
    all.extend(std::iter::repeat_n(0.0, 20 * RATE as usize));
    let h = hearing(fx["caller"].as_str().unwrap(), fx["listener"].as_str().unwrap(),
                        fx["bw"].as_u64().unwrap() as u32);
    let sim = Sim::new(all);
    sim.advance_to(0.5);
    // the misnamed burst's reading, at the start it was named from
    let start = 5427394 - fx["start"].as_i64().unwrap();
    sim.advance_to(len);
    let (_, m) = h.control_reading(&sim, &"listener f2 m3 s1".parse().unwrap(), start).unwrap();
    assert!(m > snr::ctl_max_missed(2), "{m} missed");
    // heard afresh from the stretch's start
    let mut h = hearing(fx["caller"].as_str().unwrap(), fx["listener"].as_str().unwrap(),
                        fx["bw"].as_u64().unwrap() as u32);
    let sim = Sim::new(sim.all);
    sim.advance_to(0.5);
    let req = HearRequest { since: Some(0), until: len - 0.2, frames: false, ..Default::default() };
    let mut since = 0;
    let mut heard = Vec::new();
    for _ in 0..20 {
        if sim.now() >= len - 0.3 {
            break;
        }
        let r = HearRequest { since: Some(since), ..req.clone() };
        match h.hear(&sim, &r, &|| false) {
            Some(Heard::Control { name, end, reading, .. }) => {
                heard.push((name.clone(), reading));
                since = end;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(heard.iter().all(|(n, r)| !matches!(n.msg.msg(), Some(3 | 46)) && reading_accepted(n, *r)),
            "{heard:?}");
}
