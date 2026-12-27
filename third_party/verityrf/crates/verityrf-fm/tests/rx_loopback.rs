//! The receiver on the transmitter's own audio: connect requests, data frames of every level
//! (one and two per transmission), control frames, with silence and noise around them.

use verityrf_fm::codec::seal;
use verityrf_fm::control::{call_hash, Codebook};
use verityrf_fm::frame::ConnectFrame;
use verityrf_fm::level::{Bandwidth, Record};
use verityrf_fm::modulator::Modulator;
use verityrf_fm::rx::receiver::{Event, Receiver, Side};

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

fn run(rx: &mut Receiver, audio: &[f64], noise: f64, seed: u64) -> Vec<Event> {
    let mut g = Lcg(seed);
    let x: Vec<f64> = audio.iter().map(|&v| v + noise * g.gauss()).collect();
    let mut ev = Vec::new();
    for c in x.chunks(960) {
        ev.extend(rx.feed(c));
    }
    ev
}

fn padded(x: Vec<f64>) -> Vec<f64> {
    let mut v = vec![0.0; 24_000];
    v.extend(x);
    v.extend(vec![0.0; 48_000]);
    v
}

#[test]
fn connect_request() {
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        let f = ConnectFrame::connect("N0CALL", "N1CALL-2", "", "", true, bw == Bandwidth::Wide).to_bytes().unwrap();
        let mut g = Lcg(7);
        let x = Modulator::new(bw).transmission(Record::CONNECT, 0, &[&f], 21, -5.0, &mut |n| g.next() % n);
        let mut rx = Receiver::new(bw, 0, &[Record::CONNECT], 1);
        let ev = run(&mut rx, &padded(x), 0.003, 1);
        let tx: Vec<_> = ev.iter().filter_map(|e| if let Event::Tx(t) = e { Some(t) } else { None }).collect();
        assert_eq!(tx.len(), 1, "{bw:?}");
        assert!(tx[0].complete);
        assert_eq!(tx[0].frames[0].bytes, f);
        let p = ConnectFrame::parse(&tx[0].frames[0].bytes).unwrap();
        assert_eq!(p.target, "N1CALL-2");
    }
}

#[test]
fn data_levels() {
    let key = call_hash("N1CALL");
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for l in 1..=bw.levels() {
            let r = Record::data(l);
            let p = bw.params(r);
            for n in [1usize, 2] {
                let frames: Vec<Vec<u8>> = (0..n)
                    .map(|i| seal((0..p.frame_bytes() - 2).map(|j| (j * 31 + i * 7 + l) as u8).collect()))
                    .collect();
                let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
                let mut g = Lcg(l as u64);
                let x = Modulator::new(bw).transmission(r, key, &refs, 25, -5.0, &mut |m| g.next() % m);
                let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], n);
                let ev = run(&mut rx, &padded(x), 0.0005, l as u64);
                let tx: Vec<_> = ev.iter().filter_map(|e| if let Event::Tx(t) = e { Some(t) } else { None }).collect();
                assert_eq!(tx.len(), 1, "{bw:?} L{l} x{n}");
                assert!(tx[0].complete, "{bw:?} L{l} x{n}: {:?}",
                        tx[0].frames.iter().map(|f| (f.ok, f.coherence, f.esn0_db)).collect::<Vec<_>>());
                for (f, want) in tx[0].frames.iter().zip(&frames) {
                    assert_eq!(&f.bytes, want);
                }
            }
        }
    }
}

#[test]
fn control_frames() {
    let cb = Codebook::for_link("N0CALL", "N1CALL");
    let mut x = Vec::new();
    for (code, lead) in [(14u32, 28usize), (1, 10), (12, 4), (23, 28)] {
        x.extend(vec![0.0; 9_000]);
        x.extend(cb.audio(code, lead, -5.0));
    }
    let mut rx = Receiver::new(Bandwidth::Narrow, cb.key_down, &[], 1);
    rx.set_ctrl(Side::Source, Some(cb.clone()), &(1..=24).collect::<Vec<_>>());
    let ev = run(&mut rx, &padded(x), 0.003, 3);
    let got: Vec<(u32, u8)> = ev
        .iter()
        .filter_map(|e| if let Event::Ctrl(c) = e { Some((c.det.code, c.det.lead_row)) } else { None })
        .collect();
    assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), [14, 1, 12, 23]);
    assert_eq!(got[0].1, 1);
    assert_eq!(got[1].1, 19);
}

