//! The listener's runner: waiting for a call to one of this station's calls, answering it
//! through `ListenerSM` (the request's handshake level from its S/N reading), the caller's
//! turns, the listener's own turns when its host has data (frames from a `CallerSM`, polls of an
//! unanswered frame), the rest after the caller's m21 (claims, chat pings), the repeats of an
//! unanswered m49 / m50, the host's DISCONNECT (sent in place of a hand-back, or dropped after
//! 20 s), LISTEN OFF, ABORT, a lost sound card, the link timeout and the CW ID at the end.

use std::collections::VecDeque;
use std::sync::Arc;

use verityrf_modem::code::{self, Poll};
use verityrf_modem::levels;
use verityrf_modem::link_sm::{CallerSM, CallerState, CoderText, FrameKind, TextStream};
use verityrf_modem::listen_sm::{self, ack_name, ListenerSM, ListenerState};
use verityrf_modem::name::{self as burst, Name, Sender};
use verityrf_modem::rules::{self, Compression};

use super::caller::{cw_id, files_units, fsk_top};
use super::coro::{self, BlockKind, Driven, Io, Machine};
use super::*;
use crate::commands::{CleanDrop, QueueView};
use crate::protocol::{bitrate, BUSY_OFF_HEARD, REQUEST_REPLY};

/// The listener's claim of the channel.
const CLAIM: Name = Name::Burst { sender: Sender::Listener, fam: burst::TWO_TONE, msg: code::CLAIM, sync: Some(burst::LONG_SYNC) };
/// The listener's keep-alive on a chat link at rest.
const PING: Name = Name::Burst { sender: Sender::Listener, fam: burst::TWO_TONE, msg: code::ACK, sync: Some(burst::LONG_SYNC) };
/// The listener's "nothing queued".
const NOTHING_QUEUED: Name =
    Name::Burst { sender: Sender::Listener, fam: burst::TWO_TONE, msg: code::NOTHING_QUEUED, sync: Some(burst::LONG_SYNC) };
/// The listener's disconnect.
const DISCONNECT: Name = Name::Burst { sender: Sender::Listener, fam: 0, msg: code::DISCONNECT, sync: None };
/// The listener's disconnect when its CW ID follows.
const DISCONNECT_CWID: Name = Name::Burst { sender: Sender::Listener, fam: 0, msg: code::DISCONNECT_CWID, sync: None };
/// s the host's DISCONNECT waits for the listener's turn before the link is dropped.
const DISCONNECT_WAIT: f64 = 20.0;
/// s since the listener's last answer after which a frame heard is taken in recovery.
const RECOVERY_QUIET: f64 = 6.0;
/// s an ABORT listens for a burst of the caller's under way before its disconnect burst.
const ABORT_LOOK: f64 = 0.6;
/// After the listener's hold (m49): how long only control bursts are looked for (s).
const GO_AHEAD_WAIT: f64 = 4.0;
/// The second single-tone family (family 0 is the first, family 2 the two-tone one).
const SINGLE_TONE_1: u8 = 1;

/// Why the link ended (the DISCONNECTED event's cause).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    /// The caller's disconnect (message 46).
    Caller,
    /// The caller's message 3: its CW ID follows.
    CallerId,
    Timeout,
    /// The listener's own disconnect.
    Local,
}

enum Ev {
    Sm(listen_sm::LinkEvent),
    BitrateTx(i32),
    Buffer(usize),
    Disc(Cause),
}

/// What the listener answers a burst with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// Its own turn's next frame.
    Frame,
    /// A control burst.
    Control(Name),
}

/// The link at rest between turns: after the caller's "nothing queued", or after this
/// station's to the caller's acknowledgement.
struct Rest {
    /// When the rest began, or the last keep-alive went (None: not at rest).
    since: Option<f64>,
    /// When this station last claimed the channel at rest.
    claim_t: Option<f64>,
    /// When the claim before that went (unanswered since: the next one goes in family 0).
    claim_prev: Option<f64>,
    /// The keep-alive is this station's.
    ping_mine: bool,
    /// The rest began with this station's acknowledgement of a chat caller's last frame, the
    /// caller's "nothing queued" not heard.
    unheard: bool,
    /// A chat link's go-ahead, "nothing queued" and claim go in family 0 (after a keep-alive
    /// answered at rest), until the next frame.
    family0: bool,
}

/// The host's last write during the first-turn hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirstWrite {
    /// Neither of the others.
    Neither,
    /// It ended with a prompt.
    Prompt,
    /// The bytes kept fill the listener's first frame.
    FillsFrame,
}

/// The caller's acknowledgement (message 50), in any family.
fn is_caller_ack(n: Option<Name>) -> bool {
    matches!(n, Some(Name::Burst { sender: Sender::Caller, fam, msg: code::ACK, sync })
        if fam < burst::TWO_TONE || (fam == burst::TWO_TONE && matches!(sync, Some(burst::SHORT_SYNC) | Some(burst::LONG_SYNC))))
}

/// The caller's go-ahead, in any family.
fn is_go_ahead(n: Option<Name>) -> bool {
    n.is_some_and(|n| listen_sm::is_idle_done(&n))
}

/// The caller's "nothing queued", in any family.
fn is_nothing_queued(n: Option<Name>) -> bool {
    n.is_some_and(|n| listen_sm::is_idle_quiet(&n))
}

/// A burst of the listener's sent again while the caller stays silent after it.
#[derive(Clone, Copy, Debug)]
struct Repeat {
    burst: Name,
    /// When it last ended.
    ended: f64,
}

/// What a listening window heard, as the listener answers it.
enum Got {
    /// A control burst (the message, as answered).
    Control(Name),
    /// A frame, or energy that decoded to nothing.
    Frame { frame: Option<RxFrame>, onset: Option<i64>, snr: Option<f64>, short: Option<f64>, pair: Option<PairHeard> },
}

/// One of the caller's three setup bursts.
fn is_setup_burst(n: Option<Name>) -> bool {
    n.is_some_and(|n| listen_sm::is_setup_announce(&n) || listen_sm::is_setup_confirm(&n) || listen_sm::is_setup_claim(&n))
}

/// `level`, or the handshake level while no level is set (0).
fn or_handshake(level: i32) -> i32 {
    if level != 0 { level } else { rules::HANDSHAKE_LEVEL }
}

