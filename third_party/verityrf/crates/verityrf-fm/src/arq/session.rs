//! The FM ARQ session.
//!
//! The caller sends connect requests (record 0) until the answering station replies with a
//! wide or narrow connect reply; it then grants the first turn (GO). A turn: the sending side
//! sends data transmissions (a start frame, then data levels; one frame, or two once the level
//! has held), each answered by an acknowledgement code that moves the level; when its data is
//! sent it marks the last frame and the receiving side takes the turn with BREAK (or IDLE when
//! a chat link has nothing to say). Repeated requests (REQ) recover lost acknowledgements, NACK
//! a lost transmission, QRT ends the link. Optional digipeaters (up to two) are named in the
//! connect request and stretch every window.

use std::collections::VecDeque;

use crate::control::code::*;
use crate::control::{call_hash, LeadIn, LEAD_ROWS};
use crate::frame::{build_data, parse_data, ConnectFrame, DataFrame, Kind, Trailer};
use crate::level::{Bandwidth, Record};
use crate::modulator::CONNECT_LEAD_IN;

use super::adapt::{
    decide, max_level, payload, steer, queue_hint, queue_hint_text, recommend_level, sender_level_after, step_down,
    Adaptation, Heard, HINT_MAX, SNR_OFFSET_DB,
};
use super::link::{Link, DISC_TIMEOUT_LIMIT, IDLE_POLL, IDLE_POLL_LIMIT};
use super::text::{fill_frame, turn_compresses, START_STATE};
use super::timing::{
    caller_connect_window, receiver_sync_window, reply_backoff, watchdog, Timing, CODE_GATE, DETECT_HOLD,
    FQ_WAIT_REPLIES, IDLE_DATA_WAIT, TICK,
};
use super::{Compression, HostEvent, HostSettings, Time};

/// Extra wait after a reply window before acting on its end (samples).
pub const RX_GRACE: Time = 2400;
const REPEAT_LIMIT: u32 = 100;
/// Extra wait (ticks) after the last connect request before the call is given up: 0.4 s, so
/// the call ends ~4.2 s after the last request starts, where repeats come every ~3.8 s.
const LAST_REQUEST_EXTRA: i64 = 150;
/// The lead report when no lead-in row was heard.
pub const NO_LEAD_HEARD: u8 = LEAD_ROWS as u8 + 1;

#[derive(Clone, Debug)]
pub struct Config {
    pub bw: Bandwidth,
    pub host: HostSettings,
    pub seed: u64,
    /// The protocol's table set.
    pub set: vara_dsp::table_set::TableSet,
}

impl Config {
    pub fn new(bw: Bandwidth, mycall: &str) -> Self {
        Self { bw, host: HostSettings::new(mycall, 10), seed: 1, set: Default::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No link.
    Listen,
    /// The peer's turn: waiting for its data.
    Receiving,
    /// This station asked for the turn (BREAK) or answered a connect: waiting for GO.
    AwaitGo,
    /// Sending connect requests.
    Calling,
    /// This station's turn.
    Sending,
    /// Ending the link.
    Qrt,
    /// This station polled (IDLE): waiting for the peer's answer.
    IdleSent,
    /// A chat link with nothing to send.
    Idle,
    /// After the peer's "FQ": waiting for its QRT.
    FqWait,
}

/// A transmission to make.
#[derive(Clone, Debug, PartialEq)]
pub enum Tx {
    Ctrl { code: u32, lead: usize },
    Data { record: Record, frames: Vec<Vec<u8>>, lead: usize },
}

/// What the receiver should listen for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listen {
    pub bw: Bandwidth,
    /// Data key (0: unkeyed).
    pub key: u32,
    /// The control codebook keys (downstream, upstream), None: no link.
    pub ctrl: Option<(u32, u32)>,
    pub codes: Vec<u32>,
    pub records: Vec<Record>,
    pub nframes: usize,
    pub linked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Tx(Tx),
    Listen(Listen),
    Host(HostEvent),
}

/// A heard control frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtrlIn {
    pub code: u32,
    pub lead_row: u8,
    pub t_end: Time,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameIn {
    pub ok: bool,
    pub bytes: Vec<u8>,
    pub snr_db: f64,
}

/// A heard data transmission.
#[derive(Clone, Debug, PartialEq)]
pub struct DataIn {
    pub record: Record,
    pub frames: Vec<FrameIn>,
    pub t_end: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastTx {
    None,
    Ctrl,
    Req,
    Data(Record),
}

#[derive(Default, Debug)]
struct TxBuf {
    buf: VecDeque<u8>,
    inflight: Vec<usize>,
    states: Vec<u8>,
    state: u8,
    text_turn: Option<bool>,
    last_hint: u8,
}

impl TxBuf {
    /// Drop the acknowledged frames' bytes; returns the queue length after each.
    fn take(&mut self, keep: &[bool]) -> Vec<usize> {
        let inflight = std::mem::take(&mut self.inflight);
        let mut left = Vec::new();
        let mut pos = 0;
        for (i, &n) in inflight.iter().enumerate() {
            if keep.get(i).copied().unwrap_or(false) {
                self.buf.drain(pos..(pos + n).min(self.buf.len()));
                if n > 0 {
                    left.push(self.buf.len());
                }
                if let Some(&s) = self.states.get(i) {
                    self.state = s;
                }
            } else {
                pos += n;
            }
        }
        self.states.clear();
        left
    }
}

impl TxBuf {
    /// Drop the bytes after the frames in flight and `keep` more, up to the last `tail`.
    fn drop_unsent(&mut self, keep: usize, tail: usize) -> usize {
        let held: usize = self.inflight.iter().sum();
        let len = self.buf.len();
        let from = (held + keep).min(len);
        let to = len.saturating_sub(tail).max(from);
        self.buf.drain(from..to);
        to - from
    }
}

struct XorShift(u64);

impl XorShift {
    fn upto(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % (n + 1)
    }
}

pub struct Session {
    out: VecDeque<Output>,
    rng: XorShift,
    transmitting: bool,
    tx_end: Time,
    cfg: Config,
    bw: Bandwidth,
    state: State,
    caller: String,
    answerer: String,
    mycall: String,
    vias: Vec<String>,
    key_down: u32,
    key_up: u32,
    connected: bool,
    registered: bool,
    first_turn: bool,
    level: Record,
    prev_level: Record,
    offer_rx: Option<usize>,
    offer_tx: Option<usize>,
    stays: u32,
    stay_level: Option<usize>,
    /// Data transmissions carry two frames.
    pair_frames: bool,
    adapt: Adaptation,
    nack_run: u32,
    /// The acknowledgement request this exchange uses is `ACK_REQ_1` (else `ACK_REQ_0`); it
    /// alternates with every exchange.
    ack_req_odd: bool,
    last_code: Option<u32>,
    last_tx: LastTx,
    lead: LeadIn,
    heard_row: u8,
    attempts: u32,
    repeats: u32,
    timing: Timing,
    window: Option<i64>,
    qrt_left: u32,
    tx: TxBuf,
    link: Link,
    last_held: usize,
    data_stored: bool,
    /// A level to move the sender toward instead of the level decision (a speed test's
    /// steering; None: the level decision).
    pub steer: Option<usize>,
    /// While steering: each data frame heard, (level, good).
    pub steered: Vec<(usize, bool)>,
    /// The level decision's state as it was when the steering began.
    steer_base: Option<Adaptation>,
}

impl Session {
    pub fn new(cfg: Config) -> Self {
        let mut s = Self::fresh(cfg, VecDeque::new());
        s.announce();
        s
    }