/// DPSK and QAM records on one noisy channel read the same S/N (within 1.5 dB).
#[test]
fn snr_scale_across_records() {
    let key = call_hash("N1CALL");
    for (bw, dpsk, qam) in [(Bandwidth::Narrow, [3, 4], [5, 9]), (Bandwidth::Wide, [3, 5], [6, 11])] {
        let snr = |l: usize| {
            let r = Record::data(l);
            let p = bw.params(r);
            let f = seal((0..p.frame_bytes() - 2).map(|j| (j * 31 + l) as u8).collect());
            let mut g = Lcg(l as u64 + 3);
            let x = Modulator::new(bw).transmission(r, key, &[&f], 25, -5.0, &mut |m| g.next() % m);
            let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], 1);
            let ev = run(&mut rx, &padded(x), 0.012, l as u64);
            let f = ev.iter().find_map(|e| if let Event::Tx(t) = e { t.frames.first().cloned() } else { None }).unwrap();
            assert!(f.ok, "{bw:?} L{l}");
            f.snr_db
        };
        let d: Vec<f64> = dpsk.iter().map(|&l| snr(l)).collect();
        let mean = d.iter().sum::<f64>() / d.len() as f64;
        for l in qam {
            let s = snr(l);
            assert!((s - mean).abs() < 1.5, "{bw:?} L{l}: {s:.1} dB against DPSK {d:?}");
        }
    }
}

/// Feed time per level (run with --ignored --nocapture).
#[test]
#[ignore]
fn feed_time() {
    let key = call_hash("N1CALL");
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for l in [1, bw.levels()] {
            let r = Record::data(l);
            let p = bw.params(r);
            let f = seal((0..p.frame_bytes() - 2).map(|j| (j * 31) as u8).collect());
            let mut g = Lcg(l as u64);
            let x = Modulator::new(bw).transmission(r, key, &[&f], 25, -5.0, &mut |m| g.next() % m);
            let audio = padded(x);
            let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], 1);
            let t = std::time::Instant::now();
            let mut worst = 0.0f64;
            for c in audio.chunks(480) {
                let t1 = std::time::Instant::now();
                rx.feed(c);
                worst = worst.max(t1.elapsed().as_secs_f64());
            }
            eprintln!("{bw:?} L{l}: {:.2} s for {:.1} s of audio, worst block {:.3} s",
                      t.elapsed().as_secs_f64(), audio.len() as f64 / 48_000.0, worst);
        }
    }
}

/// A one-frame transmission followed by a receiver's squelch tail (a burst of noise well over
/// the signal as the carrier drops) is reported at once, never held a frame's length for a
/// second frame that is not there.
#[test]
fn squelch_tail_after_one_frame() {
    let key = call_hash("N1CALL");
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for l in 1..=bw.levels() {
            let r = Record::data(l);
            let p = bw.params(r);
            for seed in 0..4u64 {
                let f = seal((0..p.frame_bytes() - 2).map(|j| (j * 13 + l) as u8).collect());
                let mut g = Lcg(seed * 31 + l as u64);
                let x = Modulator::new(bw).transmission(r, key, &[&f], 25, -5.0, &mut |m| g.next() % m);
                let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
                let mut audio = vec![0.0; 24_000];
                audio.extend(&x);
                let end = audio.len();
                // 0.3 s of noise 9 dB over the signal, then the closed squelch's silence
                audio.extend((0..14_400).map(|_| 2.8 * rms * g.gauss()));
                audio.extend(vec![0.0; 6 * 48_000]);
                let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], 1);
                let mut at = None;
                let mut fed = 0usize;
                let mut z = Lcg(seed + 99);
                for c in audio.chunks(480) {
                    let c: Vec<f64> = c.iter().map(|&v| v + 0.0005 * z.gauss()).collect();
                    for e in rx.feed(&c) {
                        if let Event::Tx(t) = e {
                            assert!(t.complete && t.frames[0].bytes == f, "{bw:?} L{l} seed {seed}");
                            at.get_or_insert(fed + c.len());
                        }
                    }
                    fed += c.len();
                }
                let late = (at.expect("heard") as f64 - end as f64) / 48_000.0;
                assert!(late < 0.5, "{bw:?} L{l} seed {seed}: reported {late:.2} s after its end");
            }
        }
    }
}

