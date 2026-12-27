//! Reply windows, in 128-sample ticks after the end of this station's transmission: how long
//! to wait for the peer's control frame or acknowledgement before asking again. They start from
//! the records' decode allowances and frame lengths and follow the measured reply times (a
//! running mean of the last eight), widened while replies go missing.

use std::collections::VecDeque;

use crate::level::{Bandwidth, Record, RECORDS};

use super::Time;

/// Samples per tick.
pub const TICK: Time = 128;
/// A control frame heard sooner than this after this station's transmission is its own echo.
pub const CODE_GATE: i64 = 80;
/// Ticks the control detector holds a code before reporting it.
pub const DETECT_HOLD: i64 = 4;
/// Ticks from an idle exchange to this station's break when data is waiting.
pub const IDLE_DATA_WAIT: i64 = 101;
/// After a "FQ" turn the reply wait is this many control windows.
pub const FQ_WAIT_REPLIES: i64 = 4;

/// The acknowledgement margin of a direct link, in ticks; through `v` digipeaters it is this
/// times √(v + 1).
const ACK_MARGIN: f64 = 250.0;
/// The control-reply margin of a direct link, in ticks; through `v` digipeaters it is
/// [`ACK_MARGIN`] times √(2v + 1).
const DIRECT_CTRL_MARGIN: f64 = 75.0;
/// The relay span unit in ticks: one f64 step below 246.5. Through `v` digipeaters the span is
/// (2v + 1) units.
const SPAN_UNIT: f64 = 246.5f64.next_down();
/// One control gate of a relayed window, in ticks.
const VIA_GATE: f64 = CODE_GATE as f64;
/// Ticks each digipeater adds to a measured connect reply.
const VIA_CONNECT_LAG: f64 = 40.0;
/// The receiver's data window opens this many ticks before the expected frame ends.
const SYNC_EARLY: f64 = 40.0;
/// Ticks added to a record's decode allowance for the reply time assumed before any is measured.
const UNMEASURED_REPLY: i64 = 300;
/// The control-reply window before any control reply is measured.
const UNMEASURED_CTRL_WINDOW: i64 = 500;
const DIRECT_CONNECT_SPAN: f64 = 326.5;
const SYNC_SLACK: f64 = 520.0;
const ACTIVE_SCAN_SLACK: f64 = 60.0;
const BACKOFF: [f64; 3] = [846.5, 1499.5, 2152.5];
const WATCHDOG_MS: [i64; 3] = [16_400, 22_400, 31_400];
const RECENT: usize = 8;
const MISS_TICKS: i64 = 38;
const MISS_LIMIT: i64 = 4;