pub struct Listener {
    io: Io,
    clock: Arc<dyn StreamClock>,
    p: LinkParams,
    bw: u32,
    mycall: String,
    first_call: String,
    sm: ListenerSM,
    thresholds: Vec<f64>,
    evq: VecDeque<Ev>,
    // the ear
    prefer: Option<i32>,
    last_good_level: Option<i32>,
    // the host's requests and the engine's state
    linked: bool,
    want_drop: bool,
    audio_dead: bool,
    want_abort: bool,
    e_want_disc: bool,
    urgent: bool,
    changed: bool,
    mute: bool,
    /// The link was dropped by the host while the machine goes on.
    dropped: bool,
    // the listener's own data
    txq: Vec<u8>,
    txsm: Option<CallerSM>,
    sending: bool,
    tx_misses: u32,
    tx_polls: u32,
    last_tx_end: Option<f64>,
    last_poll_end: Option<f64>,
    /// Preamble draws owed before the listener's next frame.
    skip: u32,
    turn_ended: bool,
    turn_first: bool,
    resume_pending: bool,
    last_heard: f64,
    last_answer_t: f64,
    /// The link at rest between turns.
    rest: Rest,
    /// The listener's claim (in family 0) to the caller's last frame, sent again every
    /// `ACK_REPLY_WAIT` while unanswered.
    claim_repeat: Option<Repeat>,
    /// The listener's acknowledgement of the caller's go-ahead, sent again every
    /// `ACK_REPEAT_GAP` while unanswered.
    ack_repeat: Option<Repeat>,
    rx_turn_data: Vec<u8>,
    rx_turn_moved: bool,
    rx_snr: Option<f64>,
    turn_level: Option<i32>,
    peer_climb: i32,
    last_write: Vec<u8>,
    want_disc: bool,
    disc_deadline: Option<f64>,
    disconnect: Name,
    disconnect_tail: bool,
    heard_fam: Option<u8>,
    resend_guess: Option<i32>,
    ans_window: Option<(i64, i64)>,
    req_reading: Option<f64>,
    /// The caller the link setup was last reported for, from its frames (`None` until a frame
    /// names it; the request is answered with the link set up for no caller).
    setup_caller: Option<String>,
    /// The family the listener's frames ask the caller to answer in.
    fam: rules::ReplyFamily,
    /// The reply windows from the measured reply gaps.
    timing: rules::ReplyTiming,
    /// The listener's last burst whose reply is timed: (its end, its level if a frame).
    last_tx: Option<(f64, Option<i32>)>,
    /// The level of the listener's last frame.
    last_tx_level: i32,
    /// When the listener took the caller's handshake frame (the first-turn hold's clock).
    hs_taken: Option<f64>,
    /// No frame of the listener's has gone yet: the first-turn hold applies.
    first_turn_owed: bool,
    /// The host's last write during the first-turn hold.
    write_kind: FirstWrite,
    /// Host bytes since the last frame received (up to `rules::ANSWER_FILL_KEEP`; writes that
    /// end with a prompt are not kept).
    kept: Vec<u8>,
    /// A frame was received since the host's last write: the next write starts `kept` afresh.
    kept_stale: bool,
    /// The host wrote a lone B2F `FQ`.
    fq_written: bool,
    /// The queue length the last small-queue hold was for.
    last_held: usize,
    /// The expectation byte of the listener's last partial frame, until the caller's next frame:
    /// the level the small-queue hold compares then.
    own_expect: Option<i32>,
    /// The listener's hold (m49) is out: until then the caller's go-ahead comes next, in any
    /// family (no frame).
    await_go_ahead: Option<f64>,
    /// While a request is answered and no handshake taken: when the caller was last heard (a
    /// request, a control burst named, a frame decoded).
    setup_heard: f64,
    /// The listener's bursts since the last request answered.
    setup_answers: u32,
    /// When the caller was last heard on the link (`from_peer`).
    peer_heard: f64,
}

impl Listener {
    pub fn new(p: LinkParams, clock: Arc<dyn StreamClock>, now: f64) -> Listener {
        let bw = p.bw;
        let mycall = p.mycalls.first().cloned().unwrap_or_default();
        let mut sm = ListenerSM::new(&mycall);
        sm.bw = bw;
        sm.top = listen_sm::top_level(bw).max(rules::fs_cap_bw(bw));
        sm.bottom = 1;
        sm.chat = p.chat;
        Listener {
            io: Io::default(),
            clock,
            bw,
            first_call: mycall.clone(),
            mycall,
            sm,
            thresholds: levels::thresholds(bw),
            evq: VecDeque::new(),
            prefer: None,
            last_good_level: None,
            linked: false,
            want_drop: false,
            audio_dead: false,
            want_abort: false,
            e_want_disc: false,
            urgent: false,
            changed: false,
            mute: false,
            dropped: false,
            txq: Vec::new(),
            txsm: None,
            sending: false,
            tx_misses: 0,
            tx_polls: 0,
            last_tx_end: None,
            last_poll_end: None,
            skip: 0,
            turn_ended: false,
            turn_first: false,
            resume_pending: false,
            last_heard: now,
            last_answer_t: now,
            rest: Rest { since: None, claim_t: None, claim_prev: None, ping_mine: true, unheard: false, family0: false },
            claim_repeat: None,
            ack_repeat: None,
            rx_turn_data: Vec::new(),
            rx_turn_moved: false,
            rx_snr: None,
            turn_level: None,
            peer_climb: 0,
            last_write: Vec::new(),
            want_disc: false,
            disc_deadline: None,
            disconnect: DISCONNECT,
            disconnect_tail: false,
            heard_fam: None,
            resend_guess: None,
            ans_window: None,
            req_reading: None,
            setup_caller: None,
            fam: rules::ReplyFamily::default(),
            timing: rules::ReplyTiming::new(bw),
            last_tx: None,
            last_tx_level: 4,
            hs_taken: None,
            first_turn_owed: true,
            write_kind: FirstWrite::Neither,
            kept: Vec::new(),
            kept_stale: false,
            fq_written: false,
            last_held: 0,
            own_expect: None,
            await_go_ahead: None,
            setup_heard: now,
            setup_answers: 0,
            peer_heard: now,
            p,
        }
    }

    pub fn machine(p: LinkParams, clock: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        let io = Io::default();
        let io2 = io.clone();
        Box::new(Machine::new(io, Box::pin(async move {
            let now = io2.now();
            let mut r = Listener::new(p, clock, now);
            r.io = io2;
            r.run().await;
            if r.dropped {
                // the link went from under the runner (LISTEN ON/OFF); the muted machine has now
                // heard something, or stopped: done
                r.emit(LinkAction::End { tell: false, busy_after: BusyAfter::Detector });
            }
        })))
    }

    fn now(&self) -> f64 {
        self.io.now()
    }

    fn sample_at(&self, t: f64) -> i64 {
        self.clock.sample_at(t)
    }

    fn time_of(&self, n: i64) -> f64 {
        self.clock.time_of(n)
    }

    fn emit(&self, a: LinkAction) {
        self.io.emit(a);
    }

    fn pending(&self, line: String) {
        self.emit(LinkAction::Pending { lines: vec![line], front: false });
    }

    fn state(&self) -> ListenerState {
        self.sm.state()
    }

    fn resting(&self) -> bool {
        matches!(self.state(), ListenerState::Listen | ListenerState::Done)
    }

    /// A request answered, no handshake taken yet (not linked).
    fn in_setup(&self) -> bool {
        matches!(self.state(), ListenerState::Pending | ListenerState::Linking)
    }

    /// The answered request is dropped: CANCELPENDING, back to waiting for a call.
    fn cancel_setup(&mut self) {
        self.sm.set_state(ListenerState::Done);
        self.emit(LinkAction::FlushPending);
        self.emit(LinkAction::Lines(vec!["CANCELPENDING".into()]));
        self.emit(LinkAction::End { tell: false, busy_after: BusyAfter::Detector });
    }

    fn setup(&self) {
        // the station's other calls' requests are named only while the first call waits for a call
        let others = if self.sm.caller.is_none() && self.mycall == self.first_call {
            self.p.mycalls.iter().skip(1).filter(|c| **c != self.first_call).cloned().collect()
        } else {
            Vec::new()
        };
        self.emit(LinkAction::Setup(LinkSetup {
            caller: self.sm.caller.clone().unwrap_or_default(),
            listener: self.mycall.clone(),
            bw: self.bw,
            we_call: false,
            others,
        }));
    }

