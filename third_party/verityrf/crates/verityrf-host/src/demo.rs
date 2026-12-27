//! A stand-in status port that replays a scripted session, so the interface can be built and
//! shown without a modem or radio (`verityrf-gui --demo`, `verityrf --demo`). It serves what the
//! status port serves (the web interface, `/ws`, `/events`, a demo `/api` with the config kept
//! in memory) with the same JSON objects as `crate::status`: `hello`, `history`, `status` 4 times a second, `spectrum` 20 times a
//! second, `log` as lines pass, `activity` lines (made by the host's own `Activity` from the
//! script's lines and link notes), `constellation` after each frame heard and `light` for each
//! burst sent or heard; it answers `host` commands with `OK` and plays `tune`.
//!
//! The script runs in a 150 s cycle: registration and LISTEN ON, a CQ frame heard, an outgoing
//! 2300 Hz link (connect requests, handshake, data turns climbing the speed levels with S/N
//! reports, BUFFER draining, deliveries, a disconnect), a broadcast heard, then an incoming
//! 500 Hz link with received data, ended by the other station.
//!
//! `serve_fm` plays the same cycle as the FM host interface (narrow or wide) gives it: no BW
//! command, a KISS broadcast heard, an outgoing link with FM's levels and frame lengths,
//! `CONNECTED a b NARROW`, `CANCELPENDING` after each link, an incoming link, the spectrum to
//! 6 kHz.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde_json::{json, Value};
use verityrf_fm::level::{Bandwidth, Record};
use crate::activity::{Activity, Entry, LinkNote};
use crate::web::{Api, Clients, Feed, Web, WebOptions};

const CYCLE: f64 = 150.0;
const BINS: usize = 170;
const BINS_FM: usize = 256;
const HZ_PER_BIN: f64 = 48000.0 / 2048.0;
const ME: &str = "N0CALL";
const ME2: &str = "N0CALL-1";

/// A signal on the air the input hears.
#[derive(Clone, Copy)]
struct Burst {
    t0: f64,
    t1: f64,
    /// 0: FSK tones, else the OFDM/PSK width, Hz, centred on 1500 Hz.
    bw: f64,
    /// FM: the occupied band (lo, hi), Hz, used instead of `bw`.
    band: Option<(f64, f64)>,
    /// Strength over the noise, dB.
    snr: f64,
}