/// Two frames where one is expected: the second is still taken (its first symbols' pilots
/// tell it from noise).
#[test]
fn unexpected_second_frame() {
    let key = call_hash("N1CALL");
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for l in 1..=bw.levels() {
            let r = Record::data(l);
            let p = bw.params(r);
            let frames: Vec<Vec<u8>> =
                (0..2).map(|i| seal((0..p.frame_bytes() - 2).map(|j| (j * 31 + i * 7 + l) as u8).collect())).collect();
            let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
            let mut g = Lcg(l as u64 + 5);
            let x = Modulator::new(bw).transmission(r, key, &refs, 25, -5.0, &mut |m| g.next() % m);
            let mut rx = Receiver::new(bw, key, &[r, Record::START, Record::SHORT], 1);
            let ev = run(&mut rx, &padded(x), 0.0005, l as u64);
            let tx: Vec<_> = ev.iter().filter_map(|e| if let Event::Tx(t) = e { Some(t) } else { None }).collect();
            assert_eq!(tx.len(), 1, "{bw:?} L{l}");
            assert_eq!(tx[0].frames.len(), 2, "{bw:?} L{l}");
            assert!(tx[0].frames.iter().zip(&frames).all(|(f, w)| f.ok && &f.bytes == w), "{bw:?} L{l}");
        }
    }
}

/// The 2027 tables: every record round trip on them, and a receiver on the earlier tables
/// decodes none of their data frames; the 2027 control codebook is heard only by its own set.
#[test]
fn table_set_2027() {
    use vara_dsp::table_set::TableSet;
    let key = call_hash("N1CALL");
    for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
        for l in [1, bw.levels() / 2, bw.levels()] {
            let r = Record::data(l);
            let p = bw.params(r);
            let frame = seal((0..p.frame_bytes() - 2).map(|j| (j * 13 + l) as u8).collect());
            let mut g = Lcg(l as u64);
            let x = padded(Modulator::with_set(bw, TableSet::Y2027).transmission(r, key, &[&frame], 25, -5.0, &mut |m| g.next() % m));
            for (set, ok) in [(TableSet::Y2027, true), (TableSet::Pre2027, false)] {
                let mut rx = Receiver::with_set(bw, key, &[r, Record::START, Record::SHORT], 1, set);
                let ev = run(&mut rx, &x, 0.0005, l as u64);
                let good = ev.iter().any(|e| matches!(e, Event::Tx(t) if t.frames.iter().any(|f| f.ok && f.bytes == frame)));
                assert_eq!(good, ok, "{bw:?} L{l}, 2027 frame heard on {set}");
            }
        }
    }
    let cb = Codebook::for_link_in("N0CALL", "N1CALL", TableSet::Y2027);
    assert_ne!(cb, Codebook::for_link("N0CALL", "N1CALL"));
    let mut x = vec![0.0; 9_000];
    x.extend(cb.audio(14, 28, -5.0));
    for (book, n) in [(cb.clone(), 1), (Codebook::for_link("N0CALL", "N1CALL"), 0)] {
        let mut rx = Receiver::with_set(Bandwidth::Narrow, cb.key_down, &[], 1, TableSet::Y2027);
        rx.set_ctrl(Side::Source, Some(book), &(1..=24).collect::<Vec<_>>());
        let ev = run(&mut rx, &padded(x.clone()), 0.003, 3);
        assert_eq!(ev.iter().filter(|e| matches!(e, Event::Ctrl(c) if c.det.code == 14)).count(), n);
    }
}