    async fn hear(&mut self, since: i64, wait: f64, after: Option<i64>) -> Option<Heard> {
        if self.state() == ListenerState::Listen && self.urgent {
            return None;
        }
        let req = HearRequest {
            since: Some(since),
            until: self.now() + wait,
            after,
            frames: self.state() != ListenerState::Listen && !self.await_go_ahead.map(|t| self.now() < t).unwrap_or(false),
            levels: self.sm.candidates.clone(),
            prefer: self.prefer,
            recent: None,
            pair: self.sm.pair_mode(),
            pair_wait: self.sm.pair_mode() && self.sm.pair_first.is_none() && self.sm.pair_answers,
            state: Some(self.state()),
            sending: self.sending,
            ..Default::default()
        };
        let got = coro::hear(self, req).await;
        if got.is_some() {
            self.await_go_ahead = None;
        }
        match &got {
            Some(Heard::Control { name, start, reading, .. }) => self.heard_control(name, *start, *reading),
            Some(Heard::Frame { .. }) => self.last_tx = None,
            None => {}
        }
        if let Some(Heard::Frame { frame: Some(f), .. }) = &got {
            if f.crc_ok {
                self.last_good_level = Some(f.level);
            }
        }
        got
    }

    /// A control burst of the caller's heard: the reply gap to the listener's last timed burst,
    /// and its reading (the family the listener's frames ask for).
    fn heard_control(&mut self, name: &HeardName, start: i64, reading: Option<(f64, usize)>) {
        if let Some((t_end, lvl)) = self.last_tx.take().filter(|&(t, _)| self.time_of(start) - t <= rules::REPLY_GAP_MAX) {
            let gap = self.time_of(start) - t_end;
            log::debug!("reply gap {gap:.3} s after this station's {}", lvl.map_or("control burst".to_string(), |l| format!("L{l} frame")));
            match lvl {
                Some(l) => self.timing.ack(l, gap),
                None => self.timing.ctrl(gap),
            }
        }
        if let Some((r, missed)) = reading {
            let f = self.fam.heard(r, missed, crate::hearing::burst_family(&name.msg));
            log::debug!("{name}: reading {r:.1} dB, {missed} missed -> family {f}");
        }
    }

    /// Play a burst the listener starts itself (a poll, a claim, a repeat): its end.
    async fn play(&mut self, burst: BurstSpec, after_end: Option<f64>, frame: bool) -> f64 {
        let (_, end) = coro::transmit(self, burst, after_end, vec![]).await;
        if frame {
            self.last_tx_end = Some(end);
        }
        self.last_tx = Some((end, None));
        end
    }

    fn have_data(&self) -> bool {
        match &self.txsm {
            None => !self.txq.is_empty(),
            Some(t) => t.pos < t.payload.len(),
        }
    }

    fn own_draw(&mut self) {
        self.skip += 1;
    }

    fn push_ev(&mut self, e: Ev) {
        for x in self.sm.take_events() {
            self.evq.push_back(Ev::Sm(x));
        }
        self.evq.push_back(e);
    }

    /// The link state machine's events to the host. True: the link has ended.
    async fn host_events(&mut self) -> bool {
        for x in self.sm.take_events() {
            self.evq.push_back(Ev::Sm(x));
        }
        let mut ended = false;
        while let Some(e) = self.evq.pop_front() {
            use listen_sm::LinkEvent as E;
            match e {
                Ev::Sm(E::Pending) => self.pending("PENDING".into()),
                Ev::Sm(E::Connected { caller, registered }) => {
                    self.linked = true;
                    self.emit(LinkAction::Linked);
                    // the handshake header that connects the link names the caller
                    let c = caller.unwrap_or_default();
                    self.emit(LinkAction::Pending {
                        lines: vec!["UNENCRYPTED LINK".into(),
                                    format!("CONNECTED {} {} {}", c, self.mycall, self.p.bw),
                                    if registered { "LINK REGISTERED".into() } else { "LINK UNREGISTERED".into() }],
                        front: false,
                    });
                }
                Ev::Sm(E::Sn(v)) => {
                    self.pending(format!("SN {}", f1(v)));
                    self.rx_snr = Some(v);
                }
                Ev::Sm(E::Bitrate(l)) => self.pending(bitrate(l as u32, self.p.bw, "RX")),
                Ev::BitrateTx(l) => self.pending(bitrate(l as u32, self.p.bw, "TX")),
                Ev::Buffer(n) => self.emit(LinkAction::Pending { lines: vec![format!("BUFFER {n}")], front: true }),
                Ev::Sm(E::Data(d)) => {
                    self.rx_turn_data.extend_from_slice(&d);
                    self.emit(LinkAction::DeliverAtPtt(d));
                }
                Ev::Sm(E::Disconnected { cw_id: id }) => {
                    self.disconnected(if id { Cause::CallerId } else { Cause::Caller }).await;
                    ended = true;
                }
                Ev::Disc(c) => {
                    self.disconnected(c).await;
                    ended = true;
                }
            }
        }
        ended
    }

    async fn disconnected(&mut self, cause: Cause) {
        self.emit(LinkAction::FlushPending);
        match cause {
            Cause::Caller | Cause::CallerId => self.emit(LinkAction::Note(LinkNote::PeerQrt)),
            Cause::Timeout => self.emit(LinkAction::Note(LinkNote::Timeout)),
            Cause::Local => {}
        }
        let call = self.mycall.clone();
        if cause != Cause::Local && cw_id(&self.p, &call) && !self.audio_dead {
            let hold = if cause == Cause::CallerId { CW_LISTENER_HOLD } else { CW_LISTENER_LEAD };
            coro::transmit(self, BurstSpec::CwId { call, lead: hold }, None, vec![]).await;
        }
        if cause == Cause::Local && self.disconnect_tail {
            self.end_link(true, BusyAfter::Detector);
            self.emit(LinkAction::BusyAfterId { announce: false });
        } else {
            self.end_link(true, if cause == Cause::Local { BusyAfter::Now } else { BusyAfter::After(BUSY_OFF_HEARD) });
        }
    }

    fn end_link(&mut self, tell: bool, busy_after: BusyAfter) {
        self.linked = false;
        self.emit(LinkAction::End { tell, busy_after });
    }

    /// The host's DISCONNECT on a link: the queue first, then the disconnect burst; dropped if
    /// no turn comes in 20 s. A CW ID call sends message 3 with its ID in the same transmission.
    fn listener_disconnect(&mut self) {
        self.e_want_disc = false;
        if self.want_disc {
            return;
        }
        self.disconnect_with_id();
        self.disc_deadline = Some(self.now() + DISCONNECT_WAIT);
        self.want_disc = true;
    }

    /// A CW ID call ends the link with message 3 and its ID in the same transmission.
    fn disconnect_with_id(&mut self) {
        if cw_id(&self.p, &self.mycall) {
            self.disconnect = DISCONNECT_CWID;
            self.disconnect_tail = true;
        }
    }

    /// The host's ABORT on a link: the disconnect burst in the listener's next turn to speak
    /// (after the caller's answer to a burst of the listener's just sent, or after a burst of its
    /// own under way),
    /// then the link ends without waiting for an answer.
    async fn abort_link(&mut self) {
        self.disconnect_with_id();
        if !self.audio_dead && !self.mute {
            let ours = self.last_answer_t.max(self.last_poll_end.unwrap_or(f64::MIN));
            let wait = if self.now() - ours < 1.0 { ACK_REPLY_WAIT } else { ABORT_LOOK };
            let since = self.sample_at(self.now()) - samples(EARLY_REPLY);
            let got = self.hear(since, wait, None).await;
            let after = got.map(|h| self.time_of(h.end()));
            let mut b = ctl(self.disconnect);
            if self.disconnect_tail {
                b = BurstSpec::Concat(vec![b, BurstSpec::CwId { call: self.mycall.clone(), lead: CW_CALLER_GAP }]);
            }
            coro::transmit(self, b, after, vec![]).await;
        }
        self.sm.set_state(ListenerState::Done);
        self.push_ev(Ev::Disc(Cause::Local));
        self.host_events().await;
    }