#[derive(Clone)]
enum Ev {
    Line(&'static str, String),
    Rx(Burst),
    Clip(f64),
    CallsSet(bool),
    /// A link runner's note for the activity log.
    Note(LinkNote),
    /// The listener is back at rest.
    Rest,
    /// An activity line as the clock makes it (kind, text).
    Act(&'static str, String),
    /// A frame received: its constellation (mode, level, S/N).
    Constel(u32, u32, f64),
    /// An FM frame received: its constellation (level, S/N).
    ConstelFm(u32, f64),
    /// A burst light: sent (else heard), light, seconds, red.
    Light(bool, &'static str, f64, bool),
}

/// The scripted events of one cycle, at seconds into the cycle.
fn script(rng: &mut StdRng, first: bool) -> Vec<(f64, Ev)> {
    let mut v: Vec<(f64, Ev)> = Vec::new();
    let line = |v: &mut Vec<(f64, Ev)>, t: f64, d: &'static str, s: &str| v.push((t, Ev::Line(d, s.to_string())));
    let tx = |v: &mut Vec<(f64, Ev)>, t: f64, l: &'static str, secs: f64| v.push((t, Ev::Light(true, l, secs, false)));
    let rx = |v: &mut Vec<(f64, Ev)>, t: f64, l: &'static str, secs: f64| v.push((t + secs, Ev::Light(false, l, 0.8, false)));
    if first {
        v.push((0.2, Ev::Act("warn", "WARNING: no application is connected (command port 8300 or the /host WebSocket)".into())));
        line(&mut v, 0.5, ">", &format!("MYCALL {ME} {ME2}"));
        line(&mut v, 0.5, "<", "OK");
        line(&mut v, 0.6, ">", "LISTEN ON");
        line(&mut v, 0.6, "<", "OK");
        line(&mut v, 0.7, ">", "BW2300");
        line(&mut v, 0.7, "<", "OK");
        line(&mut v, 5.5, "<", &format!("REGISTERED {ME}"));
        line(&mut v, 5.5, "<", "ENCRYPTION DISABLED");
        v.push((5.5, Ev::CallsSet(true)));
    }
    // a CQ frame heard
    v.push((8.0, Ev::Rx(Burst { t0: 8.0, t1: 9.6, bw: 0.0, band: None, snr: 14.0 })));
    line(&mut v, 8.2, "<", "BUSY ON");
    line(&mut v, 9.7, "<", "SN 9.4");
    line(&mut v, 9.7, "<", "CQFRAME N2CALL-2 500");
    rx(&mut v, 8.0, "DATA", 1.6);
    line(&mut v, 11.1, "<", "BUSY OFF");

    // outgoing 2300 Hz link
    let peer = "N1CALL";
    line(&mut v, 14.0, ">", &format!("CONNECT {ME} {peer}"));
    line(&mut v, 14.0, "<", "OK");
    for (k, t) in [14.3, 16.2].iter().enumerate() {
        v.push((*t, Ev::Note(LinkNote::Calling { peer: peer.into(), n: k as u32 + 1, of: 15 })));
        if k == 0 {
            line(&mut v, *t, "<", "PENDING");
        }
        line(&mut v, *t, "<", "PTT ON");
        tx(&mut v, *t, "ACK", 0.75);
        if k == 0 {
            line(&mut v, *t, "<", "BUSY ON");
        }
        line(&mut v, t + 0.75, "<", "PTT OFF");
    }
    v.push((17.4, Ev::Rx(Burst { t0: 17.4, t1: 18.1, bw: 0.0, band: None, snr: 16.0 })));
    rx(&mut v, 17.4, "ACK", 0.7);
    tx(&mut v, 18.5, "DATA", 1.1);
    line(&mut v, 18.5, "<", &format!("CONNECTED {ME} {peer} 2300"));
    line(&mut v, 18.5, "<", "UNENCRYPTED LINK");
    line(&mut v, 18.5, "<", "BITRATE (4)  175 bps TX");
    line(&mut v, 18.5, "<", "PTT ON");
    line(&mut v, 19.6, "<", "PTT OFF");
    let mut queued: i64 = 5200;
    line(&mut v, 18.9, "D>", &format!("{queued} 5b5341462d342e30"));
    line(&mut v, 18.9, "<", &format!("BUFFER {queued}"));
    let rates = [(4u32, 175u32), (5, 270), (6, 363), (8, 735), (10, 2011), (11, 2682), (12, 3219),
                 (13, 4025), (12, 3219), (13, 4025), (14, 4830), (14, 4830)];
    let mut t = 20.3;
    let mut snr: f64 = 11.0;
    for (i, (lv, bps)) in rates.iter().enumerate() {
        if t > 80.0 {
            break;
        }
        // this station's data frame
        let dur = 3.2 + rng.gen_range(0.0..0.6);
        let sent = ((*bps as f64) * dur / 8.0) as i64;
        line(&mut v, t, "<", &format!("BITRATE ({lv})  {bps} bps TX"));
        queued = (queued - sent).max(0);
        line(&mut v, t, "<", &format!("BUFFER {queued}"));
        line(&mut v, t, "<", "PTT ON");
        tx(&mut v, t, "DATA", dur);
        line(&mut v, t + dur, "<", "PTT OFF");
        t += dur + 0.3;
        // the other station's answer: an ack, or every third turn a data frame of its own
        snr = (snr + rng.gen_range(-2.5..3.2)).clamp(4.0, 24.0);
        if i % 3 == 2 {
            let d = 2.6;
            v.push((t, Ev::Rx(Burst { t0: t, t1: t + d, bw: 2300.0, band: None, snr: snr + 6.0 })));
            rx(&mut v, t, "DATA", d);
            if i == 5 {
                v.push((t + 1.0, Ev::Clip(t + 2.2)));
            }
            line(&mut v, t + d + 0.1, "<", &format!("SN {snr:.1}"));
            let rl = (*lv).min(12);
            line(&mut v, t + d + 0.1, "<", &format!("BITRATE ({rl})  {} bps RX",
                                                       crate::protocol::bps(2300, rl)));
            v.push((t + d + 0.1, Ev::Constel(2300, rl, snr)));
            let n = 380 + rng.gen_range(0..900);
            line(&mut v, t + d + 0.25, "D<", &format!("{n} 46432045 4d3333"));
            t += d + 0.35;
        } else {
            let d = 0.65;
            v.push((t, Ev::Rx(Burst { t0: t, t1: t + d, bw: 0.0, band: None, snr: snr + 4.0 })));
            rx(&mut v, t, if i % 3 == 1 { "BREAK" } else { "ACK" }, d);
            line(&mut v, t + d + 0.05, "<", &format!("SN {snr:.1}"));
            t += d + 0.3;
        }
        if queued == 0 && i > 6 {
            break;
        }
    }
    line(&mut v, t + 0.5, ">", "DISCONNECT");
    line(&mut v, t + 0.5, "<", "OK");
    line(&mut v, t + 0.7, "<", "PTT ON");
    tx(&mut v, t + 0.7, "QRT", 0.6);
    line(&mut v, t + 1.3, "<", "PTT OFF");
    v.push((t + 1.6, Ev::Rx(Burst { t0: t + 1.6, t1: t + 2.2, bw: 0.0, band: None, snr: snr + 4.0 })));
    line(&mut v, t + 2.4, "<", "DISCONNECTED");
    line(&mut v, t + 2.5, "<", "BUSY OFF");

    // a broadcast heard
    v.push((95.0, Ev::Rx(Burst { t0: 95.0, t1: 97.2, bw: 500.0, band: None, snr: 9.0 })));
    rx(&mut v, 95.0, "DATA", 2.2);
    line(&mut v, 95.1, "<", "BUSY ON");
    line(&mut v, 97.3, "<", "SN 6.1");
    line(&mut v, 97.3, "<", "BITRATE (2)  41 bps RX");
    // its KISS frame (N2CALL-2 to CQ, a UI frame) as sent to KISS clients
    line(&mut v, 97.4, "K<", "40 c00086a240404040609c64868298986503f0515256206f6e2031342e313035204d487a2c203733c0");
    line(&mut v, 98.6, "<", "BUSY OFF");

    // a connect request heard twice, then nothing more
    for t0 in [86.0, 89.0] {
        v.push((t0, Ev::Rx(Burst { t0, t1: t0 + 1.4, bw: 0.0, band: None, snr: 3.0 })));
        v.push((t0 + 1.5, Ev::Note(LinkNote::Incoming)));
        rx(&mut v, t0, "ACK", 1.4);
    }
    line(&mut v, 86.1, "<", "BUSY ON");
    line(&mut v, 86.0 + 1.5, "<", "PENDING");
    line(&mut v, 92.5, "<", "CANCELPENDING");
    v.push((92.5, Ev::Rest));
    line(&mut v, 93.0, "<", "BUSY OFF");

    // incoming 500 Hz link, ended by the caller
    let caller = "N2CALL";
    v.push((104.0, Ev::Rx(Burst { t0: 104.0, t1: 105.4, bw: 0.0, band: None, snr: 12.0 })));
    v.push((105.5, Ev::Note(LinkNote::Incoming)));
    rx(&mut v, 104.0, "ACK", 1.4);
    tx(&mut v, 105.7, "ACK", 0.7);
    rx(&mut v, 106.8, "ACK", 0.8);
    tx(&mut v, 107.9, "ACK", 0.7);
    line(&mut v, 104.1, "<", "BUSY ON");
    line(&mut v, 105.7, "<", "PENDING");
    line(&mut v, 105.7, "<", "PTT ON");
    line(&mut v, 106.4, "<", "PTT OFF");
    v.push((106.8, Ev::Rx(Burst { t0: 106.8, t1: 107.6, bw: 0.0, band: None, snr: 12.0 })));
    line(&mut v, 107.9, "<", "SN 10.8");
    line(&mut v, 107.9, "<", "UNENCRYPTED LINK");
    line(&mut v, 107.9, "<", &format!("CONNECTED {caller} {ME2} 500"));
    line(&mut v, 107.9, "<", "LINK UNREGISTERED");
    line(&mut v, 107.9, "<", "PTT ON");
    line(&mut v, 108.6, "<", "PTT OFF");
    let mut t = 109.0;
    let mut snr: f64 = 10.0;
    let levels = [(5u32, 177u32), (7, 441), (8, 588), (9, 705), (10, 884), (11, 1060), (10, 884)];
    for (lv, bps) in levels {
        if t > 136.0 {
            break;
        }
        let d = 3.6;
        snr = (snr + rng.gen_range(-2.0..2.5)).clamp(2.0, 18.0);
        v.push((t, Ev::Rx(Burst { t0: t, t1: t + d, bw: 500.0, band: None, snr: snr + 5.0 })));
        rx(&mut v, t, "DATA", d);
        line(&mut v, t + d + 0.1, "<", &format!("SN {snr:.1}"));
        line(&mut v, t + d + 0.1, "<", &format!("BITRATE ({lv})  {bps} bps RX"));
        v.push((t + d + 0.1, Ev::Constel(500, lv, snr)));
        let n = ((bps as f64) * d / 8.0) as i64;
        line(&mut v, t + d + 0.3, "D<", &format!("{n} 5b464253 2d"));
        t += d + 0.3;
        line(&mut v, t, "<", "PTT ON");
        if lv == 9 {
            v.push((t, Ev::Light(true, "NACK", 0.6, true)));
        } else {
            tx(&mut v, t, "ACK", 0.6);
        }
        line(&mut v, t + 0.6, "<", "PTT OFF");
        t += 0.95;
    }
    v.push((t, Ev::Rx(Burst { t0: t, t1: t + 0.7, bw: 0.0, band: None, snr: snr + 4.0 })));
    v.push((t + 0.85, Ev::Note(LinkNote::PeerQrt)));
    rx(&mut v, t, "QRT", 0.7);
    line(&mut v, t + 0.9, "<", "DISCONNECTED");
    line(&mut v, t + 2.0, "<", "BUSY OFF");
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v
}

/// FM: the net rate of data level `l`, as the BITRATE lines give it.
fn fm_bps(bw: Bandwidth, l: u32) -> u32 {
    bw.params(Record::data(l as usize)).net_bps().round_ties_even() as u32
}

/// The scripted events of one VARA FM cycle (narrow or wide).
fn script_fm(rng: &mut StdRng, first: bool, bw: Bandwidth) -> Vec<(f64, Ev)> {
    let mut v: Vec<(f64, Ev)> = Vec::new();
    let line = |v: &mut Vec<(f64, Ev)>, t: f64, d: &'static str, s: &str| v.push((t, Ev::Line(d, s.to_string())));
    let tx = |v: &mut Vec<(f64, Ev)>, t: f64, l: &'static str, secs: f64| v.push((t, Ev::Light(true, l, secs, false)));
    let rx = |v: &mut Vec<(f64, Ev)>, t: f64, l: &'static str, secs: f64| v.push((t + secs, Ev::Light(false, l, 0.8, false)));
    let band = Some(bw.passband());
    let burst = |t0: f64, t1: f64, snr: f64| Ev::Rx(Burst { t0, t1, bw: 1.0, band, snr });
    let mode = bw.name().to_uppercase();
    // a data frame's length on the air: narrow 4.83 s, wide 2.5 s
    let frame = if bw == Bandwidth::Narrow { 4.83 } else { 2.5 };
    let ctrl = 0.25;
    let top = bw.levels() as u32;
    if first {
        v.push((0.2, Ev::Act("warn", "WARNING: no application is connected (command port 8300 or the /host WebSocket)".into())));
        line(&mut v, 0.5, ">", &format!("MYCALL {ME} {ME2}"));
        line(&mut v, 0.5, "<", "OK");
        line(&mut v, 0.6, ">", "LISTEN ON");
        line(&mut v, 0.6, "<", "OK");
        line(&mut v, 5.5, "<", &format!("REGISTERED {ME} {ME2}"));
        line(&mut v, 5.5, "<", "ENCRYPTION DISABLED");
        v.push((5.5, Ev::CallsSet(true)));
    }
    // a KISS broadcast heard (N2CALL-2 to CQ, a UI frame) as sent to KISS clients
    v.push((8.0, burst(8.0, 10.1, 24.0)));
    rx(&mut v, 8.0, "DATA", 2.1);
    line(&mut v, 8.1, "<", "BUSY ON");
    line(&mut v, 10.2, "K<", "40 c00086a240404040609c64868298986503f0515256206f6e2031342e313035204d487a2c203733c0");
    line(&mut v, 11.7, "<", "BUSY OFF");

    // outgoing link: one connect request, answered
    let peer = "N1CALL";
    line(&mut v, 14.0, ">", &format!("CONNECT {ME} {peer}"));
    v.push((14.3, Ev::Note(LinkNote::Calling { peer: peer.into(), n: 1, of: 2 })));
    for l in ["OK", "UNENCRYPTED LINK", &format!("BITRATE (1)  {} bps TX", fm_bps(bw, 1)), "PTT ON", "BUSY ON"] {
        line(&mut v, 14.3, "<", l);
    }
    tx(&mut v, 14.3, "ACK", 1.21);
    line(&mut v, 15.55, "<", "PTT OFF");
    v.push((15.7, burst(15.7, 15.7 + ctrl, 30.0)));
    rx(&mut v, 15.7, "ACK", ctrl);
    let mut t = 16.05;
    for l in ["PENDING".to_string(), format!("CONNECTED {ME} {peer} {mode}"), "PTT ON".into()] {
        line(&mut v, t, "<", &l);
    }
    tx(&mut v, t, "ACK", ctrl);
    line(&mut v, t + ctrl + 0.03, "<", "PTT OFF");
    let mut queued: i64 = 26000;
    line(&mut v, t + 0.4, "D>", &format!("{queued} 5b5341462d342e30"));
    t += ctrl + 0.45;
    let mut snr: f64 = 27.0;
    let mut level: u32 = 1;
    let mut i = 0;
    while t < 80.0 && queued > 0 {
        // this station's data frame
        let bps = fm_bps(bw, level);
        let sent = ((bps as f64) * frame / 8.0) as i64;
        queued = (queued - sent).max(0);
        line(&mut v, t, "<", &format!("BUFFER {queued}"));
        line(&mut v, t, "<", &format!("BITRATE ({level})  {bps} bps TX"));
        line(&mut v, t, "<", "PTT ON");
        tx(&mut v, t, "DATA", frame);
        line(&mut v, t + frame + 0.03, "<", "PTT OFF");
        t += frame + 0.1;
        snr = (snr + rng.gen_range(-2.0..2.6)).clamp(14.0, 44.0);
        // the other station's answer: an acknowledgement moving the level, every fourth turn a
        // data frame
        if i % 4 == 3 {
            let rl = (level.saturating_sub(2)).max(1);
            let d = frame;
            v.push((t, burst(t, t + d, snr + 3.0)));
            rx(&mut v, t, "DATA", d);
            line(&mut v, t + d + 0.1, "<", &format!("SN {snr:.1}"));
            line(&mut v, t + d + 0.1, "<", &format!("BITRATE ({rl})  {} bps RX", fm_bps(bw, rl)));
            v.push((t + d + 0.1, Ev::ConstelFm(rl, snr)));
            let n = (fm_bps(bw, rl) as f64 * d / 8.0) as i64;
            line(&mut v, t + d + 0.28, "D<", &format!("{n} 46432045 4d3333"));
            t += d + 0.2;
        } else {
            v.push((t, burst(t, t + ctrl, snr + 3.0)));
            rx(&mut v, t, if i % 3 == 1 { "BREAK" } else { "ACK" }, ctrl);
            t += ctrl + 0.1;
        }
        level = match level {
            1 => 3,
            l if l + 2 <= top && i % 2 == 0 => l + 2,
            l if l < top => l + 1,
            l => l,
        };
        i += 1;
    }
    line(&mut v, t + 0.5, ">", "DISCONNECT");
    line(&mut v, t + 0.5, "<", "OK");
    line(&mut v, t + 0.7, "<", "PTT ON");
    tx(&mut v, t + 0.7, "QRT", ctrl);
    line(&mut v, t + 0.98, "<", "PTT OFF");
    v.push((t + 1.1, burst(t + 1.1, t + 1.1 + ctrl, snr + 3.0)));
    for l in ["DISCONNECTED", "BUSY OFF", "CANCELPENDING"] {
        line(&mut v, t + 1.5, "<", l);
    }

    // a connect request for another station heard twice
    for t0 in [86.0, 89.8] {
        v.push((t0, burst(t0, t0 + 1.21, 12.0)));
        rx(&mut v, t0, "ACK", 1.21);
    }
    line(&mut v, 86.1, "<", "BUSY ON");
    line(&mut v, 92.5, "<", "BUSY OFF");

    // incoming link, ended by the caller
    let caller = "N2CALL";
    v.push((104.0, burst(104.0, 105.21, 22.0)));
    v.push((105.3, Ev::Note(LinkNote::Incoming)));
    rx(&mut v, 104.0, "ACK", 1.21);
    line(&mut v, 104.1, "<", "BUSY ON");
    let mut t = 105.3;
    for l in ["UNENCRYPTED LINK".to_string(), "SN 21.4".into(), "PTT ON".into(), "PENDING".into(),
              format!("CONNECTED {caller} {ME2} {mode}"), "LINK UNREGISTERED".into()] {
        line(&mut v, t, "<", &l);
    }
    tx(&mut v, t, "ACK", ctrl);
    line(&mut v, t + ctrl + 0.03, "<", "PTT OFF");
    t += ctrl + 0.45;
    let mut snr: f64 = 20.0;
    let levels: &[u32] = if bw == Bandwidth::Narrow { &[1, 3, 5, 6, 7, 6, 7] } else { &[1, 3, 6, 7, 8, 9, 8, 9] };
    for &lv in levels {
        if t > 136.0 {
            break;
        }
        snr = (snr + rng.gen_range(-2.0..2.5)).clamp(10.0, 30.0);
        v.push((t, burst(t, t + frame, snr + 3.0)));
        rx(&mut v, t, "DATA", frame);
        let bps = fm_bps(bw, lv);
        line(&mut v, t + frame + 0.1, "<", &format!("SN {snr:.1}"));
        line(&mut v, t + frame + 0.1, "<", &format!("BITRATE ({lv})  {bps} bps RX"));
        line(&mut v, t + frame + 0.1, "<", "PTT ON");
        v.push((t + frame + 0.1, Ev::ConstelFm(lv, snr)));
        if lv == 7 && bw == Bandwidth::Narrow {
            v.push((t + frame + 0.1, Ev::Light(true, "NACK", ctrl, true)));
        } else {
            tx(&mut v, t + frame + 0.1, "ACK", ctrl);
        }
        line(&mut v, t + frame + 0.38, "<", "PTT OFF");
        let n = ((bps as f64) * frame / 8.0) as i64;
        line(&mut v, t + frame + 0.28, "D<", &format!("{n} 5b464253 2d"));
        t += frame + 0.1 + ctrl + 0.1;
    }
    v.push((t, burst(t, t + ctrl, snr + 3.0)));
    v.push((t + 0.4, Ev::Note(LinkNote::PeerQrt)));
    rx(&mut v, t, "QRT", ctrl);
    for l in ["DISCONNECTED", "BUSY OFF", "CANCELPENDING"] {
        line(&mut v, t + 0.5, "<", l);
    }
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    v
}

fn wall() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[derive(Default)]
struct Status {
    state: String,
    peer: Option<String>,
    ptt: bool,
    busy: bool,
    bitrate_tx: Option<String>,
    bitrate_rx: Option<String>,
    snr: Option<f64>,
    buffer: Option<u64>,
    listen: bool,
    bw: u32,
    calls_set: bool,
    tx_bytes: u64,
    rx_bytes: u64,
    link_t0: Option<f64>,
    drive: i64,
    tuning_until: f64,
}

impl Status {
    /// Follow a line the way the host's status does.
    fn track(&mut self, dir: &str, l: &str, t: f64) {
        let w: Vec<&str> = l.split(' ').collect();
        let num = || w[0].parse::<u64>().unwrap_or(0);
        match (dir, w[0]) {
            ("D>", _) => self.tx_bytes += num(),
            ("D<", _) => self.rx_bytes += num(),
            (">", "LISTEN") => self.listen = l == "LISTEN ON",
            (">", bw) if bw.starts_with("BW") => self.bw = bw[2..].parse().unwrap_or(self.bw),
            ("<", "PTT") => self.ptt = l == "PTT ON",
            ("<", "BUSY") => self.busy = l == "BUSY ON",
            ("<", "DISCONNECTED") => {
                self.state = "idle".into();
                self.peer = None;
                self.link_t0 = None;
                self.bitrate_tx = None;
                self.bitrate_rx = None;
                self.buffer = Some(0);
            }
            ("<", "PENDING") if self.state == "idle" => self.state = "connecting".into(),
            ("<", "CONNECTED") if w.len() >= 4 => {
                self.state = "linked".into();
                let mine = w[1] == ME || w[1] == ME2;
                self.peer = Some(if mine { w[2] } else { w[1] }.to_string());
                self.bw = w[3].parse().unwrap_or(self.bw);
                self.link_t0 = Some(t);
            }
            ("<", "BITRATE") => {
                let v = l["BITRATE ".len()..].to_string();
                if l.ends_with("TX") { self.bitrate_tx = Some(v) } else { self.bitrate_rx = Some(v) }
            }
            ("<", "SN") => self.snr = w.get(1).and_then(|x| x.parse().ok()),
            ("<", "BUFFER") => self.buffer = w.get(1).and_then(|x| x.parse().ok()),
            _ => {}
        }
    }
}

struct World {
    rng: StdRng,
    t0: Instant,
    wall0: f64,
    cycle: i64,
    events: VecDeque<(f64, Ev)>,
    rx: Vec<Burst>,
    clip_until: f64,
    st: Status,
    snr_hist: VecDeque<(f64, f64)>,
    log: VecDeque<String>,
    act: Activity,
    act_log: VecDeque<String>,
    cw_phase: f64,
    smooth: Vec<f64>,
    /// FM narrow or wide; None: HF.
    fm: Option<Bandwidth>,
}

impl World {
    fn new(fm: Option<Bandwidth>) -> Self {
        let mut w = World {
            rng: StdRng::seed_from_u64(7),
            t0: Instant::now(),
            wall0: wall(),
            cycle: -1,
            events: VecDeque::new(),
            rx: Vec::new(),
            clip_until: 0.0,
            st: Status { state: "idle".into(), bw: 2300, drive: -5, buffer: Some(0), ..Default::default() },
            snr_hist: VecDeque::new(),
            log: VecDeque::new(),
            act: Activity::new(8300),
            act_log: VecDeque::new(),
            cw_phase: 0.0,
            smooth: vec![-95.0; if fm.is_some() { BINS_FM } else { BINS }],
            fm,
        };
        w.advance(0.0, &mut Vec::new());
        w
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    fn line(&mut self, dir: &str, text: &str, out: &mut Vec<String>) {
        let t = self.wall0 + self.now();
        self.st.track(dir, text, t);
        let m = json!({"type": "log", "t": t, "dir": dir, "text": text}).to_string();
        self.log.push_back(m.clone());
        if self.log.len() > 300 {
            self.log.pop_front();
        }
        out.push(m);
        let es = self.act.on_line(dir, text, t);
        self.activity(es, out);
    }

    fn activity(&mut self, es: Vec<Entry>, out: &mut Vec<String>) {
        for e in es {
            let m = json!({"type": "activity", "t": e.t, "kind": e.kind, "text": e.text}).to_string();
            self.act_log.push_back(m.clone());
            if self.act_log.len() > 300 {
                self.act_log.pop_front();
            }
            out.push(m);
        }
    }

    /// A received frame's symbol points: the level's ideal points with noise for `snr`.
    fn constellation(&mut self, bw: u32, level: u32, snr: f64) -> Option<String> {
        use vara_dsp::tables::{Family, Tables};
        let p = Tables::shared(&bw.to_string()).ok()?.level(level as usize);
        let family = match p.family {
            Family::Fsk => "FSK",
            Family::Psk => "PSK",
            Family::Ofdm => "OFDM",
        };
        if p.family == Family::Fsk {
            let y = crate::iface::FSK_Y;
            let sigma = 0.6 * 10f64.powf(-(snr + 6.0) / 20.0);
            let pts: Vec<[f64; 2]> = (0..300).map(|k| {
                let (u, w): (f64, f64) = (self.rng.gen_range(1e-9..1.0), self.rng.gen_range(0.0..1.0));
                let n = (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * w).cos() * sigma;
                let sign = if self.rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                [((-1.0 + 2.0 * k as f64 / 299.0) * 1000.0).round() / 1000.0, ((sign * y + n) * 1000.0).round() / 1000.0]
            }).collect();
            let ideal = [[-1.0, y], [1.0, y], [-1.0, -y], [1.0, -y]];
            return Some(json!({"type": "constellation", "t": self.wall0 + self.now(), "level": level,
                               "family": family, "bits": p.bits, "points": pts, "ideal": ideal}).to_string());
        }
        let ideal: Vec<[f64; 2]> = if p.points.is_empty() {
            let m = 1usize << p.bits;
            (0..m).map(|k| {
                let a = 2.0 * std::f64::consts::PI * k as f64 / m as f64;
                [a.cos(), a.sin()]
            }).collect()
        } else {
            p.points.iter().map(|z| [z.re, z.im]).collect()
        };
        let sigma = 0.6 * 10f64.powf(-(snr + 6.0) / 20.0);
        let mut g = || {
            let (u, v): (f64, f64) = (self.rng.gen_range(1e-9..1.0), self.rng.gen_range(0.0..1.0));
            (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos() * sigma
        };
        let n = ideal.len();
        let mut pts = Vec::with_capacity(300);
        for k in 0..300 {
            let q = ideal[(k * 7 + k / n) % n];
            let (a, b) = (g(), g());
            pts.push([((q[0] + a) * 1000.0).round() / 1000.0, ((q[1] + b) * 1000.0).round() / 1000.0]);
        }
        Some(json!({"type": "constellation", "t": self.wall0 + self.now(), "level": level,
                    "family": family, "bits": p.bits, "points": pts, "ideal": ideal}).to_string())
    }

    /// An FM frame's equalised cells: the level's constellation with noise for `snr`.
    fn constellation_fm(&mut self, bw: Bandwidth, level: u32, snr: f64) -> String {
        let bits = bw.params(Record::data(level as usize)).layout.bps;
        let ideal: Vec<[f64; 2]> = verityrf_fm::qam::constellation(bits).iter().map(|z| [z.re, z.im]).collect();
        let rms = (ideal.iter().map(|p| p[0] * p[0] + p[1] * p[1]).sum::<f64>() / ideal.len() as f64).sqrt();
        let sigma = rms * 10f64.powf(-snr / 20.0) / std::f64::consts::SQRT_2;
        let n = ideal.len();
        let mut pts = Vec::with_capacity(400);
        for k in 0..400 {
            let q = ideal[(k * 7 + k / n) % n];
            let mut g = || {
                let (u, w): (f64, f64) = (self.rng.gen_range(1e-9..1.0), self.rng.gen_range(0.0..1.0));
                (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * w).cos() * sigma
            };
            let (a, b) = (g(), g());
            pts.push([((q[0] + a) * 1000.0).round() / 1000.0, ((q[1] + b) * 1000.0).round() / 1000.0]);
        }
        json!({"type": "constellation", "t": self.wall0 + self.now(), "level": level,
               "family": "OFDM", "bits": bits, "points": pts,
               "ideal": ideal}).to_string()
    }

    /// Play the script up to `now` (s since start).
    fn advance(&mut self, now: f64, out: &mut Vec<String>) {
        let cycle = (now / CYCLE).floor() as i64;
        if cycle != self.cycle {
            let first = self.cycle < 0;
            self.cycle = cycle;
            let base = cycle as f64 * CYCLE;
            let evs = match self.fm {
                Some(bw) => script_fm(&mut self.rng, first, bw),
                None => script(&mut self.rng, first),
            };
            self.events.extend(evs.into_iter().map(|(t, e)| (t + base, e)));
        }
        while self.events.front().is_some_and(|(t, _)| *t <= now) {
            let (_, e) = self.events.pop_front().unwrap();
            let base = cycle as f64 * CYCLE;
            match e {
                Ev::Line(d, s) => self.line(d, &s, out),
                Ev::Rx(b) => self.rx.push(Burst { t0: b.t0 + base, t1: b.t1 + base, ..b }),
                Ev::Clip(until) => self.clip_until = until + base,
                Ev::CallsSet(r) => self.st.calls_set = r,
                Ev::Note(n) => {
                    let es = self.act.on_note(&n, self.wall0 + self.now());
                    self.activity(es, out);
                }
                Ev::Rest => {
                    let es = self.act.at_rest(self.wall0 + self.now());
                    self.activity(es, out);
                }
                Ev::Constel(bw, level, snr) => {
                    if let Some(m) = self.constellation(bw, level, snr) {
                        out.push(m);
                    }
                }
                Ev::ConstelFm(level, snr) => {
                    if let Some(bw) = self.fm {
                        out.push(self.constellation_fm(bw, level, snr));
                    }
                }
                Ev::Light(sent, light, secs, red) => {
                    out.push(json!({"type": "light", "t": self.wall0 + self.now(), "dir": if sent { "tx" } else { "rx" },
                                    "light": light, "red": red, "secs": secs,
                                    "name": match light {
                                        "DATA" => "data frame", "ACK" => "acknowledgement", "BREAK" => "break",
                                        "NACK" => "resend request", "QRT" => "disconnect", _ => "control burst",
                                    }}).to_string());
                }
                Ev::Act(kind, text) => {
                    let t = self.wall0 + self.now();
                    self.activity(vec![Entry { t, kind, text }], out);
                }
            }
        }
        self.rx.retain(|b| b.t1 > now - 1.0);
    }

    /// The strongest burst on the air at `now` and its envelope (0..1).
    fn on_air(&self, now: f64) -> Option<(Burst, f64)> {
        self.rx.iter().filter(|b| now >= b.t0 && now <= b.t1).map(|b| {
            let e = ((now - b.t0) / 0.05).min((b.t1 - now) / 0.05).clamp(0.0, 1.0);
            (*b, e)
        }).next()
    }

    fn spectrum(&mut self, now: f64) -> Vec<f64> {
        let air = self.on_air(now);
        let muted = self.st.ptt;
        self.cw_phase += 0.05;
        let cw_on = ((now * 6.0).sin() > -0.2) && (now % 40.0) < 22.0;
        let cw_bin = (700.0 + 6.0 * (now / 20.0).sin()) / HZ_PER_BIN;
        let hop = (now * 31.25).floor() as i64;
        let (bins, top) = if self.fm.is_some() { (BINS_FM, 5900.0) } else { (BINS, 2900.0) };
        let mut db = Vec::with_capacity(bins);
        for i in 0..bins {
            let f = i as f64 * HZ_PER_BIN;
            // receiver passband: roll-off below 200 Hz and above its top
            let shape = if f < 200.0 { -18.0 * (1.0 - f / 200.0) }
                        else if f > top { -((f - top) / 1100.0) * 22.0 } else { 0.0 };
            let noise = -96.0 + shape + self.rng.gen_range(-4.0..4.0)
                        + if muted { -12.0 } else { 0.0 };
            let mut v: f64 = noise;
            if !muted {
                if cw_on && self.fm.is_none() && (i as f64 - cw_bin).abs() < 1.0 {
                    v = v.max(-72.0 + self.rng.gen_range(-1.0..1.0));
                }
                if let Some((b, env)) = air {
                    let s = -96.0 + b.snr + 8.0;
                    if b.bw > 0.0 {
                        let (lo, hi) = b.band.unwrap_or((1500.0 - b.bw / 2.0, 1500.0 + b.bw / 2.0));
                        if f >= lo && f <= hi {
                            let edge = ((f - lo).min(hi - f) / 60.0).min(1.0);
                            let fade = 3.0 * ((f / 310.0 + now * 0.7).sin());
                            v = v.max(s - 6.0 * (1.0 - edge) + fade + self.rng.gen_range(-2.5..2.5)
                                      + 20.0 * (env - 1.0));
                        }
                    } else {
                        // FSK: four tones hopping over the band
                        for k in 0..4 {
                            let tone = 600.0 + ((hop * 7 + k * 13) % 32) as f64 * 62.5;
                            if (f - tone).abs() < HZ_PER_BIN * 0.8 {
                                v = v.max(s + 4.0 + 20.0 * (env - 1.0));
                            }
                        }
                    }
                }
            }
            db.push(v);
        }
        // a little temporal smoothing, as a 2048-point FFT of overlapping frames shows it
        for (s, v) in self.smooth.iter_mut().zip(db.iter_mut()) {
            *s = 0.5 * *s + 0.5 * *v;
            *v = *s;
        }
        db
    }

    fn status(&mut self, now: f64) -> String {
        let air = self.on_air(now);
        let floor = -61.0;
        let level = match air {
            _ if self.st.ptt => floor - 10.0 + self.rng.gen_range(-1.0..1.0),
            Some((b, env)) => floor + (b.snr + 18.0) * env + self.rng.gen_range(-1.5..1.5),
            None => floor + 2.0 + self.rng.gen_range(-1.5..1.5),
        };
        let peak = if now < self.clip_until && air.is_some() { -0.1 } else { (level + 11.0).min(-1.0) };
        let t = self.wall0 + now;
        if self.st.state == "linked" && (now * 4.0).round() as i64 % 4 == 0 {
            if let Some(s) = self.st.snr {
                self.snr_hist.push_back((t, s));
            }
        }
        let st = &self.st;
        json!({
            "type": "status", "t": t, "state": st.state, "peer": st.peer, "ptt": st.ptt,
            "busy": st.busy, "bitrate_tx": st.bitrate_tx, "bitrate_rx": st.bitrate_rx,
            "snr": st.snr, "buffer": st.buffer, "audio_ok": true, "faults": [], "input_alive": true, "cmd_client": true,
            "data_client": true, "kiss_clients": 1, "cmd_peer": "127.0.0.1:51234",
            "data_peer": "127.0.0.1:51236", "kiss_peers": ["127.0.0.1:51240"], "mycalls": if st.calls_set || self.cycle > 0 { vec![ME, ME2] } else { vec![] },
            "listen": st.listen, "bw": st.bw, "compression": "TEXT", "level_db": level,
            "floor_db": floor, "peak_db": peak, "drive": st.drive,
            "chat": false, "tx_bytes": st.tx_bytes, "rx_bytes": st.rx_bytes,
            "link_t0": st.link_t0, "tuning": now < st.tuning_until,
            "mode": if self.fm.is_some() { "fm" } else { "hf" },
            "fm_bw": self.fm.map_or("narrow", |b| b.name()),
        }).to_string()
    }
}

/// The demo's feed: the scripted world and its clients.
struct DemoFeed {
    world: Arc<Mutex<World>>,
    clients: Arc<Clients>,
}

impl Feed for DemoFeed {
    fn join(&self) -> (Vec<Arc<str>>, Receiver<Arc<str>>, SyncSender<Arc<str>>) {
        let w = self.world.lock().unwrap();
        let mut hello = json!({"type": "hello", "version": "VERSION VerityRF demo",
                               "config_path": "", "cmd_port": 8300, "status_hz": 4,
                               "spectrum_hz": 20, "top_hz": if w.fm.is_some() { 6000.0 } else { 4000.0 },
                               "mode": if w.fm.is_some() { "fm" } else { "hf" },
                               "features": ["tune", "history", "activity", "constellation", "lights", "web"], "demo": true,
                               "activity_path": "~/.config/verityrf/verityrf.log",
                               "ui_build": verityrf_web::BUILD_ID});
        crate::build_info::add_to(&mut hello);
        let mut replay: Vec<Arc<str>> = vec![hello.to_string().into()];
        let snr: Vec<[f64; 2]> = w.snr_hist.iter().map(|&(t, v)| [t, v]).collect();
        replay.push(json!({"type": "history", "t": wall(), "snr": snr, "link_t0": w.st.link_t0}).to_string().into());
        replay.extend(w.log.iter().chain(w.act_log.iter()).map(|m| Arc::from(m.as_str())));
        let (rx, own) = self.clients.add();
        drop(w);
        (replay, rx, own)
    }

    fn command(&self, v: &Value, own: &SyncSender<Arc<str>>) {
        let mut out = Vec::new();
        {
            let mut w = self.world.lock().unwrap();
            if v["cmd"] == "host" {
                let l = v["line"].as_str().unwrap_or("").to_string();
                w.line(">", &l, &mut out);
                let up = l.to_uppercase();
                if let Some(n) = up.strip_prefix("DRIVELEVEL ").and_then(|n| n.trim().parse().ok()) {
                    w.st.drive = n;
                }
                w.line("<", if up == "TUNE ?" { "TUNE -5" } else { "OK" }, &mut out);
                crate::web::reply(own, &v["id"], "host", true, "");
            } else if v["cmd"] == "tune" {
                let secs = v["secs"].as_f64().unwrap_or(3.0).clamp(0.5, 10.0);
                let now = w.now();
                w.st.tuning_until = now + secs;
                w.line("#", &format!("tune: 1500 Hz for {secs:.1} s"), &mut out);
                w.line("<", "PTT ON", &mut out);
                let pos = w.events.iter().position(|(t, _)| *t > now + secs).unwrap_or(w.events.len());
                w.events.insert(pos, (now + secs, Ev::Line("<", "PTT OFF".into())));
            } else if let Some(c) = v["cmd"].as_str() {
                crate::web::reply(own, &v["id"], c, false, "demo: not taken");
            }
        }
        let out: Vec<Arc<str>> = out.into_iter().map(Arc::from).collect();
        self.clients.send(&out);
    }
}

/// The demo's `/api`: the interface's hints, a config held in memory, no devices.
struct DemoApi {
    config: Mutex<crate::config::Config>,
}

/// The demo's endpoints.
pub const ENDPOINTS: &[&str] = &["ui_hints", "engine_state", "config_get", "config_put", "config_check", "config_parse",
                                 "config_export", "list_devices", "list_trusdx", "list_hid", "usb_devices"];

impl Api for DemoApi {
    fn endpoints(&self) -> Vec<&'static str> {
        ENDPOINTS.to_vec()
    }

    fn call(&self, name: &str, a: &Value) -> Result<Value, String> {
        use crate::config::Config;
        let cfg = |a: &Value| crate::tools::config_json(&a["config"]).map(|(c, _)| c);
        match name {
            "ui_hints" => Ok(crate::webapi::hints("demo", "(demo: kept in memory)", ENDPOINTS)),
            "engine_state" => {
                let mut v = json!({"running": true, "pid": std::process::id(), "binary": "", "status_port": 0, "restart": false});
                crate::build_info::add_to(&mut v);
                Ok(v)
            }
            "config_get" => {
                let c = self.config.lock().unwrap().clone();
                Ok(json!({"config": c, "exists": true, "toml": c.to_toml(), "path": "(demo: kept in memory)"}))
            }
            "config_put" => {
                let c = cfg(a)?;
                c.check()?;
                let t = c.to_toml();
                *self.config.lock().unwrap() = c;
                Ok(Value::String(t))
            }
            "config_check" | "config_export" => {
                let c = cfg(a)?;
                c.check().map(|_| Value::String(c.to_toml()))
            }
            "config_parse" => Config::parse(a["text"].as_str().unwrap_or("")).and_then(|c| serde_json::to_value(c).map_err(|e| e.to_string())),
            "list_devices" | "list_trusdx" | "list_hid" => Ok(json!([])),
            "usb_devices" => Ok(json!({"generation": 0, "devices": []})),
            _ => Err(format!("no endpoint {name}")),
        }
    }
}

/// A running demo server.
pub struct Demo {
    pub web: Web,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Demo {
    pub fn addr(&self) -> SocketAddr {
        self.web.server.addr()
    }

    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        self.web.server.stop();
    }
}

/// Serve the demo (HF) on 127.0.0.1 (a free port).
pub fn serve() -> Result<Demo, String> {
    serve_on("127.0.0.1", 0, None, None)
}

/// Serve the VARA FM demo (narrow or wide) on 127.0.0.1 (a free port).
pub fn serve_fm(bw: Bandwidth) -> Result<Demo, String> {
    serve_on("127.0.0.1", 0, None, Some(bw))
}

/// Serve the demo on `bind:port` (the status port's web server: the interface, `/ws`,
/// `/events`, a demo `/api`), FM when `fm` names a bandwidth.
pub fn serve_on(bind: &str, port: u16, token: Option<String>, fm: Option<Bandwidth>) -> Result<Demo, String> {
    let world = Arc::new(Mutex::new(World::new(fm)));
    let clients: Arc<Clients> = Arc::default();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (w, c, st) = (world.clone(), clients.clone(), stop.clone());
        thread::Builder::new().name("verityrf-demo".into()).spawn(move || {
            let mut k = 0u64;
            while !st.load(std::sync::atomic::Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(50));
                k += 1;
                let mut out = Vec::new();
                {
                    let mut w = w.lock().unwrap();
                    let now = w.now();
                    w.advance(now, &mut out);
                    let t = w.wall0 + now;
                    let db: Vec<f64> = w.spectrum(now).iter().map(|v| (v * 10.0).round() / 10.0).collect();
                    out.push(json!({"type": "spectrum", "t": t, "hz_per_bin": HZ_PER_BIN, "db": db}).to_string());
                    if k % 5 == 0 {
                        out.push(w.status(now));
                    }
                }
                let out: Vec<Arc<str>> = out.into_iter().map(Arc::from).collect();
                c.send(&out);
            }
        }).map_err(|e| e.to_string())?;
    }
    let feed = Arc::new(DemoFeed { world, clients });
    let api = Arc::new(DemoApi { config: Mutex::new(crate::config::Config::default()) });
    let opts = WebOptions { what: "demo status port", bind: bind.into(), port, token, require_token: true, routes: vec![] };
    let web = crate::web::serve(&opts, feed, api)?;
    Ok(Demo { web, stop })
}
