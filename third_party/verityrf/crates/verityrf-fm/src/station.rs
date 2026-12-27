//! An FM station without I/O: the receiver and the session joined, on one sample clock (the
//! input stream's 48 kHz sample index). The host feeds input blocks, takes the transmissions
//! to play ([`TxJob`]: audio and the earliest input-clock sample it may start at) and reports
//! where each one played; it gets [`Report`]s back.

use std::collections::VecDeque;

use crate::arq::digi::{Digi, DigiListen, DigiOutput, DigiTx};
use crate::arq::{self, Config, CtrlIn, DataIn, FrameIn, HostEvent, Listen, Output, Session, State, Time, Tx};
use crate::control::{code, Codebook};
use crate::frame::parse_data;
use crate::level::{Bandwidth, Record};
use crate::modulator::{quantise, Modulator, SYMBOL};
use crate::rx::receiver::{Event, Receiver, Side, Transmission};
use crate::rx::sense::{ChannelSense, SenseView, Sensitivity};

/// Samples after a heard transmission's end before this station's may start.
pub const DEFAULT_GAP: Time = 4000;
/// Samples added to the gap before the answer to a connect request: a request is answered
/// ~0.26 s after its end (other replies ~0.09 s after what they answer), which leaves the
/// calling station's radio time to switch from its long request to receive.
pub const CONNECT_REPLY_EXTRA: Time = 7680;
/// Silence between the frames of a broadcast.
pub const FRAGMENT_GAP: usize = 480;
/// The data tail is this many symbols ...
const TAIL_SYMBOLS: usize = 45;
/// ... less 200 blocks of 256 samples.
const TAIL_LESS: usize = 200 * 256;
/// Silence after a data transmission before the transmitter is released (640 samples).
pub const DATA_TAIL: usize = TAIL_SYMBOLS * SYMBOL - TAIL_LESS;
/// Samples after the receiver last heard a frame during which the channel counts as busy.
pub const HEARD_HOLD: Time = 24_000;

/// What the station tells the host side.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Host(HostEvent),
    /// A transmission or reception of a record: level and net bit rate.
    Bitrate { level: usize, bps: u32, tx: bool },
    /// A control frame sent or heard.
    Ctrl { code: u32, tx: bool },
    /// A data frame heard: record, CRC good, S/N dB, equalised cells, and the time at its
    /// start and end that carried no signal (`rx::ofdm::FrameRx::edges`).
    Frame { record: Record, ok: bool, snr_db: f64, cells: Vec<num_complex::Complex64>, edges: Option<(f64, f64)> },
    /// A KISS broadcast message heard (the air message's bytes).
    Kiss(Vec<u8>),
    Trace(String),
}

/// What a transmission is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Session,
    Broadcast,
    Digi,
}

/// A transmission for the host to play.
#[derive(Clone, Debug)]
pub struct TxJob {
    pub audio: Vec<f32>,
    /// Silence after the audio before the transmitter is released (samples).
    pub tail: usize,
    /// Input-clock sample the audio may start at, at the earliest.
    pub earliest: Time,
    pub what: String,
    pub kind: JobKind,
}

pub struct Station {
    session: Session,
    rx: Receiver,
    sense: ChannelSense,
    /// The receiver's last frame or control frame (any station), station time.
    heard_at: Option<Time>,
    cb: Option<Codebook>,
    /// The protocol's table set.
    set: vara_dsp::table_set::TableSet,
    listen: Option<Listen>,
    listen_on: bool,
    now: Time,
    pending: Vec<u8>,
    hold_until: Time,
    jobs: VecDeque<TxJob>,
    outstanding: usize,
    in_flight: VecDeque<JobKind>,
    /// KISS broadcast messages waiting for a clear channel.
    bcast: VecDeque<Vec<u8>>,
    reasm: crate::broadcast::Reassembler,
    digi: Digi,
    digi_cb: [Option<Codebook>; 2],
    /// Listen for broadcasts while there is no link.
    pub kiss_rx: bool,
    /// The channel is busy (broadcasts wait).
    pub channel_busy: bool,
    reports: VecDeque<Report>,
    pub drive_db: f64,
    pub gap: Time,
    /// Samples from the end of this station's audio to the transmitter's release (the reply window
    /// starts there).
    pub ptt_tail: Time,
    rng: u64,
}