pub fn rint(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Through `vias` digipeaters: the margin added to the mean acknowledgement time.
fn ack_margin(vias: usize) -> f64 {
    ACK_MARGIN * ((vias + 1) as f64).sqrt()
}

/// Through `vias` digipeaters: the margin added to the mean control-reply time.
fn ctrl_margin(vias: usize) -> f64 {
    if vias == 0 { DIRECT_CTRL_MARGIN } else { ACK_MARGIN * ((2 * vias + 1) as f64).sqrt() }
}

/// Through `vias` digipeaters: the relay span.
fn via_span(vias: usize) -> f64 {
    (2 * vias + 1) as f64 * SPAN_UNIT
}

/// `n` control gates of a relayed window: the caller's connect window has one per station
/// after it, the receiver's data window one per digipeater.
fn via_gates(n: usize) -> f64 {
    n as f64 * VIA_GATE
}

pub fn decode_allow(bw: Bandwidth, r: Record) -> i64 {
    bw.params(r).decode_allow as i64
}

pub fn frame_ticks(bw: Bandwidth, r: Record) -> i64 {
    bw.params(r).frame_ticks() as i64
}

/// A link is dropped after this long without hearing the peer.
pub fn watchdog(vias: usize) -> Time {
    WATCHDOG_MS[vias.min(2)] * super::SECOND / 1000
}

/// The wait before repeating a connect reply (ticks), `mult` 1-3.
pub fn reply_backoff(vias: usize, mult: u64) -> i64 {
    rint(BACKOFF[vias.min(2)] * mult as f64)
}

/// The caller's wait for a connect reply.
pub fn caller_connect_window(bw: Bandwidth, vias: usize, active_scan: bool) -> i64 {
    let (u, f) = ((decode_allow(bw, Record::CONNECT) - CODE_GATE) as f64, frame_ticks(bw, Record::CONNECT) as f64);
    let x = match vias {
        0 => u + DIRECT_CONNECT_SPAN,
        1 => 2.0 * u + f + via_span(1) + via_gates(2),
        _ => 3.0 * u + 2.0 * f + via_span(2) + via_gates(3),
    };
    rint(x + if active_scan { ACTIVE_SCAN_SLACK } else { SYNC_SLACK })
}

/// The receiving side's window (lo, hi) for the peer's next data transmission.
pub fn receiver_sync_window(bw: Bandwidth, r: Record, vias: usize, pair_frames: bool) -> (f64, f64) {
    let (f, u) = (frame_ticks(bw, r) as f64, decode_allow(bw, r) as f64);
    if pair_frames {
        return (f - SYNC_EARLY, 2.0 * f + via_span(0) + SYNC_SLACK);
    }
    let lo = (vias as f64 + 1.0) * f - SYNC_EARLY;
    let g = CODE_GATE as f64;
    let hi = match vias {
        0 => f + via_span(0) + SYNC_SLACK,
        1 => (u - g) + 2.0 * f + via_span(1) + via_gates(1) + SYNC_SLACK,
        _ => 2.0 * (u - g) + 3.0 * f + via_span(2) + via_gates(2) + SYNC_SLACK,
    };
    (lo, hi)
}

#[derive(Clone, Debug, Default)]
struct Recent(VecDeque<i64>);

impl Recent {
    fn push(&mut self, ticks: i64) -> i64 {
        if self.0.len() == RECENT {
            self.0.pop_front();
        }
        self.0.push_back(ticks);
        rint(self.0.iter().sum::<i64>() as f64 / self.0.len() as f64)
    }
}

/// Measured reply times and the windows derived from them.
#[derive(Clone, Debug)]
pub struct Timing {
    bw: Bandwidth,
    vias: usize,
    pub count: [i64; RECORDS],
    recent: [Recent; RECORDS],
    pub mean: [i64; RECORDS],
    pub window: [i64; RECORDS],
    pub ctrl_n: i64,
    ctrl_recent: Recent,
    pub ctrl_mean: i64,
    ctrl_win: i64,
    misses: i64,
}

impl Timing {
    pub fn new(bw: Bandwidth, vias: usize) -> Self {
        Self {
            bw,
            vias: vias.min(2),
            count: [0; RECORDS],
            recent: Default::default(),
            mean: [0; RECORDS],
            window: [0; RECORDS],
            ctrl_n: 0,
            ctrl_recent: Recent::default(),
            ctrl_mean: 0,
            ctrl_win: 0,
            misses: 0,
        }
    }

    fn ack_window(&self, mean: i64) -> i64 {
        rint(mean as f64 + ack_margin(self.vias))
    }

    /// The peer acknowledged this station's transmission of record `r` after `ticks`.
    pub fn ack(&mut self, ticks: i64, r: Record) {
        let (bw, v, i) = (self.bw, self.vias, r.index());
        let ticks = if r == Record::CONNECT && v > 0 { rint(ticks as f64 + VIA_CONNECT_LAG * v as f64) } else { ticks };
        self.count[i] += 1;
        self.mean[i] = self.recent[i].push(ticks);
        self.misses = 0;
        let base = r.data_level().unwrap_or(0);
        for l in (base + 1)..=bw.levels() {
            if self.count[l] != 0 {
                break;
            }
            let rl = Record::data(l);
            let du = decode_allow(bw, rl) - decode_allow(bw, r);
            let df = frame_ticks(bw, rl) - frame_ticks(bw, r);
            self.mean[l] = self.mean[i] + [du, df + 2 * du, 2 * df + 3 * du][v];
        }
        for rr in [Record::SHORT, Record::START] {
            if self.count[rr.index()] == 0 {
                self.mean[rr.index()] = self.mean[1];
            }
        }
        for l in 1..=Record::START.index() {
            self.window[l] = self.ack_window(self.mean[l]);
        }
        if self.ctrl_win == 0 {
            let fl = (frame_ticks(bw, r) - CODE_GATE) as f64;
            let m = self.mean[i] as f64;
            self.ctrl_win = rint(match v {
                0 => m + ctrl_margin(0),
                1 => m - fl + ctrl_margin(1),
                _ => m - 2.0 * fl + ctrl_margin(2),
            });
        }
    }

    /// The peer answered this station's control frame after `ticks`.
    pub fn ctrl(&mut self, ticks: i64) {
        let (bw, v) = (self.bw, self.vias);
        self.ctrl_n += 1;
        self.ctrl_mean = if self.ctrl_n == 1 { ticks } else { self.ctrl_recent.push(ticks) };
        self.misses = 0;
        self.ctrl_win = rint(self.ctrl_mean as f64 + ctrl_margin(v));
        if self.ctrl_n != 1 {
            return;
        }
        for l in 1..=bw.levels() {
            if self.window[l] != 0 {
                break;
            }
            let rl = Record::data(l);
            let (u, f) = ((decode_allow(bw, rl) - CODE_GATE) as f64, (frame_ticks(bw, rl) - CODE_GATE) as f64);
            self.mean[l] = rint([u, 2.0 * u + f, 3.0 * u + 2.0 * f][v] + self.ctrl_mean as f64);
            self.window[l] = self.ack_window(self.mean[l]);
        }
        for rr in [Record::SHORT, Record::START] {
            if self.window[rr.index()] == 0 {
                self.window[rr.index()] = self.window[1];
            }
        }
    }

    /// A reply did not come.
    pub fn miss(&mut self) {
        self.misses = (self.misses + 1).min(MISS_LIMIT);
    }

    /// The wait for an acknowledgement of a data transmission of `r`.
    pub fn data_window(&self, r: Record) -> i64 {
        let w = match self.window[r.index()] {
            0 => {
                let lr = if r.is_data() || r == Record::SHORT || r == Record::START { Record::data(r.level()) } else { r };
                self.ack_window(decode_allow(self.bw, lr) + UNMEASURED_REPLY)
            }
            w => w,
        };
        w + self.misses * MISS_TICKS
    }

    /// The wait for a reply to a control frame.
    pub fn ctrl_window(&self) -> i64 {
        (if self.ctrl_win == 0 { UNMEASURED_CTRL_WINDOW } else { self.ctrl_win }) + self.misses * MISS_TICKS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(t: &mut Timing, reply: i64) -> bool {
        let ok = reply <= t.ctrl_window();
        if ok {
            t.ctrl(reply);
        } else {
            t.miss();
        }
        ok
    }

    #[test]
    fn relay_margins_and_spans() {
        assert_eq!(ack_margin(0), 250.0);
        assert_eq!(ack_margin(1), 353.553_390_593_273_8);
        assert_eq!(ack_margin(2), 433.012_701_892_219_3);
        assert_eq!(ctrl_margin(0), 75.0);
        assert_eq!(ctrl_margin(1), 433.012_701_892_219_3);
        assert_eq!(ctrl_margin(2), 559.016_994_374_947_4);
        assert_eq!(via_span(0), 246.499_999_999_999_97);
        assert_eq!(via_span(1), 739.499_999_999_999_9);
        assert_eq!(via_span(2), 1_232.499_999_999_999_8);
        assert_eq!([via_gates(1), via_gates(2), via_gates(3)], [80.0, 160.0, 240.0]);
    }

    #[test]
    fn drifting_replies_stay_inside() {
        let mut t = Timing::new(Bandwidth::Wide, 0);
        t.ctrl(372);
        let missed = (0..200).filter(|&k| !exchange(&mut t, 166 + 8 * k)).count();
        assert!(missed <= 2, "{missed}");
    }

    #[test]
    fn a_window_left_behind_widens() {
        let mut t = Timing::new(Bandwidth::Wide, 0);
        t.ctrl(372);
        (0..20).for_each(|_| t.ctrl(200));
        let tries = (0..10).position(|_| exchange(&mut t, 400)).unwrap();
        assert_eq!(tries, 4);
    }
}