    /// The engine's checks between bursts; true ends the runner.
    fn stop(&mut self) -> bool {
        if (self.want_drop || self.audio_dead) && (self.linked || !self.resting()) {
            self.sm.set_state(ListenerState::Done);
            self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
            return true;
        }
        if self.want_abort {
            self.want_abort = false;
            if self.linked {
                self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
                return true;
            }
            if self.in_setup() {
                self.cancel_setup();
                return true;
            }
        }
        if self.in_setup() {
            let quiet = self.now() - self.setup_heard;
            let tries = if self.p.tries == 0 { DEFAULT_TRIES } else { self.p.tries };
            if quiet > SETUP_QUIET || self.setup_answers >= tries {
                log::info!("connect setup given up: caller not heard for {quiet:.1} s, {} answers since its request",
                           self.setup_answers);
                self.cancel_setup();
                return true;
            }
        }
        if self.e_want_disc && self.linked {
            self.listener_disconnect();
        }
        if self.state() == ListenerState::Listen && (self.urgent || self.changed) {
            self.emit(LinkAction::End { tell: false, busy_after: BusyAfter::Detector });
            return true;
        }
        false
    }

    fn poll_due(&self) -> f64 {
        let now = self.now();
        let t_frame = self.last_tx_end.unwrap_or(now);
        if let Some(lp) = self.last_poll_end {
            if lp >= t_frame {
                return lp + self.timing.ctrl_wait(POLL_REPEAT);
            }
        }
        t_frame + self.timing.frame_wait(self.last_tx_level, POLL_AFTER)
    }

    /// A chat link's go-ahead, "nothing queued" and claim in the family of the link's level
    /// (family 1 turned 2 after a family-1 burst heard; family 0 at rest after a keep-alive).
    fn chat_family(&self, n: Name) -> Name {
        if !self.sm.chat {
            return n;
        }
        let (Some(Sender::Listener), Some(msg)) = (n.sender(), n.msg()) else { return n };
        if ![code::GO_AHEAD, code::NOTHING_QUEUED, code::CLAIM].contains(&msg) {
            return n;
        }
        if self.rest.family0 {
            return Name::listener(0, msg);
        }
        let mut f = rules::ctl_family(self.bw, self.sm.expected_level());
        if f == SINGLE_TONE_1 && self.heard_fam == Some(SINGLE_TONE_1) {
            f = burst::TWO_TONE;
        }
        Name::listener(f, msg)
    }

    /// A control burst's name heard: the burst, and a request to another of this station's calls
    /// makes that call the one answering while no link is up.
    fn answer_as(&mut self, heard: &HeardName) -> Name {
        if let Some(call) = &heard.to {
            if matches!(self.state(), ListenerState::Listen | ListenerState::Pending | ListenerState::Linking)
                && *call != self.mycall {
                self.mycall = call.clone();
                self.sm.mycall = call.clone();
                self.setup();
            }
        }
        heard.msg
    }

    /// The handshake level the response names: the highest of L2 up to the handshake level
    /// whose threshold the request's reading clears by `REQ_MARGIN` (each level below it
    /// cleared too), else L1; the handshake level when the reading is not to hand in time.
    async fn request_level(&mut self, name: Name, start: i64, end: i64) -> i32 {
        let t_end = self.time_of(end);
        if self.now() - t_end > REQ_DECIDE {
            return rules::HANDSHAKE_LEVEL;
        }
        let r = match coro::ask(self, DspQuery::RequestReading { name: name.to_string(), start }).await {
            DspAnswer::Reading(Some(r)) => r,
            _ => return rules::HANDSHAKE_LEVEL,
        };
        let s = match self.req_reading {
            Some(x) if self.state() != ListenerState::Listen => x.min(r),
            _ => r,
        };
        self.req_reading = Some(s);
        let mut l = 1;
        for k in 2..=rules::HANDSHAKE_LEVEL {
            if s - self.thresholds[k as usize] > REQ_MARGIN {
                l = k;
            } else {
                break;
            }
        }
        l
    }

    fn start_turn(&mut self, resume: bool, hint: rules::TurnHint) {
        self.rest.family0 = false;
        if self.txsm.is_none() {
            let bw = self.bw;
            let sizes = levels::sizes(bw, self.sm.top);
            let mut t = CallerSM::new(std::mem::take(&mut self.txq), sizes);
            t.registered = self.sm.registered;
            t.max_level = self.sm.top;
            t.compression = self.sm.compression;
            t.hold_open = true;
            t.skip_levels = rules::poll_skip_levels(bw).to_vec();
            t.fsk_top = fsk_top(bw);
            self.txsm = Some(t);
        }
        let level = self.turn_start_level(resume);
        let sm = &self.sm;
        let expect = rules::expect_level(sm.compression, rules::is_fs_line(&self.last_write), self.rx_snr,
                                         Some(&self.thresholds), sm.registered, sm.top, self.bw,
                                         self.last_good_level);
        let chat = sm.chat;
        let climb = sm.caller_climb;
        let fq = self.fq_written;
        let t = self.txsm.as_mut().unwrap();
        t.level = level;
        t.hint = hint;
        if fq {
            t.fq_written();
        }
        self.turn_level = Some(level);
        self.peer_climb = climb;
        t.expect = Some(if chat { level } else { expect });
        self.prefer = t.expect;
        self.turn_first = true;
        self.rx_turn_data.clear();
        self.rx_turn_moved = false;
        t.new_turn();
        t.go(CallerState::Data);
        t.toggle = Poll::A;
        self.sending = true;
        self.tx_misses = 0;
        self.tx_polls = 0;
    }

    /// The level the listener's turn's first frame goes at.
    fn turn_start_level(&self, resume: bool) -> i32 {
        let sm = &self.sm;
        let tl = self.turn_level;
        let mut level = if resume && tl.is_some() {
            tl.unwrap()
        } else if let Some(pe) = level_named(sm.peer_expect) {
            pe.min(sm.top).max(1)
        } else {
            rules::listener_turn_level(sm.compression, rules::is_fs_line(&self.rx_turn_data), self.rx_snr,
                                       Some(&self.thresholds), self.rx_turn_moved, self.bw)
        };
        if sm.chat && !(resume && tl.is_some()) && level_named(sm.peer_expect).is_none() {
            level = sm.expected_level().min(sm.top).max(1);
        }
        level
    }

    /// A caller's setup burst the first-turn hold answers: its first or second (by family), in
    /// the setup's first states, before any frame of the listener's, on a link that is not chat.
    fn first_turn_setup(&self, what: Option<Name>, st: ListenerState) -> Option<Name> {
        if self.sm.chat || !self.first_turn_owed || self.hs_taken.is_none() {
            return None;
        }
        let n = what?;
        let take = (st == ListenerState::SetupAnnounce && listen_sm::is_setup_announce(&n))
            || (matches!(st, ListenerState::SetupAnnounce | ListenerState::SetupConfirm) && listen_sm::is_setup_confirm(&n));
        take.then_some(n)
    }

