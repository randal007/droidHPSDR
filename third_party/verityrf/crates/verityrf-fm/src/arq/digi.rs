//! The FM digipeater: a station named as a via in a connect request relays the link. It
//! forwards the request (hop count and chain S/N updated), then every control frame from one
//! side to the other (each side has its own codebook) and every data frame from the sending
//! side (lead report and chain S/N restamped), listening only for the records the link can
//! send next. A failed data frame is answered with RELAY FAILED; the relay ends on QRT or
//! when neither side has been heard for the watchdog time.

use std::collections::VecDeque;

use crate::control::code::*;
use crate::control::{call_hash, LeadIn};
use crate::frame::{snr_byte, snr_of_byte, ConnectFrame, Kind, Trailer, CONNECT_LEN};
use crate::level::{Bandwidth, Record};
use crate::modulator::CONNECT_LEAD_IN;
use crate::rx::receiver::Side;

use super::adapt::SNR_OFFSET_DB;
use super::session::NO_LEAD_HEARD;
use super::timing::watchdog;
use super::{HostEvent, Time};

/// Unanswered requests relayed before the relay gives up.
const POLL_CAP: u32 = 99;

/// A transmission of the relay toward one side.
#[derive(Clone, Debug, PartialEq)]
pub enum DigiTx {
    Ctrl { code: u32, lead: usize, side: Side },
    Data { record: Record, frame: Vec<u8>, lead: usize, side: Side },
}

/// The control codes to hear from one side and its codebook keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CtrlListen {
    pub key_down: u32,
    pub key_up: u32,
    pub codes: Vec<u32>,
}