impl Station {
    pub fn new(cfg: Config) -> Self {
        crate::tables::warm();
        let bw = cfg.bw;
        let set = cfg.set;
        let rng = cfg.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut s = Self {
            session: Session::new(cfg),
            rx: Receiver::with_set(bw, 0, &[Record::CONNECT], 1, set),
            sense: ChannelSense::new(bw),
            heard_at: None,
            cb: None,
            set,
            listen: None,
            listen_on: true,
            now: 0,
            pending: Vec::new(),
            hold_until: 0,
            jobs: VecDeque::new(),
            outstanding: 0,
            in_flight: VecDeque::new(),
            bcast: VecDeque::new(),
            reasm: Default::default(),
            digi: Digi::new("", bw),
            digi_cb: [None, None],
            kiss_rx: false,
            channel_busy: false,
            reports: VecDeque::new(),
            drive_db: -5.0,
            gap: DEFAULT_GAP,
            ptt_tail: 0,
            rng,
        };
        s.drain();
        s
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn state(&self) -> State {
        self.session.state()
    }

    pub fn now(&self) -> Time {
        self.now
    }

    /// The receiver's 6 kHz stream.
    pub fn receiver(&self) -> &Receiver {
        &self.rx
    }

    /// No link, nothing queued to play.
    pub fn idle(&self) -> bool {
        self.session.state() == State::Listen && self.jobs.is_empty() && self.outstanding == 0 && !self.digi.active()
    }

    /// A KISS broadcast is queued to go out.
    pub fn broadcast_queued(&self) -> bool {
        !self.bcast.is_empty()
    }

    /// Relaying a link as its digipeater.
    pub fn digipeating(&self) -> bool {
        self.digi.active()
    }

    /// Digipeat links that name `call` as a via ("" off).
    pub fn set_digipeater(&mut self, call: &str) {
        if self.digi.call() == call.to_ascii_uppercase() {
            return;
        }
        self.digi.set_call(call);
        if let Some(l) = self.listen.clone() {
            self.apply(l);
        }
    }

    /// Bytes written by the host and not yet sent.
    pub fn buffered(&self) -> usize {
        self.pending.len() + self.session.buffered()
    }

    pub fn pop(&mut self) -> Option<Report> {
        self.reports.pop_front()
    }

    /// The next transmission to play.
    pub fn take_job(&mut self) -> Option<TxJob> {
        let j = self.jobs.pop_front()?;
        self.outstanding += 1;
        self.in_flight.push_back(j.kind);
        Some(j)
    }

    /// A transmission played at input-clock samples `start..end`.
    pub fn tx_done(&mut self, start: Time, end: Time) {
        self.outstanding = self.outstanding.saturating_sub(1);
        let kind = self.in_flight.pop_front().unwrap_or(JobKind::Session);
        self.rx.mute(start, end);
        self.rx.mark_tx_end(end);
        if kind == JobKind::Digi {
            self.digi.on_tx_done();
        } else if kind == JobKind::Broadcast {
            self.reports.push_back(Report::Host(HostEvent::CancelPending));
            self.hold_until = self.hold_until.max(end + self.gap);
            if let Some(l) = self.listen.clone() {
                self.apply(l);
            }
        } else if self.outstanding == 0 && self.jobs.is_empty() {
            self.session.on_tx_done(end + self.ptt_tail);
        }
        self.drain();
    }

    fn rand(&mut self, n: u32) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        ((self.rng >> 11) % n.max(1) as u64) as u32
    }

    /// Feed input samples (from the current input-clock position on).
    pub fn process(&mut self, input: &[f64]) {
        let n = input.len() as Time;
        let ev = if self.outstanding > 0 || !self.jobs.is_empty() {
            self.rx.feed(&vec![0.0; input.len()])
        } else {
            self.rx.feed(input)
        };
        self.sense.set_bandwidth(self.rx.bw);
        self.sense.update(self.rx.stream());
        self.now += n;
        if !ev.is_empty() {
            self.heard_at = Some(self.now);
        }
        for e in ev {
            self.on_event(e);
        }
        if self.session.next_deadline().is_some_and(|d| d <= self.now) {
            self.session.poll(self.now);
        }
        if self.digi.next_deadline().is_some_and(|d| d <= self.now) {
            self.digi.poll(self.now);
        }
        self.drain();
        self.send_broadcast();
    }

