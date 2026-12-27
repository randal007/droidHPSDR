//! Decode an FM recording (16-bit mono 48 kHz WAV): every connect request, data and broadcast
//! transmission, and the control frames of a link's codebook.
//!
//! usage: fm_hear WAV narrow|wide [LISTENER_CALL CALLER_CALL [pre2027|2027]]
//! With the two calls, data records are searched under the listener's key and control frames
//! of both sides are listened for. The last argument picks the table set (pre2027 by default).

use vara_dsp::table_set::TableSet;
use verityrf_fm::control::{call_hash, code, Codebook};
use verityrf_fm::frame::{parse_data, ConnectFrame};
use verityrf_fm::level::{Bandwidth, Record};
use verityrf_fm::rx::receiver::{Event, Receiver, Side};

fn read_wav(p: &str) -> Vec<f64> {
    let b = std::fs::read(p).expect("read wav");
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            let d = &b[i + 8..(i + 8 + n).min(b.len())];
            return d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0).collect();
        }
        i += 8 + n + (n & 1);
    }
    panic!("no data chunk");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let x = read_wav(&a[1]);
    let bw = Bandwidth::parse(&a[2]).expect("narrow|wide");
    let set = match a.get(5).map(String::as_str) {
        None | Some("pre2027") => TableSet::Pre2027,
        Some("2027") => TableSet::Y2027,
        Some(s) => panic!("table set {s}: pre2027 or 2027"),
    };
    let (key, cb) = match (a.get(3), a.get(4)) {
        (Some(l), Some(c)) => (call_hash(l), Some(Codebook::for_link_in(c, l, set))),
        _ => (0, None),
    };
    let mut recs: Vec<Record> = (0..17).filter_map(Record::new).filter(|r| r.data_level().is_none_or(|l| l <= bw.levels())).collect();
    recs.sort();
    let mut rx = Receiver::with_set(bw, key, &recs, 1, set);
    if let Some(cb) = &cb {
        let all: Vec<u32> = (1..=24).collect();
        rx.set_ctrl(Side::Source, Some(cb.clone()), &all);
    }
    let mut ev = Vec::new();
    for c in x.chunks(4800) {
        ev.extend(rx.feed(c));
    }
    ev.extend(rx.flush());
    for e in ev {
        match e {
            Event::Ctrl(c) => println!("{:9.3} ctrl {} (c{}) hits {} lead {}", c.t_end48() as f64 / 48000.0,
                                       code::name(c.det.code), c.det.code, c.det.hits, c.det.lead_row),
            Event::Tx(t) => {
                for f in &t.frames {
                    let what = if t.record == Record::CONNECT {
                        ConnectFrame::parse(&f.bytes).map(|r| format!("{} -> {}", r.source, r.target)).unwrap_or_default()
                    } else {
                        parse_data(t.record, &f.bytes, false).map(|d| format!("{} bytes hint {} last {}", d.data.len(), d.control.hint, d.control.last)).unwrap_or_else(|| f.bytes.iter().take(24).map(|b| format!("{b:02x}")).collect::<String>() + &format!(" .. len {}", f.bytes.len()))
                    };
                    let edges = f.edges.map(|(h, t)| format!(" edges {:.0}/{:.0} ms", h * 1e3, t * 1e3)).unwrap_or_default();
                    println!("{:9.3} rec{} ok {} coh {:.2} snr {:.1}{edges} {}", f.t_end48() as f64 / 48000.0, t.record, f.ok, f.coherence, f.snr_db, what);
                }
            }
            Event::Frame(_) => {}
        }
    }
}