/// What the receiver should listen for while relaying.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DigiListen {
    pub bw: Bandwidth,
    pub data_key: u32,
    pub records: Vec<Record>,
    pub ctrl: [CtrlListen; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub enum DigiOutput {
    Tx(DigiTx),
    Listen(DigiListen),
    Host(HostEvent),
    /// The relay has ended.
    Done,
}

pub struct Digi {
    call: String,
    own_bw: Bandwidth,
    active: bool,
    path: String,
    keys: [(u32, u32); 2],
    lead: [LeadIn; 2],
    heard: [u8; 2],
    data_side: Side,
    link_up: bool,
    linked: bool,
    bw: Bandwidth,
    mask: Vec<Record>,
    last_level: usize,
    expected: usize,
    nack_run: usize,
    offer: Option<usize>,
    polls: u32,
    interval: Time,
    deadline: Option<Time>,
    quitting: bool,
    out: VecDeque<DigiOutput>,
}

/// The chain S/N byte after this hop.
fn snr_in(snr_db: f64, chain: u8) -> u8 {
    let s = snr_db + SNR_OFFSET_DB;
    snr_byte(if chain != 0 { s.min(snr_of_byte(chain)) } else { s })
}

impl Digi {
    pub fn new(call: &str, bw: Bandwidth) -> Self {
        Self {
            call: call.to_ascii_uppercase(),
            own_bw: bw,
            active: false,
            path: String::new(),
            keys: [(0, 0); 2],
            lead: [LeadIn::default(), LeadIn::default()],
            heard: [NO_LEAD_HEARD; 2],
            data_side: Side::Target,
            link_up: false,
            linked: false,
            bw,
            mask: Vec::new(),
            last_level: 1,
            expected: 1,
            nack_run: 0,
            offer: None,
            polls: 0,
            interval: watchdog(1),
            deadline: None,
            quitting: false,
            out: VecDeque::new(),
        }
    }

    pub fn call(&self) -> &str {
        &self.call
    }

    pub fn set_call(&mut self, call: &str) {
        self.call = call.to_ascii_uppercase();
    }

    pub fn set_bandwidth(&mut self, bw: Bandwidth) {
        self.own_bw = bw;
        if !self.active {
            self.bw = bw;
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn bandwidth(&self) -> Bandwidth {
        self.bw
    }

    pub fn key(&self, side: Side) -> u32 {
        self.keys[side.idx()].0
    }

    pub fn data_key(&self) -> u32 {
        self.key(self.data_side)
    }

    pub fn next_deadline(&self) -> Option<Time> {
        self.deadline
    }

    pub fn pop(&mut self) -> Option<DigiOutput> {
        self.out.pop_front()
    }

    fn log(&mut self, s: String) {
        self.out.push_back(DigiOutput::Host(HostEvent::Log(s)));
    }

    fn restart(&mut self, now: Time) {
        self.deadline = Some(now + self.interval);
    }

    /// A connect request heard; true when it names this station as its next hop (and is relayed).
    pub fn on_connect(&mut self, now: Time, bytes: &[u8], snr_db: f64) -> bool {
        if self.call.is_empty() || bytes.len() != CONNECT_LEN {
            return false;
        }
        let Some(r) = ConnectFrame::parse(bytes) else { return false };
        if r.kind != Kind::Connect {
            return false;
        }
        let eq = |a: &str, b: &str| !a.is_empty() && a.eq_ignore_ascii_case(b);
        if eq(&r.via1, &r.source) || eq(&r.via2, &r.source) || eq(&r.via1, &r.target) || eq(&r.via2, &r.target)
            || eq(&r.via1, &r.via2)
        {
            return false;
        }
        let hop = if eq(&r.via1, &self.call) && r.hop == 0 {
            1
        } else if eq(&r.via2, &self.call) && r.hop == 1 {
            2
        } else {
            return false;
        };
        self.keys = if hop == 1 {
            let next = if r.via2.is_empty() { &r.target } else { &r.via2 };
            [(call_hash(&self.call), call_hash(&r.source)), (call_hash(next), call_hash(&r.via1))]
        } else {
            [(call_hash(&self.call), call_hash(&r.via1)), (call_hash(&r.target), call_hash(&r.via2))]
        };
        self.interval = watchdog(if hop == 1 && r.via2.is_empty() { 1 } else { 2 });
        let fresh = !self.active;
        self.active = true;
        self.restart(now);
        if fresh {
            self.lead = [LeadIn::default(), LeadIn::default()];
            self.heard = [NO_LEAD_HEARD; 2];
            (self.link_up, self.linked, self.quitting, self.polls) = (false, false, false, 0);
            (self.last_level, self.expected, self.nack_run, self.offer) = (1, 1, 0, None);
            self.bw = self.own_bw;
            let vias: Vec<&str> = [&r.via1, &r.via2].into_iter().filter(|v| !v.is_empty()).map(String::as_str).collect();
            self.path = format!("{} <-> {} <-> {}", r.source, vias.join(" <-> "), r.target);
            self.out.push_back(DigiOutput::Host(HostEvent::Pending));
            self.log(format!("digipeater: starting {}", self.path));
        }
        let fwd = ConnectFrame {
            hop,
            wide: self.own_bw == Bandwidth::Wide && r.wide,
            chain_snr: snr_in(snr_db, r.chain_snr),
            ..r
        };
        let f = fwd.restamp(bytes);
        self.data_side = Side::Target;
        self.set_mask(Vec::new());
        self.out.push_back(DigiOutput::Tx(DigiTx::Data { record: Record::CONNECT, frame: f, lead: CONNECT_LEAD_IN,
                                                         side: Side::Target }));
        self.announce();
        true
    }

    /// Something of the link was heard (keeps the relay alive).
    pub fn on_sync(&mut self, now: Time) {
        if self.active {
            self.restart(now);
        }
    }

    /// A data frame from the sending side (`ok`: CRC good).
    pub fn on_data(&mut self, now: Time, r: Record, ok: bool, bytes: &[u8], snr_db: f64) {
        if !self.active || self.quitting || r == Record::CONNECT {
            return;
        }
        self.restart(now);
        let (from, to) = (self.data_side, self.data_side.other());
        if !ok {
            self.log(format!("digipeater: rec{r} from side {} failed", from.idx()));
            self.send_ctrl(RELAY_FAILED, to);
            return;
        }
        let Some(mut t) = Trailer::read(r, bytes, true) else { return };
        let Some(chain) = t.chain_snr else { return };
        self.lead[from.idx()].report(t.lead_report);
        t.lead_report = self.heard[to.idx()];
        if r == Record::START {
            self.offer = Some(t.level as usize).filter(|&l| l != 0);
        }
        t.chain_snr = Some(snr_in(snr_db, chain));
        let Some(f) = t.restamp(r, bytes) else { return };
        self.mask_after_frame(r);
        let lead = self.lead[to.idx()].data_symbols();
        self.out.push_back(DigiOutput::Tx(DigiTx::Data { record: r, frame: f, lead, side: to }));
        self.announce();
    }

    /// A control frame from `side`.
    pub fn on_ctrl(&mut self, now: Time, code: u32, lead_row: u8, side: Side) {
        if !self.active || self.quitting || !self.codes(side).contains(&code) {
            return;
        }
        self.restart(now);
        self.heard[side.idx()] = lead_row;
        let to = side.other();
        if code == QRT {
            self.out.push_back(DigiOutput::Host(HostEvent::QrtReceived));
        }
        if ACK_REQ.contains(&code) {
            self.polls += 1;
            if self.polls > POLL_CAP {
                self.end(true);
                return;
            }
        } else {
            self.polls = 0;
        }
        if side == Side::Source && code == GO_AHEAD {
            self.link_up = true;
        }
        self.mask_after_code(code);
        if side == Side::Target && matches!(code, CONNECT_REPLY_NARROW | CONNECT_REPLY_WIDE) {
            if !self.linked {
                self.log(format!("digipeater: relaying {}", self.path));
            }
            self.linked = true;
            self.bw = if code == CONNECT_REPLY_WIDE { Bandwidth::Wide } else { Bandwidth::Narrow };
        }
        self.send_ctrl(code, to);
        if code == BREAK {
            self.data_side = side;
        }
        if code == QRT {
            self.quitting = true;
        }
        self.announce();
    }

    pub fn on_tx_done(&mut self) {
        if self.quitting {
            self.end(false);
        }
    }

    pub fn poll(&mut self, now: Time) {
        if self.deadline.is_some_and(|d| d <= now) {
            self.end(true);
        }
    }

    pub fn abort(&mut self) {
        if self.active {
            self.end(false);
        }
    }

    fn end(&mut self, timeout: bool) {
        if self.linked {
            self.log(format!("digipeater: ended{}", if timeout { " (timeout)" } else { "" }));
        }
        self.active = false;
        self.deadline = None;
        self.quitting = false;
        self.bw = self.own_bw;
        self.keys = [(0, 0); 2];
        self.out.push_back(DigiOutput::Host(HostEvent::CancelPending));
        self.out.push_back(DigiOutput::Done);
    }

    fn send_ctrl(&mut self, code: u32, side: Side) {
        let lead = self.lead[side.idx()].rows as usize;
        self.out.push_back(DigiOutput::Tx(DigiTx::Ctrl { code, lead, side }));
    }

    fn codes(&self, side: Side) -> &'static [u32] {
        const DATA: [u32; 9] = [QRT, BREAK, ACK_REQ_0, ACK_REQ_1, IDLE, NO_TRAFFIC, RELAY_FAILED, CONNECT_REPLY_NARROW,
                                CONNECT_REPLY_WIDE];
        const ACKS: [u32; 17] = [ACK_STAY, NACK, QRT, BREAK, ACK_UP2, ACK_DOWN, ACK_UP1, ACK_UP3, ACK_UP6, ACK_SECOND_ONLY,
                                 ACK_FIRST_ONLY, ACK_REQ_0, ACK_REQ_1, GO_AHEAD, IDLE, NO_TRAFFIC, RELAY_FAILED];
        if side != self.data_side {
            &ACKS
        } else if self.data_side == Side::Target {
            &DATA
        } else {
            &DATA[..7]
        }
    }

    fn at(&self, l: usize) -> Vec<Record> {
        let l = l.clamp(1, self.bw.levels());
        if l == 1 { vec![Record::data(1), Record::SHORT] } else { vec![Record::data(l)] }
    }

    fn mask_after_frame(&mut self, r: Record) {
        let l = r.data_level().filter(|&l| l <= self.bw.levels()).unwrap_or(1);
        self.last_level = l;
        self.nack_run = 0;
        if r != Record::START {
            self.offer = None;
        }
        self.set_mask(self.at(l));
    }

    fn mask_after_code(&mut self, code: u32) {
        let l = self.last_level;
        let m = match code {
            ACK_STAY => {
                self.expected = self.last_level;
                self.at(l)
            }
            ACK_UP1 => self.at(l + 1),
            ACK_UP2 => self.at(l + 2),
            ACK_UP3 => self.at(l + 3),
            ACK_UP6 => self.at(l + 6),
            ACK_DOWN => self.at(l.saturating_sub(1).max(1)),
            GO_AHEAD => {
                self.expected = 1;
                self.offer.map_or_else(|| vec![Record::START], |l| self.at(l))
            }
            NACK => {
                let e = self.expected;
                let m = if e >= 2 {
                    let lo = e.saturating_sub(2 + self.nack_run).max(1);
                    (lo..e).flat_map(|l| self.at(l)).collect()
                } else {
                    self.at(1)
                };
                self.nack_run += 1;
                m
            }
            _ => Vec::new(),
        };
        self.set_mask(m);
    }

    fn set_mask(&mut self, mut m: Vec<Record>) {
        if !self.link_up {
            m.push(Record::CONNECT);
        }
        m.sort_unstable();
        m.dedup();
        self.mask = m;
    }

    fn announce(&mut self) {
        let ctrl = Side::BOTH.map(|s| {
            let (key_down, key_up) = self.keys[s.idx()];
            CtrlListen { key_down, key_up, codes: self.codes(s).to_vec() }
        });
        self.out.push_back(DigiOutput::Listen(DigiListen { bw: self.bw, data_key: self.data_key(), records: self.mask.clone(), ctrl }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{build_data, parse_data};

    fn connect(src: &str, via1: &str, via2: &str, dst: &str, hop: u8) -> Vec<u8> {
        let mut r = ConnectFrame::connect(src, dst, via1, via2, true, false);
        r.hop = hop;
        r.to_bytes().unwrap()
    }

    fn drain(d: &mut Digi) -> Vec<DigiOutput> {
        std::iter::from_fn(|| d.pop()).collect()
    }

    fn txs(o: &[DigiOutput]) -> Vec<DigiTx> {
        o.iter().filter_map(|x| if let DigiOutput::Tx(t) = x { Some(t.clone()) } else { None }).collect()
    }

    #[test]
    fn forwards_request_with_hop_and_keys() {
        let mut d = Digi::new("N2CALL", Bandwidth::Narrow);
        assert!(d.on_connect(0, &connect("N0CALL", "N2CALL", "", "N1CALL", 0), 20.0));
        let t = txs(&drain(&mut d));
        let DigiTx::Data { record, frame, side: Side::Target, .. } = &t[0] else { panic!("{t:?}") };
        assert_eq!(*record, Record::CONNECT);
        let r = ConnectFrame::parse(frame).unwrap();
        assert_eq!((r.hop, r.source.as_str(), r.target.as_str()), (1, "N0CALL", "N1CALL"));
        assert_eq!(d.key(Side::Source), call_hash("N2CALL"));
        assert_eq!(d.key(Side::Target), call_hash("N1CALL"));
        let mut v2 = Digi::new("N2CALL-3", Bandwidth::Narrow);
        assert!(!v2.on_connect(0, &connect("N0CALL", "N2CALL", "N2CALL-3", "N1CALL", 0), 20.0));
        assert!(v2.on_connect(0, &connect("N0CALL", "N2CALL", "N2CALL-3", "N1CALL", 1), 20.0));
    }

    #[test]
    fn relays_codes_and_data() {
        let mut d = Digi::new("N2CALL", Bandwidth::Narrow);
        d.on_connect(0, &connect("N0CALL", "N2CALL", "", "N1CALL", 0), 20.0);
        drain(&mut d);
        d.on_ctrl(1, CONNECT_REPLY_NARROW, 1, Side::Target);
        assert_eq!(txs(&drain(&mut d)), vec![DigiTx::Ctrl { code: 23, lead: 28, side: Side::Source }]);
        d.on_ctrl(2, GO_AHEAD, 28, Side::Source);
        let o = drain(&mut d);
        let Some(DigiOutput::Listen(l)) = o.last() else { panic!() };
        assert_eq!((l.records.clone(), l.data_key), (vec![Record::START], call_hash("N1CALL")));
        let len = Bandwidth::Narrow.params(Record::START).frame_bytes();
        let f = build_data(Record::START, len, b"hello", false, 3, false, Trailer { lead_report: 5, level: 4, chain_snr: Some(0) });
        d.on_data(3, Record::START, true, &f, 15.0);
        let t = txs(&drain(&mut d));
        let DigiTx::Data { frame, side: Side::Source, .. } = &t[0] else { panic!("{t:?}") };
        assert_eq!(parse_data(Record::START, frame, true).unwrap().data, b"hello");
        d.on_data(4, Record::START, false, &[], 0.0);
        assert_eq!(txs(&drain(&mut d)), vec![DigiTx::Ctrl { code: RELAY_FAILED, lead: 28, side: Side::Source }]);
        d.on_ctrl(8, QRT, 28, Side::Target);
        drain(&mut d);
        d.on_tx_done();
        assert!(!d.active());
    }
}