    /// Bytes queued for the listener's turn.
    fn queued(&self) -> usize {
        match &self.txsm {
            None => self.txq.len(),
            Some(t) => t.payload.len().saturating_sub(t.pos),
        }
    }

    /// The host's write during the first-turn hold: a prompt at its end, or the bytes kept
    /// since the last frame received filling the listener's first frame.
    fn first_turn_write(&mut self, d: &[u8]) {
        if self.kept_stale {
            self.kept.clear();
            self.kept_stale = false;
        }
        if rules::is_prompt_write(d) {
            self.write_kind = FirstWrite::Prompt;
            return;
        }
        let room = rules::ANSWER_FILL_KEEP - self.kept.len().min(rules::ANSWER_FILL_KEEP);
        self.kept.extend_from_slice(&d[..d.len().min(room)]);
        let level = level_named(self.sm.peer_expect).unwrap_or(rules::turn_cap_bw(self.bw)).max(1);
        let coded = (self.sm.compression == Compression::Text).then(|| {
            let full = levels::level(self.bw, level).map(|r| r.size.saturating_sub(1)).unwrap_or(0);
            let ts = CoderText::default();
            let (blk, n, _, _) = ts.chunk(&self.kept, 0, full);
            (blk.len(), n)
        });
        self.write_kind = if rules::first_frame_filled(self.bw, self.kept.len(), level, coded) {
            FirstWrite::FillsFrame
        } else {
            FirstWrite::Neither
        };
    }

    /// The listener's next frame (None: the turn's state machine has no frame to give; the link
    /// ends).
    async fn turn_frame(&mut self) -> Option<BurstSpec> {
        let call = self.sm.caller.clone().unwrap_or_else(|| self.mycall.clone());
        let comp = self.sm.compression;
        let fam = self.fam.family();
        let t = self.txsm.as_mut().unwrap();
        if t.level < 1 {
            t.level = 1;
        }
        t.reply_family = fam;
        let s = t.next()?;
        if !t.sizes.contains_key(&s.level) {
            return None;
        }
        let body = t.body(&s, &call, comp).unwrap_or_default();
        let second = s.second.as_ref().map(|s2| t.body(s2, &call, comp).unwrap_or_default());
        let level = s.level;
        if matches!(s.frame_kind(), Some(FrameKind::Partial) | Some(FrameKind::Eod)) {
            self.own_expect = Some(t.expect.unwrap_or(level));
        }
        self.last_tx_level = level;
        self.first_turn_owed = false;
        let skip = std::mem::take(&mut self.skip);
        self.push_ev(Ev::BitrateTx(level));
        self.host_events().await;
        Some(BurstSpec::Frame { level: level as u32, bytes: body, second, skip })
    }

    /// The caller's answer to the listener's frame; the listener's next burst.
    fn turn_reply(&mut self, heard: Option<Name>) -> Option<Answer> {
        let skip_levels = rules::poll_skip_levels(self.bw);
        if heard == Some(Name::caller(1, code::RESYNC)) || heard == Some(Name::caller(0, code::RESYNC)) {
            let climb = self.peer_climb;
            let t = self.txsm.as_mut().unwrap();
            t.flip_toggle();
            t.level = rules::poll_drop_level(t.level, climb, skip_levels);
            t.current = None;
            self.peer_climb = 0;
            return Some(Answer::Frame);
        }
        self.tx_polls = 0;
        if self.turn_first {
            self.turn_level = Some(self.txsm.as_ref().unwrap().level);
        }
        // the caller's answer as the turn's state machine reads it: a listener answer in family 2
        let mapped = match heard {
            Some(Name::Burst { sender: Sender::Caller, fam: 0 | 1, msg: code::REPEAT, .. }) => Some(ack_name(code::REPEAT)),
            Some(Name::Burst { fam: burst::TWO_TONE, msg, sync, .. }) =>
                Some(Name::Burst { sender: Sender::Listener, fam: burst::TWO_TONE, msg, sync }),
            Some(Name::Burst { msg, .. }) if code::rate_step(msg).is_some() => Some(ack_name(msg)),
            _ => None,
        };
        let t = self.txsm.as_mut().unwrap();
        let before = t.pos;
        let lvl_before = t.level;
        t.reply_action(mapped);
        let (pos, state, qlen, level) = (t.pos, t.state, t.payload.len(), t.level);
        self.peer_climb = rules::climb_after(self.peer_climb, lvl_before, level);
        self.tx_misses = 0;
        self.turn_first = false;
        if pos != before {
            self.push_ev(Ev::Buffer(qlen - pos));
        }
        if matches!(state, CallerState::HandOver | CallerState::Idle | CallerState::NothingQueued | CallerState::Disconnect
                    | CallerState::Done | CallerState::Failed) {
            self.sending = false;
            self.turn_ended = true;
            self.turn_level = Some(lvl_before);
            let fq_end = state == CallerState::Disconnect && self.txsm.as_ref().unwrap().want_disconnect;
            self.txsm.as_mut().unwrap().go(CallerState::Idle);
            if fq_end && !self.want_disc {
                // the frame with the host's lone FQ was taken: the link ends now
                self.listener_disconnect();
            }
            if self.want_disc {
                return Some(Answer::Control(self.disconnect));
            }
            self.sm.candidates = (self.sm.bottom..=self.sm.top).collect();
            self.sm.open_levels = true;
            self.sm.receive_start();
            if self.sm.chat {
                return Some(Answer::Control(NOTHING_QUEUED));
            }
            return Some(Answer::Control(ack_name(code::GO_AHEAD)));
        }
        Some(Answer::Frame)
    }

    /// The listener's answer to a control burst of the caller's, by the link's state. The
    /// second value: the answer puts a chat link at rest.
    fn answer_control(&mut self, what: Option<Name>, st: ListenerState) -> (Option<Answer>, bool) {
        if self.sending {
            return (self.turn_reply(what), false);
        }
        let ack = is_caller_ack(what);
        match st {
            ListenerState::Data => {
                let go_ahead = is_go_ahead(what);
                if self.want_disc && !self.have_data() && (ack || go_ahead) {
                    return (Some(Answer::Control(self.disconnect)), false);
                }
                if self.have_data() && ack {
                    // data queued here: the claim
                    self.resume_pending = true;
                    self.turn_ended = false;
                    return (Some(Answer::Control(CLAIM)), false);
                }
                if self.have_data() && go_ahead {
                    if self.small_queue_hold() {
                        return (Some(Answer::Control(CLAIM)), false);
                    }
                    return (Some(self.take_turn(st)), false);
                }
                if ack && (self.turn_ended || self.sm.chat) {
                    return self.nothing_queued_answer();
                }
                if is_nothing_queued(what) {
                    return (self.nothing_queued_heard(what), false);
                }
            }
            ListenerState::SetupAnnounce | ListenerState::SetupConfirm | ListenerState::SetupClaim => {
                if let Some(n) = self.first_turn_setup(what, st) {
                    return (Some(self.first_turn_answer(n)), false);
                }
                if self.have_data() && is_setup_burst(what) {
                    return (Some(self.take_turn(st)), false);
                }
                if ack && self.turn_ended {
                    return self.nothing_queued_answer();
                }
                if st == ListenerState::SetupAnnounce && self.sm.chat && is_nothing_queued(what) {
                    return (self.nothing_queued_heard(what), false);
                }
            }
            _ => {
                if ack && self.turn_ended {
                    return self.nothing_queued_answer();
                }
            }
        }
        let a = self.sm.heard_control(what);
        if self.sm.steer.is_some() && self.sm.state() == ListenerState::Data
            && a.and_then(|n| n.msg()) == Some(code::RESYNC) {
            // the poll answered "no frame came": the frame again at the level the sender drops
            // to, tried first
            self.resend_guess = Some(self.sm.expected_level());
            self.prefer = self.resend_guess;
        }
        (a.map(Answer::Control), false)
    }