    /// Another station is on the air: the channel sense calls it busy, or the receiver heard
    /// a frame within the last [`HEARD_HOLD`] samples.
    pub fn signal(&self) -> bool {
        self.sense.busy() || self.heard_at.is_some_and(|t| self.now - t < HEARD_HOLD)
    }

    /// The station time before which this station will not transmit, as far as is known now:
    /// the second frame of the other station's pair is still on the air (no reply before it is
    /// in) and no session timer is due sooner. None: not known, or a transmission is queued or
    /// playing.
    pub fn no_tx_before(&self) -> Option<Time> {
        if !self.jobs.is_empty() || self.outstanding > 0 || self.digi.active() {
            return None;
        }
        let rx = self.rx.frame_until()?;
        let t = self.session.next_deadline().map_or(rx, |d| d.min(rx));
        (t > self.now).then_some(t)
    }

    /// The receiver heard a frame within the last [`HEARD_HOLD`] samples.
    pub fn frame_heard(&self) -> bool {
        self.heard_at.is_some_and(|t| self.now - t < HEARD_HOLD)
    }

    /// What the channel sense sees now.
    pub fn sense(&self) -> SenseView {
        self.sense.view()
    }

    pub fn busy_sensitivity(&self) -> Sensitivity {
        self.sense.sensitivity()
    }

    pub fn set_busy_sensitivity(&mut self, s: Sensitivity) {
        if s != self.sense.sensitivity() {
            self.sense.set_sensitivity(s);
        }
    }

    /// Queue a KISS broadcast (the air message's bytes); false: too long.
    pub fn broadcast(&mut self, msg: Vec<u8>) -> bool {
        if crate::broadcast::frames(self.session.config().bw, &msg).is_none() {
            return false;
        }
        self.bcast.push_back(msg);
        true
    }

    fn send_broadcast(&mut self) {
        if self.session.state() != State::Listen || !self.jobs.is_empty() || self.outstanding > 0
            || self.channel_busy || self.now < self.hold_until || self.bcast.is_empty() {
            return;
        }
        let msg = self.bcast.pop_front().unwrap();
        let bw = self.session.config().bw;
        let Some(frames) = crate::broadcast::frames(bw, &msg) else { return };
        let bps = bw.params(Record::BROADCAST).net_bps().round_ties_even() as u32;
        self.reports.push_back(Report::Host(HostEvent::Pending));
        let mut audio = Vec::new();
        let n = frames.len();
        for (i, f) in frames.iter().enumerate() {
            self.reports.push_back(Report::Bitrate { level: 1, bps, tx: true });
            let nc = bw.params(Record::BROADCAST).nc();
            let draws: Vec<u32> = (0..crate::modulator::BROADCAST_LEAD_IN * nc).map(|_| self.rand(u32::MAX)).collect();
            let mut it = draws.into_iter();
            let x = Modulator::with_set(bw, self.set).transmission(Record::BROADCAST, 0, &[f.as_slice()], crate::modulator::BROADCAST_LEAD_IN,
                                                    self.drive_db, &mut |m| it.next().unwrap_or(0) % m);
            audio.extend(x.iter().map(|&v| quantise(v) as f32));
            if i + 1 < n {
                audio.extend(std::iter::repeat_n(0.0, FRAGMENT_GAP));
            }
        }
        let what = format!("tx broadcast {} bytes in {n} frames", msg.len());
        self.reports.push_back(Report::Trace(what.clone()));
        self.jobs.push_back(TxJob { audio, tail: DATA_TAIL, earliest: self.now, what, kind: JobKind::Broadcast });
    }

    // --- host requests ------------------------------------------------------------------

    pub fn connect(&mut self, mycall: &str, remote: &str, vias: &[String]) -> bool {
        if self.session.state() != State::Listen || !self.jobs.is_empty() || self.outstanding > 0 || self.digi.active() {
            return false;
        }
        let ok = self.session.connect(self.now, Some(mycall), remote, vias);
        self.drain();
        ok
    }

    pub fn send(&mut self, data: &[u8]) {
        if self.session.state() == State::Listen {
            self.pending.extend_from_slice(data);
            return;
        }
        let now = self.now;
        self.session.send(now, data);
        self.drain();
    }