    fn fresh(cfg: Config, out: VecDeque<Output>) -> Self {
        let bw = cfg.bw;
        Self {
            out,
            rng: XorShift(cfg.seed | 1),
            transmitting: false,
            tx_end: 0,
            mycall: cfg.host.primary_call(),
            cfg,
            bw,
            state: State::Listen,
            caller: String::new(),
            answerer: String::new(),
            vias: Vec::new(),
            key_down: 0,
            key_up: 0,
            connected: false,
            registered: true,
            first_turn: false,
            level: Record::START,
            prev_level: Record::START,
            offer_rx: None,
            offer_tx: None,
            stays: 0,
            stay_level: None,
            pair_frames: false,
            adapt: Adaptation::default(),
            nack_run: 0,
            ack_req_odd: false,
            last_code: None,
            last_tx: LastTx::None,
            lead: LeadIn::default(),
            heard_row: NO_LEAD_HEARD,
            attempts: 0,
            repeats: 0,
            timing: Timing::new(bw, 0),
            window: None,
            qrt_left: 0,
            tx: TxBuf::default(),
            link: Link::default(),
            last_held: 0,
            data_stored: false,
            steer: None,
            steered: Vec::new(),
            steer_base: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn level(&self) -> Record {
        self.level
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    pub fn caller(&self) -> &str {
        &self.caller
    }

    pub fn peer(&self) -> &str {
        if self.caller == self.mycall { &self.answerer } else { &self.caller }
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    pub fn pop(&mut self) -> Option<Output> {
        self.out.pop_front()
    }

    pub fn bandwidth(&self) -> Bandwidth {
        self.bw
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.cfg
    }

    /// The data key of the link.
    pub fn key(&self) -> u32 {
        self.key_down
    }

    pub fn vias(&self) -> usize {
        self.vias.len()
    }

    pub fn has_vias(&self) -> bool {
        !self.vias.is_empty()
    }

    pub fn transmitting(&self) -> bool {
        self.transmitting
    }

    /// Bytes waiting to be sent.
    pub fn buffered(&self) -> usize {
        self.tx.buf.len() + self.link.files.len()
    }

    /// Drop everything not yet sent; returns the bytes dropped.
    pub fn clean_tx_buffer(&mut self) -> usize {
        let held: usize = self.tx.inflight.iter().sum();
        let n = self.tx.buf.len().saturating_sub(held) + self.link.files.len();
        self.tx.buf.truncate(held.min(self.tx.buf.len()));
        self.link.files = Default::default();
        n
    }

    /// Drop the queued bytes after the frames in flight and `keep` more, up to the last
    /// `tail` bytes (files queued are not touched); returns the bytes dropped. No `BUFFER`
    /// report follows.
    pub fn drop_unsent(&mut self, keep: usize, tail: usize) -> usize {
        self.tx.drop_unsent(keep, tail)
    }

    /// When `poll` must run next (None while transmitting).
    pub fn next_deadline(&self) -> Option<Time> {
        if self.transmitting { None } else { self.link.next_deadline() }
    }

    fn host(&mut self, e: HostEvent) {
        self.out.push_back(Output::Host(e));
    }

    fn top(&self) -> usize {
        max_level(self.bw, self.registered)
    }

    fn codes(&self) -> &'static [u32] {
        match self.state {
            State::Listen | State::Qrt => &[],
            State::Calling => &[QRT, CONNECT_REPLY_NARROW, CONNECT_REPLY_WIDE],
            State::Receiving if self.data_stored => &[QRT, BREAK, ACK_REQ_0, ACK_REQ_1, IDLE, RELAY_FAILED],
            State::Receiving => {
                &[QRT, BREAK, ACK_REQ_0, ACK_REQ_1, IDLE, RELAY_FAILED, CONNECT_REPLY_NARROW, CONNECT_REPLY_WIDE]
            }
            State::AwaitGo => &[QRT, ACK_REQ_0, ACK_REQ_1, GO_AHEAD, IDLE],
            State::Sending => &[
                ACK_STAY,
                NACK,
                QRT,
                BREAK,
                ACK_UP2,
                ACK_DOWN,
                ACK_UP1,
                ACK_UP3,
                ACK_UP6,
                ACK_SECOND_ONLY,
                ACK_FIRST_ONLY,
                IDLE,
            ],
            State::IdleSent => &[QRT, BREAK, ACK_REQ_0, ACK_REQ_1, NO_TRAFFIC],
            State::Idle => &[QRT, BREAK, IDLE],
            State::FqWait => &[QRT, ACK_REQ_0, ACK_REQ_1],
        }
    }

    fn records(&self) -> Vec<Record> {
        match self.state {
            State::Listen => vec![Record::CONNECT],
            State::AwaitGo if self.first_turn => vec![Record::CONNECT],
            State::Receiving => {
                let top = self.top();
                let mut v: Vec<Record> = [Record::START, Record::SHORT, self.level, self.prev_level, Record::data(1)]
                    .into_iter()
                    .filter(|&r| r == Record::START || r == Record::SHORT || (r.is_data() && r.index() <= top))
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            }
            _ => Vec::new(),
        }
    }

    fn nframes(&self) -> usize {
        if self.pair_frames { 2 } else { 1 }
    }

    fn announce(&mut self) {
        let listening = self.state == State::Listen;
        let l = Listen {
            bw: self.bw,
            key: if listening { 0 } else { self.key_down },
            ctrl: (!listening).then_some((self.key_down, self.key_up)),
            codes: self.codes().to_vec(),
            records: self.records(),
            nframes: if self.state == State::Receiving { self.nframes() } else { 1 },
            linked: self.connected,
        };
        self.out.push_back(Output::Listen(l));
    }

    fn enter(&mut self, s: State) {
        if s != self.state {
            self.ack_req_odd = false;
            self.stays = 0;
            self.pair_frames = false;
            if s == State::Sending {
                self.tx.text_turn = None;
                self.tx.state = START_STATE;
            }
            if s == State::Receiving {
                self.link.rx_compressed = None;
                let start = self.offer_tx.take().map_or(Record::START, Record::data);
                (self.level, self.prev_level) = (start, start);
            }
            self.state = s;
        }
        self.announce();
    }

    fn set_state(&mut self, s: State) {
        self.state = s;
        self.announce();
    }

    /// Back to listening, the output queue kept.
    fn listen(&mut self) {
        let out = std::mem::take(&mut self.out);
        *self = Self::fresh(self.cfg.clone(), out);
        self.announce();
    }

    fn close(&mut self) {
        if self.connected || self.state == State::Calling {
            self.host(HostEvent::Disconnected);
        }
        self.host(HostEvent::CancelPending);
        self.listen();
    }

    fn feed_watchdog(&mut self, now: Time) {
        self.link.watchdog = Some(now + watchdog(self.vias.len()));
    }

    fn send_ctrl(&mut self, code: u32) {
        let req = ACK_REQ.contains(&code);
        if !req {
            self.last_code = Some(code);
        }
        self.last_tx = if req { LastTx::Req } else { LastTx::Ctrl };
        self.transmitting = true;
        (self.link.deadline, self.window, self.link.idle_timer) = (None, None, None);
        let lead = self.lead.rows as usize;
        self.out.push_back(Output::Tx(Tx::Ctrl { code, lead }));
    }

    fn say(&mut self, code: u32, next: State) {
        self.send_ctrl(code);
        self.enter(next);
    }

    fn resend_last(&mut self) {
        self.repeats += 1;
        if let Some(c) = self.last_code {
            self.send_ctrl(c);
        }
    }

    fn wants_qrt(&self) -> bool {
        self.link.wants_qrt(self.tx.buf.len())
    }

    fn qrt(&mut self) {
        self.qrt_left = u32::from(self.vias.is_empty() && self.connected);
        self.send_ctrl(QRT);
        self.set_state(State::Qrt);
    }

    /// Call `remote` (through up to two digipeaters) as `mycall` (None: this station's first call).
    pub fn connect(&mut self, now: Time, mycall: Option<&str>, remote: &str, vias: &[String]) -> bool {
        if self.state != State::Listen || vias.len() > 2 {
            return false;
        }
        self.mycall = mycall.map_or_else(|| self.cfg.host.primary_call(), str::to_string);
        self.caller = self.mycall.clone();
        self.answerer = remote.to_string();
        self.vias = vias.to_vec();
        let down = self.vias.first().map_or(remote, String::as_str).to_string();
        (self.key_down, self.key_up) = (call_hash(&down), call_hash(&self.mycall));
        self.timing = Timing::new(self.bw, self.vias.len());
        self.link.comp = self.cfg.host.compression;
        self.lead.new_session();
        self.attempts = 0;
        self.set_state(State::Calling);
        self.feed_watchdog(now);
        self.send_connect();
        true
    }

    fn send_connect(&mut self) {
        self.attempts += 1;
        let via = |i: usize| self.vias.get(i).cloned().unwrap_or_default();
        let wide = self.cfg.bw == Bandwidth::Wide;
        let mut r = ConnectFrame::connect(&self.caller, &self.answerer, &via(0), &via(1), true, wide);
        r.compression = self.link.comp.bits();
        let Some(bytes) = r.to_bytes() else {
            self.host(HostEvent::Disconnected);
            self.listen();
            return;
        };
        self.host(HostEvent::Unencrypted);
        self.last_tx = LastTx::Data(Record::CONNECT);
        self.transmitting = true;
        (self.link.deadline, self.window) = (None, None);
        self.out.push_back(Output::Tx(Tx::Data { record: Record::CONNECT, frames: vec![bytes], lead: CONNECT_LEAD_IN }));
    }

    /// Data from the host.
    pub fn send(&mut self, now: Time, data: &[u8]) {
        self.link.queue(now, self.connected, data, &mut self.tx.buf);
        self.idle_wake(now);
    }

    fn idle_wake(&mut self, now: Time) {
        if self.state == State::Idle && !self.transmitting && self.link.deadline.is_none() && self.buffered() > 0 {
            self.link.deadline = Some(now.max(self.tx_end + IDLE_DATA_WAIT * TICK));
        }
    }

    /// DISCONNECT: after the queue is sent.
    pub fn disconnect(&mut self, now: Time) {
        if self.buffered() > 0 && self.connected {
            self.link.disc_after_tx = true;
        } else {
            self.abort(now);
        }
        self.disc_wake(now);
    }

    /// ABORT: QRT at the next chance.
    pub fn abort(&mut self, now: Time) {
        if matches!(self.state, State::Listen | State::Qrt) {
            return;
        }
        self.link.disc_now = true;
        self.disc_wake(now);
    }

    fn disc_wake(&mut self, now: Time) {
        if self.transmitting || !self.wants_qrt() {
            return;
        }
        match self.state {
            State::Idle => self.link.deadline = Some(now.max(self.tx_end + IDLE_DATA_WAIT * TICK)),
            State::Receiving => self.link.deadline = Some(now.max(self.sync_end())),
            _ => {}
        }
    }

    fn sync_end(&self) -> Time {
        let (_, hi) = receiver_sync_window(self.bw, self.level, self.vias.len(), self.pair_frames);
        self.tx_end + hi as i64 * TICK
    }

    /// Drop the link with nothing more on the air.
    pub fn drop_link(&mut self) {
        if !matches!(self.state, State::Listen | State::Qrt) {
            self.link.disc_now = true;
            if !self.transmitting {
                self.close();
            }
        }
    }

    /// This station's transmission (and PTT) ended at `now`.
    pub fn on_tx_done(&mut self, now: Time) {
        self.transmitting = false;
        self.tx_end = now;
        let vias = self.vias.len();
        let w = match self.state {
            State::Calling => Some(caller_connect_window(self.bw, vias, false)
                + if self.attempts >= self.cfg.host.retries { LAST_REQUEST_EXTRA } else { 0 }),
            State::Sending => Some(match self.last_tx {
                LastTx::Data(r) => self.timing.data_window(r),
                _ => self.timing.ctrl_window(),
            }),
            State::IdleSent => Some(self.timing.ctrl_window()),
            State::FqWait => Some(FQ_WAIT_REPLIES * self.timing.ctrl_window()),
            State::AwaitGo => {
                let m = self.rng.upto(2) + 1;
                Some(reply_backoff(vias, m))
            }
            State::Receiving if self.wants_qrt() => Some((self.sync_end() - now) / TICK),
            State::Idle if self.wants_qrt() || self.buffered() > 0 => Some(IDLE_DATA_WAIT),
            State::Qrt => {
                if self.qrt_left > 0 {
                    self.qrt_left -= 1;
                    self.send_ctrl(QRT);
                } else {
                    self.close();
                }
                None
            }
            _ => None,
        };
        self.window = w;
        self.link.deadline = w.map(|t| now + t * TICK + RX_GRACE);
    }

    /// Timers.
    pub fn poll(&mut self, now: Time) {
        if self.transmitting {
            return;
        }
        if self.link.watchdog_fired(now) {
            self.host(HostEvent::TimedOut);
            self.close();
            return;
        }
        if self.link.files.due(now) {
            self.link.files.flush(&mut self.tx.buf);
            self.idle_wake(now);
        }
        if let Some(ticks) = self.link.idle_fired(now) {
            if !self.cfg.host.chat && ticks >= IDLE_POLL_LIMIT {
                self.host(HostEvent::Log("idle link closed".into()));
                self.qrt();
            } else {
                self.say(IDLE, State::IdleSent);
            }
            return;
        }
        if !self.link.deadline_fired(now) {
            return;
        }
        self.window = None;
        if self.repeats >= REPEAT_LIMIT {
            self.host(HostEvent::TimedOut);
            self.close();
            return;
        }
        match self.state {
            State::Calling => {
                if self.link.disc_now {
                    self.close();
                } else if self.attempts < self.cfg.host.retries {
                    self.send_connect();
                } else {
                    self.host(HostEvent::UnableToConnect);
                    self.close();
                }
            }
            State::Sending => {
                if self.wants_qrt() {
                    self.link.disc_timeouts += 1;
                    if self.link.disc_timeouts >= DISC_TIMEOUT_LIMIT {
                        self.qrt();
                        return;
                    }
                }
                self.repeats += 1;
                self.timing.miss();
                let a = self.ack_req();
                self.send_ctrl(a);
            }
            State::IdleSent | State::AwaitGo if self.wants_qrt() => self.qrt(),
            State::IdleSent | State::AwaitGo => {
                self.timing.miss();
                self.resend_last();
            }
            State::FqWait => {
                self.host(HostEvent::Disconnected);
                self.host(HostEvent::CancelPending);
                self.listen();
            }
            State::Receiving if self.wants_qrt() => self.qrt(),
            State::Idle if self.wants_qrt() || self.buffered() > 0 => self.say(BREAK, State::AwaitGo),
            _ => {}
        }
    }

    fn ack_req(&self) -> u32 {
        if self.ack_req_odd { ACK_REQ_1 } else { ACK_REQ_0 }
    }

    fn code_ticks(&self, t_end: Time) -> i64 {
        (t_end - self.tx_end).div_euclid(TICK) + DETECT_HOLD
    }

    /// A control frame heard from the peer.
    pub fn on_ctrl(&mut self, now: Time, c: CtrlIn) {
        if self.transmitting || !self.codes().contains(&c.code) {
            return;
        }
        let ticks = self.code_ticks(c.t_end);
        if ticks < CODE_GATE || self.window.is_some_and(|w| ticks > w) {
            return;
        }
        if self.state != State::Calling {
            self.feed_watchdog(now);
        }
        self.heard_row = c.lead_row;
        match self.last_tx {
            LastTx::Data(r) if !(c.code == NACK && !self.vias.is_empty()) => self.timing.ack(ticks, r),
            LastTx::Ctrl if !(self.state == State::Sending && matches!(c.code, BREAK | GO_AHEAD)) => {
                self.timing.ctrl(ticks)
            }
            _ => {}
        }
        if c.code == QRT {
            self.host(HostEvent::QrtReceived);
            self.close();
            return;
        }
        match self.state {
            State::Calling => self.on_connect_reply(now, c.code),
            State::Receiving => self.ctrl_receiving(c.code),
            State::AwaitGo => self.ctrl_await_go(c.code),
            State::Sending => self.ctrl_sending(c.code),
            State::IdleSent => match c.code {
                NO_TRAFFIC if self.wants_qrt() => self.qrt(),
                NO_TRAFFIC if self.buffered() == 0 => {
                    self.repeats = 0;
                    self.enter(State::Idle);
                    self.link.idle_timer = Some(now + IDLE_POLL);
                }
                NO_TRAFFIC => self.say(BREAK, State::AwaitGo),
                BREAK => self.grant(),
                _ => self.resend_last(),
            },
            State::Idle => match c.code {
                IDLE => self.answer_poll(),
                BREAK => self.grant(),
                _ => {}
            },
            State::FqWait => self.resend_last(),
            State::Listen | State::Qrt => {}
        }
    }

    fn grant(&mut self) {
        self.repeats = 0;
        self.say(GO_AHEAD, State::Receiving);
    }

    fn answer_poll(&mut self) {
        self.repeats = 0;
        if self.wants_qrt() || self.buffered() > 0 {
            self.say(BREAK, State::AwaitGo);
        } else {
            self.say(NO_TRAFFIC, State::Idle);
        }
    }

    fn on_connect_reply(&mut self, now: Time, code: u32) {
        if !matches!(code, CONNECT_REPLY_NARROW | CONNECT_REPLY_WIDE) {
            return;
        }
        self.bw = if code == CONNECT_REPLY_WIDE { Bandwidth::Wide } else { Bandwidth::Narrow };
        if self.bw != self.cfg.bw {
            let t = std::mem::replace(&mut self.timing, Timing::new(self.bw, self.vias.len()));
            self.timing.ack(t.mean[Record::CONNECT.index()], Record::CONNECT);
        }
        self.lead.new_session();
        self.connected = true;
        self.link.start_files(&mut self.tx.buf);
        self.feed_watchdog(now);
        self.host(HostEvent::Pending);
        let (caller, answerer, vias, bw) = (self.caller.clone(), self.answerer.clone(), self.vias.clone(), self.bw);
        self.host(HostEvent::Connected { caller, answerer, vias, bw });
        if self.link.disc_now {
            self.qrt();
            return;
        }
        self.grant();
    }

    fn on_connect_request(&mut self, now: Time, bytes: &[u8], snr_db: f64) {
        let Some(r) = ConnectFrame::parse(bytes) else { return };
        if r.kind != Kind::Connect || r.hop as usize != r.vias() {
            return;
        }
        let Some(me) = self.cfg.host.mycalls.iter().find(|c| c.eq_ignore_ascii_case(&r.target)).cloned() else {
            return;
        };
        match self.state {
            State::Listen => {}
            State::AwaitGo if self.first_turn && r.source == self.caller => {
                self.feed_watchdog(now);
                if self.wants_qrt() {
                    self.qrt();
                } else {
                    self.resend_last();
                }
                return;
            }
            _ => return,
        }
        self.mycall = me.clone();
        (self.caller, self.answerer) = (r.source.clone(), me.clone());
        self.vias = [&r.via1, &r.via2].into_iter().filter(|v| !v.is_empty()).cloned().collect();
        let up = self.vias.last().cloned().unwrap_or_else(|| r.source.clone());
        (self.key_down, self.key_up) = (call_hash(&me), call_hash(&up));
        self.registered = r.registered;
        self.link.comp = Compression::from_bits(r.compression);
        self.lead.new_session();
        self.feed_watchdog(now);
        self.host(HostEvent::Unencrypted);
        let sn = if self.vias.is_empty() { snr_db + SNR_OFFSET_DB } else { crate::frame::snr_of_byte(r.chain_snr) };
        self.host(HostEvent::Sn(sn));
        self.host(HostEvent::Pending);
        if !self.vias.is_empty() && !r.registered {
            self.timing = Timing::new(self.cfg.bw, self.vias.len());
            self.qrt();
            return;
        }
        self.bw = if r.wide && self.cfg.bw == Bandwidth::Wide { Bandwidth::Wide } else { Bandwidth::Narrow };
        self.timing = Timing::new(self.bw, self.vias.len());
        self.connected = true;
        self.first_turn = true;
        self.link.start_files(&mut self.tx.buf);
        let (caller, answerer, vias, bw) = (self.caller.clone(), self.answerer.clone(), self.vias.clone(), self.bw);
        self.host(HostEvent::Connected { caller, answerer, vias, bw });
        self.host(HostEvent::Registered(self.registered));
        let reply = if self.bw == Bandwidth::Wide { CONNECT_REPLY_WIDE } else { CONNECT_REPLY_NARROW };
        self.say(reply, State::AwaitGo);
    }

    fn ctrl_await_go(&mut self, code: u32) {
        match code {
            GO_AHEAD => {
                self.repeats = 0;
                if self.wants_qrt() {
                    self.qrt();
                    return;
                }
                if std::mem::take(&mut self.first_turn) {
                    self.start_turn();
                    return;
                }
                let q = self.buffered();
                let vias = !self.vias.is_empty();
                if q == 0 {
                    self.link.idle_ticks = 0;
                    self.say(IDLE, State::IdleSent);
                } else if self.offer_rx.is_some_and(|l| q <= payload(self.bw, Record::data(l), vias)) && q != self.last_held {
                    self.last_held = q;
                    self.send_ctrl(BREAK);
                    self.announce();
                } else {
                    self.start_turn();
                }
            }
            IDLE => self.answer_poll(),
            _ => self.resend_last(),
        }
    }

    fn start_turn(&mut self) {
        self.link.files.flush(&mut self.tx.buf);
        let start = self.offer_rx.take();
        self.enter(State::Sending);
        self.level = start.map_or(Record::START, |l| Record::data(l.min(self.top())));
        self.prev_level = self.level;
        self.offer_tx = if self.link.b2f.fs() { recommend_level(self.bw, &self.adapt, self.registered) } else { None };
        self.transmit();
    }

    fn transmit(&mut self) {
        let (bw, rec, vias) = (self.bw, self.level, !self.vias.is_empty());
        let flen = bw.params(rec).frame_bytes();
        let p = payload(bw, rec, vias);
        let text = self.link.text();
        let nf = self.nframes();
        let level_byte = match (rec, self.offer_tx) {
            (Record::START, Some(l)) => l as u8,
            _ => 0,
        };
        self.tx.buf.make_contiguous();
        self.tx.inflight.clear();
        self.tx.states.clear();
        let mut state = self.tx.state.max(START_STATE);
        let mut pos = 0;
        let mut frames = Vec::with_capacity(nf);
        for i in 0..nf {
            let q = &self.tx.buf.as_slices().0[pos..];
            let rest = q.len();
            let squeeze = text && nf == 1 && rest > p && *self.tx.text_turn.get_or_insert_with(|| turn_compresses(q));
            let (data, take) = if squeeze {
                let e = fill_frame(q, p, state);
                state = e.end_state;
                (e.bytes, e.consumed)
            } else {
                let t = rest.min(p);
                (q[..t].to_vec(), t)
            };
            let after = &q[take..];
            let last = after.is_empty() && (nf == 1 || i == 1);
            let hint = if level_byte != 0 {
                HINT_MAX
            } else if self.tx.text_turn == Some(true) {
                queue_hint_text(bw, rec, after, state, vias)
            } else {
                queue_hint(bw, rec, after.len(), vias)
            };
            let trailer = Trailer { lead_report: self.heard_row, level: level_byte, chain_snr: vias.then_some(0) };
            frames.push(build_data(rec, flen, &data, squeeze, hint, last, trailer));
            self.tx.inflight.push(take);
            self.tx.states.push(state);
            self.tx.last_hint = hint;
            pos += take;
        }
        if rec != Record::START {
            self.offer_tx = None;
        }
        self.last_tx = LastTx::Data(rec);
        self.transmitting = true;
        (self.link.deadline, self.window) = (None, None);
        let lead = self.lead.data_symbols();
        self.out.push_back(Output::Tx(Tx::Data { record: rec, frames, lead }));
    }

    fn compressed_turn(&self) -> bool {
        match self.state {
            State::Sending => self.tx.text_turn == Some(true),
            _ => self.link.rx_compressed == Some(true),
        }
    }

    fn count_frame(&mut self, r: Record) {
        let l = Some(r.level());
        if self.compressed_turn() {
            self.stays = 0;
        } else if l > self.stay_level {
            self.stays = 1;
        } else {
            self.stays += 1;
        }
        self.stay_level = l;
    }

    fn update_pair_frames(&mut self) {
        self.pair_frames = self.vias.is_empty() && self.stays > 1 && !self.compressed_turn();
    }

    fn accept(&mut self, keep: &[bool]) {
        let rec = self.level;
        for i in 0..self.tx.inflight.len() {
            if keep.get(i).copied().unwrap_or(false) {
                self.count_frame(rec);
            } else {
                self.stays = 0;
            }
        }
        for left in self.tx.take(keep) {
            let n = left + self.link.files.len();
            self.host(HostEvent::Buffer(n));
        }
    }

    fn ctrl_sending(&mut self, code: u32) {
        self.ack_req_odd = !self.ack_req_odd;
        self.repeats = 0;
        let was = self.level;
        match code {
            ACK_STAY | ACK_UP2 | ACK_DOWN | ACK_UP1 | ACK_UP3 | ACK_UP6 => self.accept(&[true, true]),
            ACK_SECOND_ONLY => self.accept(&[false, true]),
            ACK_FIRST_ONLY => self.accept(&[true, false]),
            NACK => self.accept(&[]),
            BREAK | IDLE => {
                self.accept(&[true, true]);
                self.link.turn_quit(&mut self.tx.buf);
                if self.wants_qrt() {
                    self.qrt();
                } else if code == BREAK {
                    self.grant();
                } else {
                    self.answer_poll();
                }
                return;
            }
            _ => return,
        }
        if code == NACK && was.level() == 1 {
            self.nack_run += 1;
        } else {
            self.nack_run = 0;
        }
        let h = self.tx.last_hint;
        if matches!(code, ACK_UP2 | ACK_UP1 | ACK_UP3 | ACK_UP6 | ACK_FIRST_ONLY)
            || code == ACK_DOWN && h == 0
            || code == ACK_STAY && h == 2
        {
            self.stays = 0;
        }
        self.prev_level = was;
        let next = sender_level_after(was, code);
        self.level = if next.is_data() { Record::data(next.index().min(self.bw.levels())) } else { next };
        self.update_pair_frames();
        if self.nack_run >= 4 {
            self.host(HostEvent::Log("disconnecting: poor conditions".into()));
            self.qrt();
        } else if self.wants_qrt() {
            self.qrt();
        } else {
            self.transmit();
        }
    }

    fn ctrl_receiving(&mut self, code: u32) {
        match code {
            ACK_REQ_0 | ACK_REQ_1 | RELAY_FAILED if code == self.ack_req() || code == RELAY_FAILED => {
                self.ack_req_odd = !self.ack_req_odd;
                for _ in 0..if code == RELAY_FAILED { 1 } else { self.nframes() } {
                    self.adapt.frame_lost();
                }
                self.stays = 0;
                self.pair_frames = false;
                self.prev_level = self.level;
                self.level = Record::data(step_down(self.level));
                self.send_ctrl(NACK);
                self.announce();
            }
            ACK_REQ_0 | ACK_REQ_1 => self.resend_last(),
            BREAK | CONNECT_REPLY_NARROW | CONNECT_REPLY_WIDE => self.send_ctrl(GO_AHEAD),
            IDLE => self.answer_poll(),
            _ => {}
        }
    }

    /// A data transmission heard.
    pub fn on_data(&mut self, now: Time, d: DataIn) {
        if self.transmitting || d.frames.is_empty() || d.t_end < self.tx_end {
            return;
        }
        if d.record == Record::CONNECT {
            if let Some(f) = d.frames.iter().find(|f| f.ok) {
                self.on_connect_request(now, &f.bytes.clone(), f.snr_db);
            }
            return;
        }
        if self.state != State::Receiving || !self.records().contains(&d.record) {
            return;
        }
        self.feed_watchdog(now);
        if self.wants_qrt() {
            self.qrt();
            return;
        }
        self.receive(d);
    }

    /// The steering begun or ended: the frames the steering's levels lost do not hold the
    /// level decision back after it (its climb block and loss count as they were before).
    fn steer_track(&mut self) {
        match (self.steer.is_some(), self.steer_base.is_some()) {
            (true, false) => self.steer_base = Some(self.adapt.clone()),
            (false, true) => {
                let b = self.steer_base.take().unwrap();
                self.adapt.steering_ended(&b);
            }
            _ => {}
        }
    }

    fn receive(&mut self, d: DataIn) {
        self.steer_track();
        let (rec, vias) = (d.record, !self.vias.is_empty());
        let heard_pair = d.frames.len() == 2;
        let parsed = self.parse_frames(&d);
        if let Some(Some(p)) = parsed.first() {
            self.link.rx_compressed.get_or_insert(p.control.compressed);
        }
        let ok: Vec<bool> = parsed.iter().map(Option::is_some).collect();
        self.data_stored = true;
        self.ack_req_odd = !self.ack_req_odd;
        self.repeats = 0;
        let lastok = ok.iter().rposition(|&o| o);
        let held = self.rx_stats(&d, &parsed, lastok);
        let skip = payload(self.bw, rec, vias);
        for (i, p) in parsed.iter().enumerate() {
            if let Some(p) = p {
                let out = &mut self.out;
                self.link.deliver(&p.data, if i == 1 && !ok[0] { skip } else { 0 },
                                  |b| out.push_back(Output::Host(HostEvent::Data(b))));
            }
        }
        let (Some(li), Some(s)) = (lastok, held) else {
            self.step_back(rec, NACK);
            return;
        };
        let lastf = parsed[li].clone().unwrap();
        if (heard_pair && ok[0] && !ok[1]) || (!heard_pair && self.pair_frames && ok[0]) {
            if !heard_pair {
                self.adapt.frame_lost();
                self.stays = 0;
            }
            self.step_back(rec, ACK_FIRST_ONLY);
            return;
        }
        if lastf.control.last && ok.iter().all(|&o| o) {
            let fq = !heard_pair && !lastf.control.full && lastf.data == b"FQ\r";
            self.end_turn(rec, lastf.trailer.level, fq);
            return;
        }
        let h = Heard { record: rec, hint: lastf.control.hint, complete: ok[0] };
        let dec = self.steer.and_then(|t| steer(self.bw, h, t, s, self.registered))
            .unwrap_or_else(|| decide(self.bw, &self.adapt, h, s, self.registered));
        if dec.stay_reset {
            self.stays = 0;
        }
        self.prev_level = rec;
        self.level = dec.next;
        self.update_pair_frames();
        self.send_ctrl(dec.code);
        self.announce();
    }

    fn parse_frames(&mut self, d: &DataIn) -> Vec<Option<DataFrame>> {
        let vias = !self.vias.is_empty();
        d.frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let mut p = f.ok.then(|| parse_data(d.record, &f.bytes, vias)).flatten()?;
                p.data = self.link.inflate(i == 1, p.control.compressed, std::mem::take(&mut p.data))?;
                Some(p)
            })
            .collect()
    }

    fn rx_stats(&mut self, d: &DataIn, parsed: &[Option<DataFrame>], lastok: Option<usize>) -> Option<f64> {
        let (rec, n) = (d.record, self.bw.levels());
        let mut held = None;
        for (i, p) in parsed.iter().enumerate() {
            match p {
                Some(p) => {
                    if self.steer.is_some() && rec.is_data() {
                        self.steered.push((rec.level(), true));
                    }
                    self.lead.report(p.trailer.lead_report);
                    let snr = d.frames[i].snr_db + SNR_OFFSET_DB;
                    held = Some(self.adapt.frame_ok(snr, rec.level(), n));
                    self.count_frame(rec);
                    if Some(i) == lastok {
                        self.host(HostEvent::Sn(snr));
                    }
                    self.host(HostEvent::RxFrame(rec));
                }
                None => {
                    if self.steer.is_some() && rec.is_data() {
                        self.steered.push((rec.level(), false));
                    }
                    self.adapt.frame_lost();
                    self.stays = 0;
                }
            }
        }
        held
    }

    fn step_back(&mut self, rec: Record, code: u32) {
        self.prev_level = rec;
        self.level = Record::data(step_down(rec));
        self.pair_frames = false;
        self.send_ctrl(code);
        self.announce();
    }

    fn end_turn(&mut self, rec: Record, offer: u8, fq: bool) {
        if rec == Record::START && offer > 0 {
            self.offer_rx = Some((offer as usize).min(self.top()));
        }
        if self.wants_qrt() {
            self.qrt();
            return;
        }
        let code = if self.cfg.host.chat && self.buffered() == 0 { IDLE } else { BREAK };
        self.level = rec;
        if code == IDLE {
            self.link.idle_ticks = 0;
        }
        let next = match code {
            BREAK if fq => State::FqWait,
            BREAK => State::AwaitGo,
            _ => State::IdleSent,
        };
        self.say(code, next);
    }
}

#[cfg(test)]
mod tests {
    use super::TxBuf;

    #[test]
    fn drop_unsent_keeps_inflight_and_tail() {
        let mut t = TxBuf { buf: (0..100u8).collect(), inflight: vec![10, 10], ..Default::default() };
        assert_eq!(t.drop_unsent(5, 3), 72);
        assert_eq!(t.buf.iter().copied().collect::<Vec<_>>(), (0..25u8).chain(97..100).collect::<Vec<_>>());
        // nothing beyond what is kept
        assert_eq!(t.drop_unsent(0, 8), 0);
        let mut t = TxBuf { buf: (0..10u8).collect(), inflight: vec![20], ..Default::default() };
        assert_eq!(t.drop_unsent(0, 0), 0);
        assert_eq!(t.buf.len(), 10);
    }
}