    /// The caller's go-ahead to a queue that fits one frame above the turn cap: true when the
    /// channel is held once more (the claim again) for the host to add to it. Not a resume: the
    /// caller's expectation of the listener's first frame stays as it was.
    fn small_queue_hold(&mut self) -> bool {
        if self.sm.chat || self.sm.compression == Compression::Files {
            return false;
        }
        let level = self.own_expect.unwrap_or_else(|| self.turn_start_level(self.resume_pending));
        if !rules::small_queue_hold(self.bw, self.sm.compression, level, self.queued(), self.last_held) {
            return false;
        }
        self.last_held = self.queued();
        self.turn_ended = false;
        self.await_go_ahead = Some(self.now() + GO_AHEAD_WAIT);
        self.own_draw();
        true
    }

    /// The listener's turn starts on the caller's go-ahead (in the data state) or setup burst
    /// (in the setup states).
    fn take_turn(&mut self, st: ListenerState) -> Answer {
        if st != ListenerState::Data {
            self.sm.set_state(ListenerState::Data);
        }
        let r = self.resume_pending;
        let hint = if st == ListenerState::Data && !self.sm.chat {
            rules::go_ahead_hint(self.bw, self.sm.compression, self.turn_start_level(r))
        } else {
            rules::TurnHint::Normal
        };
        self.start_turn(r, hint);
        self.resume_pending = false;
        Answer::Frame
    }

    /// The first turn's hold: the host's first words wait for their prompt, a full first frame
    /// or the hold's end; with nothing queued the claim, then the acknowledgement.
    fn first_turn_answer(&mut self, n: Name) -> Answer {
        let held = self.now() - self.hs_taken.unwrap();
        if self.have_data() && (self.write_kind != FirstWrite::Neither || held >= rules::ANSWER_HOLD_QUEUED) {
            self.sm.set_state(ListenerState::Data);
            self.sm.peer_expect = Some(listen_sm::setup_level(&n));
            let hint = if self.write_kind == FirstWrite::Prompt { rules::TurnHint::Normal } else { rules::TurnHint::TableMinimum };
            self.start_turn(false, hint);
            self.resume_pending = false;
            Answer::Frame
        } else {
            let hold = self.have_data() || held < rules::ANSWER_HOLD_EMPTY;
            Answer::Control(self.sm.setup_answer(n, hold))
        }
    }

    /// "Nothing queued" to the caller's acknowledgement; a chat link goes to rest, the
    /// keep-alive the caller's.
    fn nothing_queued_answer(&mut self) -> (Option<Answer>, bool) {
        self.turn_ended = false;
        let mut resting = false;
        if self.sm.chat {
            self.rest.since = Some(self.now());
            self.rest.ping_mine = false;
            resting = true;
            self.rest.family0 = true;
        }
        (Some(Answer::Control(NOTHING_QUEUED)), resting)
    }

    /// The caller's "nothing queued": the link rests with the keep-alive this station's, or
    /// the claim with data queued here.
    fn nothing_queued_heard(&mut self, what: Option<Name>) -> Option<Answer> {
        self.sm.heard_control(what);
        self.sm.set_state(ListenerState::Data);
        self.rest.since = Some(self.now());
        self.rest.ping_mine = true;
        self.rest.unheard = false;
        if !self.have_data() {
            return None;
        }
        self.rest.claim_t = Some(self.now());
        self.resume_pending = true;
        self.turn_ended = false;
        Some(Answer::Control(CLAIM))
    }

    /// The listener's answer to a frame of the caller's (or a pair, or energy that decoded to
    /// nothing).
    async fn answer_frame(&mut self, frame: Option<&RxFrame>, snr: Option<f64>, pair: Option<&PairHeard>,
                          short: Option<f64>, onset: Option<i64>) -> Option<Answer> {
        if self.now() - self.last_answer_t > RECOVERY_QUIET {
            self.sm.recovery = true;
        }
        if let (Some(w), Some(on)) = (self.ans_window, onset) {
            if on < w.0 {
                let frac = match coro::ask(self, DspQuery::LoudFrac { a: w.0, b: w.1 }).await {
                    DspAnswer::Frac(f) => f,
                    _ => 0.0,
                };
                if frac >= UNHEARD_LOUD {
                    self.sm.answer_unheard();
                }
            }
        }
        self.ans_window = None;
        if frame.is_some() {
            self.own_expect = None;
        }
        let expect = self.sm.expected_level();
        self.sm.set_steer(super::steer_target(&self.p));
        let in_data = self.sm.state() == ListenerState::Data;
        let a = match pair {
            Some(ph) => self.sm.heard_pair(ph.first.as_ref(), frame, snr, ph.failed),
            None => self.sm.heard_frame(frame, snr),
        };
        if in_data {
            // energy as long as a frame that decoded to nothing
            let lost = frame.is_none() && short.is_none() && pair.is_none();
            super::steer_heard(&self.p, expect, &[pair.and_then(|ph| ph.first.as_ref()), frame], lost);
        }
        if let (Some(an), Some(f)) = (a, frame) {
            if an.msg() == Some(code::REPEAT) && !self.sm.chat {
                let base = level_named(self.resend_guess).unwrap_or(f.level);
                self.resend_guess = Some(if self.sm.steer.is_some() {
                    // steered climbs of +2..+4: the sender's repeat drops by the climb, as the
                    // state machine's expectation does
                    self.sm.expected_level()
                } else {
                    rules::repeat_level_table(base).unwrap_or((base - 1).max(1))
                });
                self.prefer = self.resend_guess;
            } else if f.crc_ok {
                self.resend_guess = None;
            }
        } else if frame.is_some_and(|f| f.crc_ok) {
            self.resend_guess = None;
        }
        if self.sm.chat && frame.is_some_and(|f| f.crc_ok && f.partial) {
            self.turn_level = None;
        }
        if let Some(an) = a {
            if an.msg() != Some(code::CLAIM) && an.msg() != Some(code::RATE_HOLD) {
                self.rx_turn_moved = true;
            }
        }
        if let Some(c) = self.sm.caller.clone() {
            if super::note_setup_caller(&mut self.setup_caller, &c) {
                self.setup();
            }
        }
        a.map(Answer::Control)
    }