    pub fn disconnect(&mut self) {
        let now = self.now;
        self.session.disconnect(now);
        self.drain();
    }

    pub fn abort(&mut self) {
        let now = self.now;
        self.session.abort(now);
        self.drain();
    }

    pub fn drop_link(&mut self) {
        self.session.drop_link();
        self.drain();
    }

    /// Drop the link's queued data after the frames in flight and `keep` bytes more, up to
    /// the last `tail` bytes; returns the bytes dropped.
    pub fn drop_unsent(&mut self, keep: usize, tail: usize) -> usize {
        self.session.drop_unsent(keep, tail)
    }

    /// Drop unsent data; returns the bytes dropped.
    pub fn clean_tx_buffer(&mut self) -> usize {
        let n = self.pending.len() + self.session.clean_tx_buffer();
        self.pending.clear();
        n
    }

    /// Hear KISS broadcasts while there is no link.
    pub fn set_kiss_rx(&mut self, on: bool) {
        self.kiss_rx = on;
        if let Some(l) = self.listen.clone() {
            self.apply(l);
        }
    }

    /// LISTEN ON/OFF: answer connect requests or not.
    pub fn set_listen(&mut self, on: bool) {
        self.listen_on = on;
        if let Some(l) = self.listen.clone() {
            self.apply(l);
        }
    }

    /// Change the host settings (calls, chat, compression, registration, retries, bandwidth).
    pub fn configure(&mut self, f: impl Fn(&mut Config)) {
        f(self.session.config_mut());
        self.digi.set_bandwidth(self.session.config().bw);
        if self.session.state() == State::Listen && self.jobs.is_empty() && self.outstanding == 0 && !self.digi.active() {
            let cfg = self.session.config().clone();
            self.session = Session::new(cfg);
            self.drain();
        }
    }

    /// A level for the receive side to move the sender toward (None: its own decision), and
    /// the data frames heard while it is set, (level, good).
    pub fn steer(&mut self, target: Option<usize>) -> Vec<(usize, bool)> {
        self.session.steer = target;
        std::mem::take(&mut self.session.steered)
    }

    pub fn config(&self) -> &Config {
        self.session.config()
    }

    // --- internals ----------------------------------------------------------------------

    fn apply(&mut self, l: Listen) {
        if self.digi.active() {
            self.listen = Some(l);
            return;
        }
        self.rx.set_bandwidth(l.bw);
        self.rx.set_key(l.key);
        let answering = self.listen_on || l.linked || self.session.state() != State::Listen;
        let mut records = if answering { l.records.clone() } else { Vec::new() };
        if self.kiss_rx && self.session.state() == State::Listen && self.jobs.is_empty() && self.outstanding == 0 {
            records.push(Record::BROADCAST);
        }
        if !self.digi.call().is_empty() && self.session.state() == State::Listen && !records.contains(&Record::CONNECT) {
            records.push(Record::CONNECT);
        }
        self.rx.expect(&records, Some(l.nframes));
        self.cb = l.ctrl.map(|(d, u)| Codebook::new_in(d, u, self.set));
        match &self.cb {
            Some(cb) if !l.codes.is_empty() => self.rx.set_ctrl(Side::Source, Some(cb.clone()), &l.codes),
            _ => self.rx.set_ctrl(Side::Source, None, &[]),
        }
        self.listen = Some(l);
    }