    async fn run(&mut self) {
        self.setup();
        let mut since = self.sample_at(self.now());
        let mut after: Option<i64> = None;
        loop {
            if self.want_abort && self.linked && !self.resting() {
                self.want_abort = false;
                self.abort_link().await;
                return;
            }
            if self.stop() {
                return;
            }
            let mut look: f64 = if self.state() == ListenerState::Listen { 0.1 } else { 0.5 };
            if let Some(r) = &self.ack_repeat {
                // listening ends in time for the acknowledgement's repeat
                look = (look.min(r.ended + ACK_REPEAT_GAP - self.now())).max(0.05);
            }
            let mut got = self.hear(since, look, after).await;
            if got.is_none() && self.want_abort {
                continue;
            }
            let tx_current = |s: &Self| s.sending && s.txsm.as_ref().map(|t| t.current.is_some()).unwrap_or(false);
            if got.is_none() && tx_current(self) {
                let left = self.poll_due() - self.now();
                if left > 0.05 {
                    got = self.hear(since, left, after).await;
                }
            }
            if got.is_none() && tx_current(self) {
                self.tx_misses += 1;
                if self.tx_misses <= TURN_POLLS {
                    let w = self.poll_due() - self.now();
                    if w > 0.0 {
                        let until = self.now() + w;
                        coro::wait(self, until, BlockKind::Sleep).await;
                    }
                    if self.want_abort {
                        continue;
                    }
                    let t = self.txsm.as_ref().unwrap();
                    // each poll one family lower than the last, from the one below the level's
                    let fam = (rules::ctl_family(self.bw, or_handshake(t.level)) as i32 - 1 - self.tx_polls as i32).max(0) as u8;
                    let msg = t.toggle.msg();
                    let poll = if fam < burst::TWO_TONE {
                        Name::listener(fam, msg)
                    } else {
                        Name::two_tone(Sender::Listener, msg, burst::SHORT_SYNC)
                    };
                    self.tx_polls += 1;
                    let t_fin = self.play(ctl(poll), None, false).await;
                    self.last_poll_end = Some(t_fin);
                    since = self.sample_at(self.now()) - samples(EARLY_REPLY);
                    after = Some(self.sample_at(t_fin));
                    continue;
                }
                self.sending = false;
            }
            if got.is_none() && self.want_disc && self.disc_deadline.map(|d| self.now() > d).unwrap_or(false)
                && !self.sending {
                self.sm.set_state(ListenerState::Done);
                self.push_ev(Ev::Disc(Cause::Local));
                self.host_events().await;
                return;
            }
            if got.is_none() && self.rest.since.is_some() && !self.sending && self.state() == ListenerState::Data
                && !self.want_disc {
                let now = self.now();
                let mut msg: Option<Name> = None;
                if self.have_data() {
                    let gap = if self.rest.unheard { REST_UNHEARD } else { CLAIM_GAP };
                    if now - self.last_answer_t.max(self.last_heard) > gap
                        && self.rest.claim_t.map(|c| now - c > CLAIM_EVERY).unwrap_or(true) {
                        msg = Some(CLAIM);
                        self.rest.claim_t = Some(now);
                        self.resume_pending = true;
                        self.turn_ended = false;
                    }
                } else if self.sm.chat && self.rest.ping_mine && now - self.rest.since.unwrap() > rules::CHAT_PING_AFTER {
                    msg = Some(PING);
                    self.rest.since = Some(now);
                }
                if let Some(m) = msg {
                    let mut m = self.chat_family(m);
                    if m.msg() == Some(code::CLAIM) {
                        if let Some(cp) = self.rest.claim_prev {
                            if self.last_heard < cp {
                                // the last claim went unanswered: this one in family 0
                                m = Name::listener(0, code::CLAIM);
                            }
                        }
                        self.rest.claim_prev = Some(now);
                    }
                    let t_fin = self.play(ctl(m), None, false).await;
                    self.last_answer_t = self.now();
                    since = self.sample_at(self.now()) - samples(EARLY_REPLY);
                    after = Some(self.sample_at(t_fin));
                    continue;
                }
            }
            if got.is_none() && !self.sending && !self.sm.chat && self.state() == ListenerState::Data
                && !self.want_disc {
                // an unanswered claim or acknowledgement goes again
                let now = self.now();
                let due = |r: Option<Repeat>, gap: f64| r.filter(|r| now - r.ended > gap);
                let claim = due(self.claim_repeat, ACK_REPLY_WAIT);
                if let Some(r) = claim.or_else(|| due(self.ack_repeat, ACK_REPEAT_GAP)) {
                    let t = self.play(ctl(r.burst), None, false).await;
                    let again = Some(Repeat { ended: t, ..r });
                    if claim.is_some() {
                        self.claim_repeat = again;
                        self.last_answer_t = self.now();
                    } else {
                        self.ack_repeat = again;
                    }
                    since = self.sample_at(self.now()) - samples(EARLY_REPLY);
                    after = Some(self.sample_at(t));
                    continue;
                }
            }
            let Some(got) = got else {
                if !self.resting() && self.now() - self.last_heard > LINK_TIMEOUT {
                    self.sm.set_state(ListenerState::Done);
                    self.push_ev(Ev::Disc(Cause::Timeout));
                    self.host_events().await;
                    return;
                }
                since = since.max(self.sample_at(self.now()) - 2 * B);
                after = None;
                continue;
            };
            let peer = if self.linked { link_heard(&got) } else { from_peer(&got) };
            if peer {
                self.peer_heard = self.now();
                if self.in_setup() {
                    self.setup_heard = self.now();
                }
            } else if self.linked && !self.resting() && self.now() - self.peer_heard > LINK_TIMEOUT {
                // only bursts that are not the caller's on the link (a connect request is a new
                // call, not the link) for the link timeout
                self.sm.set_state(ListenerState::Done);
                self.push_ev(Ev::Disc(Cause::Timeout));
                self.host_events().await;
                return;
            }
            self.last_heard = self.now();
            let (b0, b1) = match &got {
                Heard::Control { start, end, .. } => (*start, *end),
                Heard::Frame { b0, b1, .. } => (*b0, *b1),
            };
            let mut got = match got {
                Heard::Control { name, .. } => Got::Control(self.answer_as(&name)),
                Heard::Frame { frame, onset, snr, short, pair, .. } => Got::Frame { frame, onset, snr, short, pair },
            };
            if !matches!(got, Got::Frame { frame: None, .. }) {
                // the caller answered
                self.claim_repeat = None;
                self.ack_repeat = None;
            }
            let control = |g: &Got| match g {
                Got::Control(n) => Some(*n),
                Got::Frame { .. } => None,
            };
            let request = control(&got).is_some_and(|n| is_connect_request(&n));
            if request && matches!(self.state(), ListenerState::Listen | ListenerState::Pending | ListenerState::Linking) {
                // named after the caller's reply window has closed: not answered (an answer now
                // would be ignored and could meet the caller's next attempt)
                let took = self.now() - self.time_of(b1);
                let late = took - (REQUEST_REPLY + self.p.request_extra);
                if late > 0.0 {
                    log::warn!("connect request heard too late to answer by {late:.1} s (decode took {took:.1} s)");
                    self.emit(LinkAction::Note(LinkNote::TooLate { by: late, took }));
                    since = b1 + B;
                    after = None;
                    continue;
                }
                self.emit(LinkAction::Note(LinkNote::Incoming));
                self.sm.req_level = self.request_level(control(&got).unwrap(), b0, b1).await;
                self.setup_heard = self.now();
                self.setup_answers = 0;
            }
            match &got {
                Got::Control(n) => {
                    if let Some(f) = n.fam() {
                        self.heard_fam = Some(f);
                    }
                }
                Got::Frame { .. } => {
                    self.heard_fam = Some(burst::TWO_TONE);
                    self.prefer = None;
                }
            }
            let prev_state = self.state();
            if matches!(got, Got::Frame { frame: None, short: Some(s), .. } if s != 0.0)
                && self.state() == ListenerState::Data && !self.sending && self.have_data()
                && self.sm.last_frame_answer().and_then(|a| a.msg()) == Some(code::CLAIM) {
                // a burst too short for a frame after the claim to the caller's last frame is the
                // caller's go-ahead
                got = Got::Control(Name::two_tone(Sender::Caller, code::GO_AHEAD, burst::LONG_SYNC));
            }
            let is_ctl = matches!(got, Got::Control(_));
            let what = control(&got);
            let st = self.state();
            let (ans, resting) = match &got {
                Got::Control(_) => self.answer_control(what, st),
                Got::Frame { frame, onset, snr, short, pair } =>
                    (self.answer_frame(frame.as_ref(), *snr, pair.as_ref(), *short, *onset).await, false),
            };
            let frame = match &got {
                Got::Frame { frame, .. } => frame.as_ref(),
                Got::Control(_) => None,
            };
            let frame_ok = frame.is_some_and(|f| f.crc_ok);
            let rest_goes_on = match &got {
                Got::Control(n) => is_nothing_queued(Some(*n)),
                Got::Frame { frame, .. } => frame.is_none(),
            };
            if !rest_goes_on && !resting {
                self.rest.since = None;
            }
            if frame_ok {
                self.rest.family0 = false;
            }
            if frame_ok && self.sm.chat && frame.unwrap().partial
                && matches!(ans, Some(Answer::Control(a)) if a.msg() == Some(code::ACK)) && !self.sending {
                self.rest.since = Some(self.now());
                self.rest.ping_mine = true;
                self.rest.unheard = true;
            }
            if self.host_events().await {
                return;
            }
            if prev_state != ListenerState::SetupAnnounce && self.state() == ListenerState::SetupAnnounce {
                self.own_draw();
                self.hs_taken = Some(self.now());
                self.kept_stale = true;
            }
            if let Some(a) = ans {
                let (burst, a) = match a {
                    Answer::Frame => match self.turn_frame().await {
                        Some(b) => (b, Answer::Frame),
                        None => {
                            if self.linked {
                                self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
                            } else {
                                self.emit(LinkAction::End { tell: false, busy_after: BusyAfter::Detector });
                            }
                            return;
                        }
                    },
                    Answer::Control(n) => {
                        if matches!(n.msg(), Some(code::GO_AHEAD) | Some(code::ACK)) && !(self.sm.chat && !is_ctl) {
                            self.own_draw();
                        }
                        let n = self.chat_family(n);
                        let mut b = ctl(n);
                        if n == self.disconnect && self.disconnect_tail {
                            b = BurstSpec::Concat(vec![b, BurstSpec::CwId { call: self.mycall.clone(), lead: CW_CALLER_GAP }]);
                        }
                        (b, Answer::Control(n))
                    }
                };
                let end_t = self.time_of(b1);
                if self.mute {
                    return;
                }
                let (start, t_fin) = coro::transmit(self, burst, Some(end_t), vec![]).await;
                if self.in_setup() && !request {
                    self.setup_answers += 1;
                }
                let sent = match a {
                    Answer::Control(n) => Some(n),
                    Answer::Frame => None,
                };
                self.ans_window = if !is_ctl && sent.is_some() {
                    Some((self.sample_at(start), self.sample_at(t_fin)))
                } else {
                    None
                };
                if sent.is_none() {
                    self.last_tx_end = Some(t_fin);
                }
                self.last_tx = if matches!(self.state(), ListenerState::Listen | ListenerState::Pending | ListenerState::Linking) {
                    None
                } else {
                    Some((t_fin, sent.is_none().then_some(self.last_tx_level)))
                };
                let sent_msg = sent.and_then(|n| n.msg());
                if !is_ctl && sent_msg == Some(code::CLAIM) && !self.sm.chat {
                    self.claim_repeat = Some(Repeat { burst: Name::listener(0, code::CLAIM), ended: t_fin });
                }
                if is_ctl && sent_msg == Some(code::ACK) && what.and_then(|n| n.msg()) == Some(code::GO_AHEAD) && !self.sm.chat
                    && self.state() == ListenerState::Data {
                    self.ack_repeat = Some(Repeat { burst: sent.unwrap(), ended: t_fin });
                }
                self.last_answer_t = self.now();
                if sent == Some(self.disconnect) {
                    self.sm.set_state(ListenerState::Done);
                    self.push_ev(Ev::Disc(Cause::Local));
                    self.host_events().await;
                    return;
                }
                since = self.sample_at(self.now()) - samples(EARLY_REPLY);
                after = Some(self.sample_at(t_fin));
            } else {
                since = b1 + B;
                if is_ctl {
                    let n = self.sample_at(self.now());
                    let ll = match coro::ask(self, DspQuery::LastLoud { a: b1, b: n }).await {
                        DspAnswer::Sample(s) => s,
                        _ => b1,
                    };
                    since = since.max(ll + B);
                }
                after = None;
            }
            if self.state() == ListenerState::Done {
                return;
            }
        }
    }
}