    fn on_event(&mut self, e: Event) {
        let now = self.now;
        match e {
            Event::Ctrl(c) => {
                let t_end = c.t_end48();
                self.hold_until = self.hold_until.max(t_end + self.gap);
                if self.digi.active() {
                    self.reports.push_back(Report::Trace(format!("rx {} (c{}) side {} digipeating",
                        code::name(c.det.code), c.det.code, c.side.idx())));
                    self.digi.on_ctrl(now, c.det.code, c.det.lead_row, c.side);
                    return;
                }
                if c.side != Side::Source {
                    return;
                }
                self.reports.push_back(Report::Ctrl { code: c.det.code, tx: false });
                self.reports.push_back(Report::Trace(format!(
                    "rx {} (c{}) hits {} lead {} end {:.3} {:?}",
                    code::name(c.det.code), c.det.code, c.det.hits, c.det.lead_row,
                    t_end as f64 / 48_000.0, self.session.state()
                )));
                self.session.on_ctrl(now, CtrlIn { code: c.det.code, lead_row: c.det.lead_row, t_end });
            }
            Event::Frame(f) => {
                if f.record != Record::CONNECT && f.record != Record::BROADCAST && !f.missing {
                    self.reports.push_back(Report::Frame { record: f.record, ok: f.ok, snr_db: f.snr_db,
                                                           cells: f.cells.clone(), edges: f.edges });
                }
            }
            Event::Tx(t) => {
                let t_end = t.t_end48();
                self.hold_until = self.hold_until.max(t_end + self.gap);
                if t.record == Record::BROADCAST {
                    match t.frames.first().filter(|f| f.ok) {
                        Some(f) => {
                            self.reports.push_back(Report::Host(HostEvent::Sn(f.snr_db + crate::arq::adapt::SNR_OFFSET_DB)));
                            if let Some(m) = self.reasm.push(&f.bytes) {
                                self.reports.push_back(Report::Kiss(m));
                            }
                        }
                        None => self.reasm.reset(),
                    }
                    return;
                }
                if self.digi.active() || (t.record == Record::CONNECT && self.session.state() == State::Listen) {
                    let first = t.frames.iter().find(|f| f.ok);
                    let took = t.record == Record::CONNECT
                        && first.is_some_and(|f| self.digi.on_connect(now, &f.bytes, f.snr_db));
                    if took || self.digi.active() {
                        if !took {
                            self.digi.on_sync(now);
                            for f in &t.frames {
                                self.digi.on_data(now, t.record, f.ok && !f.missing, &f.bytes, f.snr_db);
                            }
                        }
                        return;
                    }
                }
                let ok: String = t.frames.iter().map(|f| if f.ok { '+' } else { '-' }).collect();
                self.reports.push_back(Report::Trace(format!(
                    "rx rec{} [{ok}] end {:.3} {:?}", t.record, t_end as f64 / 48_000.0, self.session.state()
                )));
                let d = data_in(&t, t_end);
                self.session.on_data(now, d);
            }
        }
    }

    fn host(&mut self, h: HostEvent) {
        let r = match h {
            HostEvent::RxFrame(r) => {
                let bw = self.session.bandwidth();
                Report::Bitrate { level: r.level(), bps: bw.params(r).net_bps().round_ties_even() as u32, tx: false }
            }
            h => Report::Host(h),
        };
        self.reports.push_back(r);
    }

    fn drain(&mut self) {
        if !self.pending.is_empty() && self.session.state() != State::Listen {
            let d = std::mem::take(&mut self.pending);
            let now = self.now;
            self.session.send(now, &d);
        }
        let mut txs = Vec::new();
        while let Some(o) = self.session.pop() {
            match o {
                Output::Tx(t) => txs.push(t),
                Output::Listen(l) => self.apply(l),
                Output::Host(h) => self.host(h),
            }
        }
        for t in txs {
            let job = self.render(&t);
            self.jobs.push_back(job);
        }
        while let Some(o) = self.digi.pop() {
            match o {
                DigiOutput::Tx(t) => {
                    let job = self.render_digi(&t);
                    self.jobs.push_back(job);
                }
                DigiOutput::Listen(l) => self.apply_digi(l),
                DigiOutput::Host(h) => self.host(h),
                DigiOutput::Done => {
                    self.digi_cb = [None, None];
                    self.rx.set_ctrl(Side::Target, None, &[]);
                    if let Some(l) = self.listen.clone() {
                        self.apply(l);
                    }
                }
            }
        }
    }

    fn apply_digi(&mut self, l: DigiListen) {
        self.rx.set_bandwidth(l.bw);
        self.rx.set_key(l.data_key);
        self.rx.expect(&l.records, Some(1));
        for (s, c) in Side::BOTH.into_iter().zip(l.ctrl) {
            let cb = Codebook::new_in(c.key_down, c.key_up, self.set);
            self.rx.set_ctrl(s, Some(cb.clone()), &c.codes);
            self.digi_cb[s.idx()] = Some(cb);
        }
    }

    fn render_digi(&mut self, t: &DigiTx) -> TxJob {
        let earliest = if self.jobs.is_empty() && self.outstanding == 0 { self.now.max(self.hold_until) } else { self.now };
        let d = self.drive_db;
        let (x, tail, what) = match t {
            DigiTx::Ctrl { code: c, lead, side } => {
                let cb = self.digi_cb[side.idx()].clone().expect("a digipeater codebook");
                (cb.audio(*c, *lead, d), 0, format!("tx {} (c{c}) lead {lead} digipeating to side {}", code::name(*c), side.idx()))
            }
            DigiTx::Data { record, frame, lead, side } => {
                let bw = if *record == Record::CONNECT { self.session.config().bw } else { self.digi.bandwidth() };
                let key = self.digi.key(*side);
                let nc = bw.params(*record).nc();
                let draws: Vec<u32> = (0..lead * nc).map(|_| self.rand(u32::MAX)).collect();
                let mut it = draws.into_iter();
                let x = Modulator::with_set(bw, self.set).transmission(*record, key, &[frame.as_slice()], *lead, d, &mut |n| it.next().unwrap_or(0) % n);
                (x, DATA_TAIL, format!("tx rec{record}x1 lead {lead} digipeating to side {}", side.idx()))
            }
        };
        self.reports.push_back(Report::Trace(what.clone()));
        TxJob { audio: x.iter().map(|&v| quantise(v) as f32).collect(), tail, earliest, what, kind: JobKind::Digi }
    }

    fn render(&mut self, t: &Tx) -> TxJob {
        let answer = matches!(t, Tx::Ctrl { code: code::CONNECT_REPLY_NARROW | code::CONNECT_REPLY_WIDE, .. });
        let hold = self.hold_until + if answer { CONNECT_REPLY_EXTRA } else { 0 };
        let earliest = if self.jobs.is_empty() && self.outstanding == 0 { self.now.max(hold) } else { self.now };
        let d = self.drive_db;
        let (x, tail, what) = match t {
            Tx::Ctrl { code: c, lead } => {
                self.reports.push_back(Report::Ctrl { code: *c, tx: true });
                let cb = self.cb.clone().expect("a codebook before the first control frame");
                (cb.audio(*c, *lead, d), 0, format!("tx {} (c{c}) lead {lead} {:?}", code::name(*c), self.session.state()))
            }
            Tx::Data { record, frames, lead } => {
                let bw = if *record == Record::CONNECT { self.session.config().bw } else { self.session.bandwidth() };
                let bps = bw.params(*record).net_bps().round_ties_even() as u32;
                for _ in 0..frames.len() {
                    self.reports.push_back(Report::Bitrate { level: record.level(), bps, tx: true });
                }
                let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
                let key = self.session.key();
                let mut draws = Vec::new();
                let nc = bw.params(*record).nc();
                for _ in 0..lead * nc {
                    let v = self.rand(u32::MAX);
                    draws.push(v);
                }
                let mut it = draws.into_iter();
                let x = Modulator::with_set(bw, self.set).transmission(*record, key, &refs, *lead, d, &mut |n| it.next().unwrap_or(0) % n);
                let note = frames
                    .last()
                    .and_then(|f| parse_data(*record, f, self.session.has_vias()))
                    .filter(|p| *record == Record::START && p.trailer.level != 0)
                    .map_or(String::new(), |p| format!(" offer L{}", p.trailer.level));
                (x, DATA_TAIL, format!("tx rec{record}x{}{note} lead {lead} {:?}", frames.len(), self.session.state()))
            }
        };
        self.reports.push_back(Report::Trace(what.clone()));
        TxJob { audio: x.iter().map(|&v| quantise(v) as f32).collect(), tail, earliest, what, kind: JobKind::Session }
    }

    pub fn bandwidth(&self) -> Bandwidth {
        self.session.bandwidth()
    }
}

fn data_in(t: &Transmission, t_end: Time) -> DataIn {
    let frames = t
        .frames
        .iter()
        .map(|f| FrameIn { ok: f.ok && !f.missing, bytes: if f.ok { f.bytes.clone() } else { Vec::new() }, snr_db: f.snr_db })
        .collect();
    DataIn { record: t.record, frames, t_end }
}

/// Re-exported for host code.
pub use arq::HostSettings;