impl Driven for Listener {
    fn io(&self) -> &Io {
        &self.io
    }

    fn host_event(&mut self, ev: LinkEvent, kind: BlockKind) -> bool {
        match ev {
            LinkEvent::HostData(d) => {
                self.last_write = d.clone();
                if rules::is_fq_line(&d) {
                    self.fq_written = true;
                    if let Some(t) = self.txsm.as_mut() {
                        t.fq_written();
                    }
                }
                if self.hs_taken.is_some() && self.first_turn_owed && !self.resting() {
                    self.first_turn_write(&d);
                }
                if !self.resting() {
                    let add = if self.sm.compression == Compression::Files { files_units(&d) } else { d };
                    match self.txsm.as_mut() {
                        Some(t) => t.payload.extend(add),
                        None => self.txq.extend(add),
                    }
                }
            }
            LinkEvent::HostDisconnect => {
                if self.linked {
                    if !self.resting() {
                        self.listener_disconnect();
                    } else {
                        self.e_want_disc = true;
                    }
                } else if self.in_setup() {
                    self.want_abort = true;
                }
            }
            LinkEvent::HostAbort => {
                // a listening window or a wait ends at once (a transmission plays out)
                self.want_abort = true;
                return matches!(kind, BlockKind::Listen | BlockKind::EventWait | BlockKind::Sleep);
            }
            LinkEvent::HostDrop => {
                if self.linked && !self.resting() && !self.audio_dead {
                    // dropped on the spot: DISCONNECTED now, nothing more on the air
                    // the link ends at once (DISCONNECTED); the machine goes on listening,
                    // muted, until it next hears something
                    self.mute = true;
                    self.dropped = true;
                    self.sm.set_state(ListenerState::Done);
                    self.linked = false;
                    self.emit(LinkAction::Dropped { busy_after: BusyAfter::After(BUSY_OFF_HEARD) });
                    return false;
                }
                self.want_drop = true;
            }
            LinkEvent::AudioGone => self.audio_dead = true,
            LinkEvent::AudioBack => self.audio_dead = false,
            LinkEvent::HostChanged { urgent } => {
                if urgent {
                    self.urgent = true;
                    return kind == BlockKind::Listen && self.state() == ListenerState::Listen;
                }
                self.changed = true;
            }
            _ => {}
        }
        false
    }

    fn queue(&self) -> QueueView {
        let lis = !self.resting();
        QueueView {
            listener_link: lis,
            listener_txq: match &self.txsm {
                None => self.txq.len(),
                Some(t) => t.payload.len(),
            },
            listener_sending: self.sending,
            ..Default::default()
        }
    }

    fn clean(&mut self, d: CleanDrop) {
        if d == CleanDrop::Listener {
            match self.txsm.as_mut() {
                None => self.txq.clear(),
                Some(t) => {
                    let p = t.pos;
                    t.payload.truncate(p);
                }
            }
        }
    }

    fn at_rest(&self) -> bool {
        self.resting()
    }
}
