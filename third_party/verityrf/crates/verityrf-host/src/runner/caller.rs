//! The caller's runner: the call (connect requests on the retry cycle), the link's setup and
//! data transfer driven by `CallerSM`, the reply windows after each burst, the idle link (m14
//! every 5 s; on a chat link the m50 keep-alive and the other's claims), the listener's turns
//! (`receive_turn`: its frames decoded, delivered and answered), ABORT / DISCONNECT / LISTEN
//! OFF / a lost sound card, the link timeout and the CW ID rounds.

use std::sync::Arc;

use verityrf_modem::levels;
use verityrf_modem::code::{self, Poll};
use verityrf_modem::link_sm::{self, Action, CallerSM, CallerState, FrameKind};
use verityrf_modem::listen_sm::{self, ListenerSM, ListenerState, RatePolicy};
use verityrf_modem::name::{Name, Sender};
use verityrf_modem::rules::{self, Compression};

use super::coro::{self, BlockKind, Driven, Io, Machine};
use super::*;
use crate::commands::{CleanDrop, QueueView};
use crate::protocol::{bitrate, BUSY_OFF_HEARD, CALL_WAIT, DATA_WAIT, DELIVER_CALLER, ONSET_WAIT,
                      REQUEST_WAIT};

/// FILES: the data as a unit stream (units of at most 32 000 plaintext bytes, each deflated at
/// level 9 when that is smaller, else stored).
pub fn files_units(data: &[u8]) -> Vec<u8> {
    vara_dsp::compress::files_units(data, 9, 32000)
}

/// s the caller's link stays handed over before it sends its go-ahead again (idle, not chat).
const IDLE_HAND_OVER: f64 = 5.0;
/// s the caller listens for the listener's frame after answering its poll.
const POLL_ANSWER_LOOK: f64 = 2.0;
/// s the caller listens for each of the listener's frames in its turn.
const TURN_LOOK: f64 = 1.6;
/// Listening windows in a row with nothing taken that end the listener's turn.
const TURN_QUIET: u32 = 3;
/// s the caller listens after a frame at a level it does not take.
const NOT_TAKEN_LOOK: f64 = 2.5;

/// The resync answer to the listener's poll `p` when its frame did not come: family 1 to the
/// first poll, family 0 to the second.
fn resync(p: Poll) -> Name {
    Name::caller(if p == Poll::B { 0 } else { 1 }, code::RESYNC)
}

/// A listener answer sent by the caller: the same burst with the caller as sender.
fn as_caller(n: Name) -> Name {
    match n {
        Name::Burst { fam, msg, sync, .. } => Name::Burst { sender: Sender::Caller, fam, msg, sync },
        other => other,
    }
}

/// What the caller's ear is told for its next listening window.
#[derive(Default)]
pub(crate) struct Ear {
    pub frames: bool,
    pub candidates: Vec<i32>,
    pub prefer: Option<i32>,
    pub recent: Option<i32>,
    pub blind: Blind,
    pub weak: bool,
    pub blind_deadline: Option<f64>,
    /// droidHPSDR: the window is a burst's whole reply window (`HearRequest::reply`); for the next one only.
    pub reply: bool,
    /// The level of the last frame decoded.
    pub last_good_level: Option<i32>,
    /// The listener's hand-back m14 (its end, input samples).
    pub last_end: Option<i64>,
    /// The receive state machine of the listener's last turn (its pair mode).
    pub pair_sm: Option<ListenerSM>,
}

pub struct Caller {
    io: Io,
    clock: Arc<dyn StreamClock>,
    p: LinkParams,
    bw: u32,
    top: i32,
    send_top: i32,
    comp: Compression,
    thresholds: Vec<f64>,
    sm: CallerSM,
    ear: Ear,
    // the host's requests
    want_drop: bool,
    audio_dead: bool,
    want_abort: bool,
    want_disc: bool,
    /// A host event came since the last `event_wait` (which then returns at once).
    event_came: bool,
    abort_on_disc: bool,
    // the link
    peer_expect: Option<i32>,
    rx_rate: Option<RatePolicy>,
    rx_last: Option<(bool, Option<Name>)>,
    turn_data: Vec<u8>,
    turn_snr: Option<f64>,
    last_write: Vec<u8>,
    turn_reply: Option<Heard>,
    peer_disconnected: bool,
    weak_link: bool,
    /// Preamble draws owed before the caller's next frame.
    skip: u32,
    /// The family the caller's frames ask the listener to answer in.
    fam: rules::ReplyFamily,
    /// The reply windows from the measured reply gaps.
    timing: rules::ReplyTiming,
    /// The caller's last burst whose reply is timed: (its end, its level if a data frame).
    last_tx: Option<(f64, Option<i32>)>,
    /// The listener's turn ended with nothing heard for the link timeout.
    turn_lost: bool,
    /// When the other station was last heard (`from_peer`).
    peer_heard: f64,
    /// CONNECTED has been reported.
    link_up: bool,
    /// Only bursts not the other station's heard for the link timeout: the link is lost.
    peer_lost: bool,
    /// The end of the listener's burst the caller's next burst answers (None: no gap to keep).
    last_reply_end: Option<f64>,
    /// The stream position the last BUFFER line reported.
    acked_before: usize,
    /// When the listener was last heard (a control burst named, or its turn).
    last_heard: f64,
    /// The BUFFER line of an ABORT, sent with the next keying.
    abort_buffer: Option<String>,
    /// When the link went idle.
    idle_since: Option<f64>,
    /// A chat link at rest: the input sample its listening runs from.
    idle_from: Option<i64>,
    /// The level the listener's next frame would come at, from its last turn.
    rx_level: Option<i32>,
}

/// How the caller's run goes on after one of its steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// On to the step's next part.
    Proceed,
    /// Round again from the top.
    Loop,
    /// The link has ended (its end already told).
    Ended,
    /// The state machine is done: the link ends.
    Done,
}

impl Caller {
    pub fn new(p: LinkParams, clock: Arc<dyn StreamClock>) -> Caller {
        let bw = p.bw;
        let top = listen_sm::top_level(bw);
        let send_top = top.max(rules::fs_cap_bw(bw));
        let comp = p.compression;
        let sizes = levels::sizes(bw, send_top);
        let mut sm = CallerSM::new(Vec::new(), sizes);
        sm.registered = true;
        sm.max_level = send_top;
        sm.skip_levels = rules::poll_skip_levels(bw).to_vec();
        sm.resync_cap = if bw == 2300 { Some(rules::POLL_DROP_CAP) } else { None };
        sm.compression = comp;
        sm.hold_open = true;
        sm.bw = Some(bw);
        sm.cwid = p.cwid;
        sm.two_rounds = p.two_rounds;
        sm.poll_until_timeout = true;
        sm.fsk_top = fsk_top(bw);
        sm.request_tries = if p.tries == 0 { DEFAULT_TRIES } else { p.tries };
        sm.disc_msg = if cw_id(&p, &p.src) { code::DISCONNECT_CWID } else { code::DISCONNECT };
        Caller {
            io: Io::default(),
            clock,
            bw,
            top,
            send_top,
            comp,
            thresholds: levels::thresholds(bw),
            sm,
            ear: Ear::default(),
            want_drop: false,
            audio_dead: false,
            want_abort: false,
            want_disc: false,
            // the CONNECT that starts the caller is one
            event_came: true,
            abort_on_disc: false,
            peer_expect: None,
            rx_rate: None,
            rx_last: None,
            turn_data: Vec::new(),
            turn_snr: None,
            last_write: Vec::new(),
            turn_reply: None,
            peer_disconnected: false,
            weak_link: false,
            skip: 0,
            fam: rules::ReplyFamily::default(),
            timing: rules::ReplyTiming::new(bw),
            last_tx: None,
            turn_lost: false,
            peer_heard: 0.0,
            link_up: false,
            peer_lost: false,
            last_reply_end: None,
            acked_before: 0,
            last_heard: 0.0,
            abort_buffer: None,
            idle_since: None,
            idle_from: None,
            rx_level: None,
            p,
        }
    }

    pub fn machine(p: LinkParams, clock: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        let r = Caller::new(p, clock);
        let io = r.io.clone();
        Box::new(Machine::new(io, Box::pin(async move {
            let mut r = r;
            r.run().await;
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

    fn end_link(&self, tell: bool, busy_after: BusyAfter) {
        self.emit(LinkAction::End { tell, busy_after });
    }

    fn pending(&self, line: String) {
        self.emit(LinkAction::Pending { lines: vec![line], front: false });
    }

    fn since_now(&self) -> i64 {
        self.sample_at(self.now()) - samples(EARLY_REPLY)
    }

    async fn hear(&mut self, since: i64, wait: f64, after: Option<i64>) -> Option<Heard> {
        if self.abort_on_disc && self.want_disc {
            return None;
        }
        let pair = self.ear.pair_sm.as_ref().map(|s| s.pair_mode()).unwrap_or(false);
        let req = HearRequest {
            since: Some(since),
            until: self.now() + wait,
            after,
            frames: self.ear.frames,
            levels: self.ear.candidates.clone(),
            prefer: self.ear.prefer,
            recent: self.ear.recent,
            pair,
            pair_wait: false,
            blind: self.ear.blind,
            weak: self.ear.weak,
            blind_deadline: self.ear.blind_deadline,
            reply: std::mem::take(&mut self.ear.reply),
            state: Some(if self.ear.frames { ListenerState::Data } else { ListenerState::Listen }),
            sending: false,
        };
        let got = coro::hear(self, req).await;
        match &got {
            Some(h) if from_peer(h) => self.peer_heard = self.now(),
            Some(_) if self.link_up && self.now() - self.peer_heard > LINK_TIMEOUT => {
                self.peer_lost = true;
                return None;
            }
            _ => {}
        }
        match &got {
            Some(Heard::Control { name, start, reading, .. }) => self.heard_control(name, *start, *reading),
            // only the first thing heard after a timed burst is its reply
            _ => self.last_tx = None,
        }
        if let Some(Heard::Frame { frame: Some(f), .. }) = &got {
            if f.crc_ok {
                self.ear.last_good_level = Some(f.level);
            }
        }
        got
    }

    async fn transmit(&mut self, burst: BurstSpec, after_end: Option<f64>, lines: Vec<String>) -> f64 {
        self.last_tx = None;
        coro::transmit(self, burst, after_end, lines).await.1
    }

    /// A control burst of the listener's heard: the reply gap to the caller's last timed burst,
    /// and its reading (the family the caller's frames ask for; in the handshake state, the setup
    /// level's reading).
    fn heard_control(&mut self, name: &HeardName, start: i64, reading: Option<(f64, usize)>) {
        if let Some((t_end, lvl)) = self.last_tx.take().filter(|&(t, _)| self.time_of(start) - t <= rules::REPLY_GAP_MAX) {
            let gap = self.time_of(start) - t_end;
            log::debug!("reply gap {gap:.3} s after this station's {}", lvl.map_or("control burst".to_string(), |l| format!("L{l} frame")));
            match lvl {
                Some(l) => self.timing.ack(l, gap),
                None => self.timing.ctrl(gap),
            }
        }
        let Some(n) = name.on_link() else { return };
        if let Some((r, missed)) = reading {
            self.sm.reply_family = self.fam.heard(r, missed, crate::hearing::burst_family(&n));
            log::debug!("{name}: reading {r:.1} dB, {missed} missed -> family {}", self.sm.reply_family);
            if self.sm.state == CallerState::Handshake {
                self.sm.setup_snr = self.fam.snr();
            }
        }
    }

    async fn event_wait(&mut self, secs: f64) {
        if !self.event_came {
            let until = self.now() + secs;
            coro::wait(self, until, BlockKind::EventWait).await;
        }
        self.event_came = false;
    }

    /// A lost link: a US-format call (or every call with the CW ID set) still sends its ID.
    async fn timeout_id(&mut self) {
        self.emit(LinkAction::Note(LinkNote::Timeout));
        if cw_id(&self.p, &self.p.src) && !self.audio_dead {
            let call = self.p.src.clone();
            self.transmit(BurstSpec::CwId { call, lead: CW_TIMEOUT_LEAD }, None, vec![]).await;
        }
    }

    fn stream_len(&self) -> usize {
        self.sm.payload.len()
    }

    async fn run(&mut self) {
        self.last_heard = self.now();
        self.peer_heard = self.last_heard;
        loop {
            match self.host_requests().await {
                Step::Proceed => {}
                Step::Loop => continue,
                Step::Ended => return,
                Step::Done => break,
            }
            match self.idle().await {
                Step::Proceed => {}
                Step::Loop => continue,
                Step::Ended => return,
                Step::Done => break,
            }
            let Some(s) = self.sm.next() else { break };
            let t_end = match self.send(&s).await {
                Ok(t) => t,
                Err(Step::Loop) => continue,
                Err(_) => return,
            };
            match self.reply_round(&s, t_end).await {
                Step::Proceed | Step::Loop => {}
                Step::Ended => return,
                Step::Done => break,
            }
        }
        self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
    }

    /// The host's DROP, a lost sound card, a lost link and the host's ABORT (on a link: the
    /// queue dropped and the disconnect next).
    async fn host_requests(&mut self) -> Step {
        if self.want_drop || self.audio_dead {
            self.end_link(true, BusyAfter::Now);
            return Step::Ended;
        }
        if self.peer_lost && !self.want_abort {
            self.timeout_id().await;
            self.end_link(true, BusyAfter::Now);
            return Step::Ended;
        }
        if self.want_abort {
            self.want_abort = false;
            if self.link_up && !matches!(self.sm.state, CallerState::Disconnect | CallerState::Done) {
                if self.sm.pos != self.acked_before {
                    self.abort_buffer = Some(format!("BUFFER {}", self.stream_len() - self.sm.pos));
                    self.acked_before = self.sm.pos;
                }
                self.sm.abort();
                return Step::Loop;
            }
            self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
            return Step::Ended;
        }
        Step::Proceed
    }

    /// The idle link: data queued resumes it; a chat link listens for the listener's claim or
    /// acknowledgement and owes the keep-alive; an open link hands the channel over after
    /// `IDLE_HAND_OVER`; the host's DISCONNECT goes next.
    async fn idle(&mut self) -> Step {
        if self.sm.state != CallerState::Idle {
            self.idle_since = None;
            self.idle_from = None;
            return Step::Proceed;
        }
        if self.idle_since.is_none() {
            self.idle_since = Some(self.now());
        }
        self.sm.more_data();
        if self.sm.state == CallerState::Idle && !self.want_disc && self.sm.chat {
            if self.sm.rest.ping_owed && self.now() - self.idle_since.unwrap() > rules::CHAT_PING_AFTER {
                self.sm.go(CallerState::ChatPing);
                self.idle_since = None;
            } else {
                match self.chat_rest().await {
                    Step::Proceed => {}
                    other => return other,
                }
            }
        } else if self.sm.state == CallerState::Idle && !self.want_disc {
            if self.now() - self.idle_since.unwrap() > IDLE_HAND_OVER {
                self.sm.go(CallerState::HandOver);
                self.idle_since = None;
            } else {
                self.event_wait(0.1).await;
                return Step::Loop;
            }
        }
        if self.want_disc {
            self.sm.disconnect();
        }
        if self.sm.state != CallerState::Idle {
            self.idle_from = None;
        }
        Step::Proceed
    }

    /// A chat link at rest: the listener's claim (its turn), its acknowledgement of the
    /// keep-alive, or its disconnect.
    async fn chat_rest(&mut self) -> Step {
        if self.idle_from.is_none() {
            self.idle_from = Some(self.sample_at(self.now()));
        }
        self.ear.frames = false;
        self.abort_on_disc = true;
        let got = self.hear(self.idle_from.unwrap(), 0.1, None).await;
        self.abort_on_disc = false;
        let Some(got) = got else {
            if self.want_disc {
                self.sm.disconnect();
            }
            return Step::Loop;
        };
        self.idle_from = Some(got.end());
        let name = match &got {
            Heard::Control { name, .. } => Some(name.msg),
            _ => None,
        };
        let msg = name.and_then(|n| n.msg());
        if let Some(f) = name.and_then(|n| n.fam()) {
            self.sm.heard_family = Some(f);
        }
        if msg == Some(code::DISCONNECT) {
            self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
            return Step::Ended;
        }
        if !matches!(msg, Some(code::CLAIM) | Some(code::ACK)) {
            return Step::Loop;
        }
        self.last_reply_end = Some(self.time_of(got.end()));
        if msg == Some(code::CLAIM) {
            self.sm.go(CallerState::ChatGrant);
        } else {
            self.sm.chat_ack_heard();
        }
        self.idle_since = None;
        Step::Proceed
    }

    /// The burst `s` on the air, with its host lines; its end. `Err`: the link ended (the
    /// disconnect sent) or the next burst follows at once.
    async fn send(&mut self, s: &link_sm::Send) -> Result<f64, Step> {
        let mut lines: Vec<String> = Vec::new();
        let sent = s.control_name();
        let mut burst = if let Some(n) = sent {
            ctl(n)
        } else {
            let expect = rules::expect_level(
                self.comp, rules::is_fs_line(&self.last_write), self.turn_snr,
                Some(&self.thresholds), true, self.send_top, self.bw,
                self.ear.last_good_level);
            self.sm.set_expect(expect, s);
            let src = self.p.src.clone();
            let body = self.sm.body(s, &src, self.comp).unwrap_or_default();
            let second = s.second.as_ref().map(|s2| self.sm.body(s2, &src, self.comp).unwrap_or_default());
            if s.frame_kind() == Some(FrameKind::Handshake) {
                lines = vec!["UNENCRYPTED LINK".into(), bitrate(4, self.bw, "TX")];
            } else {
                lines = vec![bitrate(s.level as u32, self.bw, "TX")];
            }
            let skip = std::mem::take(&mut self.skip);
            BurstSpec::Frame { level: s.level as u32, bytes: body, second, skip }
        };
        // BUFFER with the first keying after an ack, whatever the burst: on a chat link the
        // last frame's m49 is answered with the channel (m14), and clients wait for
        // `BUFFER 0` before they write or disconnect
        let acked = self.sm.pos;
        if acked != self.acked_before {
            lines.insert(0, format!("BUFFER {}", self.stream_len() - acked));
            self.acked_before = acked;
        }
        if let Some(b) = self.abort_buffer.take() {
            lines.insert(0, b);
        }
        let caller_sent = |msg: u8| sent.is_some_and(|n| n.is(Sender::Caller, msg));
        if caller_sent(code::DISCONNECT_CWID) {
            burst = BurstSpec::Concat(vec![burst, BurstSpec::CwId { call: self.p.src.clone(), lead: CW_CALLER_GAP }]);
        }
        if self.sm.state == CallerState::Request {
            self.emit(LinkAction::Note(LinkNote::Calling { peer: self.p.dst.clone(), n: self.sm.tries + 1,
                                                           of: self.sm.request_tries }));
        }
        let t_end = self.transmit(burst, self.last_reply_end, lines).await;
        // replies are timed once the link is up (the connect and the handshake frame's
        // answers take their own time)
        self.last_tx = if matches!(self.sm.state, CallerState::Request | CallerState::Short | CallerState::Handshake) {
            None
        } else {
            Some((t_end, s.is_frame().then_some(s.level)))
        };
        self.last_reply_end = None;
        if caller_sent(code::DISCONNECT) || caller_sent(code::DISCONNECT_CWID) {
            self.sm.sent_disconnect();
            self.end_link(true, BusyAfter::Now);
            if caller_sent(code::DISCONNECT_CWID) {
                self.emit(LinkAction::BusyAfterId { announce: true });
            }
            return Err(Step::Ended);
        }
        if self.sm.chat && self.sm.state == CallerState::ChatNothingQueued && self.sm.want_disconnect {
            self.sm.reply_action(None);
            return Err(Step::Loop);
        }
        Ok(t_end)
    }

    /// s after the end of burst `s` (sent in state `st`) for the listener's answer to start.
    fn reply_wait(&self, s: &link_sm::Send, st: CallerState) -> f64 {
        let fam0_poll = s.control_name().is_some_and(|n| n.sender() == Some(Sender::Caller) && n.fam() == Some(0)
                                                         && n.msg().and_then(Poll::from_msg).is_some());
        if s.is_frame() && st == CallerState::Data {
            self.timing.frame_wait(s.level, DATA_WAIT)
        } else if st == CallerState::Request {
            CALL_WAIT + self.p.request_extra
        } else if fam0_poll {
            self.timing.ctrl_wait(REQUEST_WAIT)
        } else {
            self.timing.ctrl_wait(ONSET_WAIT)
        }
    }

    /// The ear for the answer to a burst sent in state `st` (frames looked for while
    /// `frames_ok`), until `deadline`.
    fn set_reply_ear(&mut self, st: CallerState, frames_ok: bool, deadline: f64) {
        self.ear.frames = frames_ok;
        self.ear.reply = true;
        self.ear.candidates = (1..=self.send_top).collect();
        self.ear.prefer = self.sm.expect;
        // the connect responses may be named with no energy onset (and, in the handshake
        // state or on a link made under the noise, the listener's single-tone answers)
        self.ear.blind = if matches!(st, CallerState::Request | CallerState::Short) {
            Blind::Responses
        } else if st == CallerState::Handshake || self.weak_link {
            Blind::ListenerF01
        } else {
            Blind::None
        };
        self.ear.weak = self.weak_link;
        if st == CallerState::Request && self.sm.tries == 0 {
            self.weak_link = false;
            self.ear.weak = false;
        }
        self.ear.recent = self.rx_level;
        self.ear.blind_deadline = if st == CallerState::Request { Some(deadline) } else { None };
    }

    /// The listener's answer to burst `s` (ended at `t_end`): its disconnect, its poll of a
    /// frame of its own, its turn's first frame, or a control burst (or nothing) for the state
    /// machine.
    async fn reply_round(&mut self, s: &link_sm::Send, t_end: f64) -> Step {
        let since = self.since_now();
        let st = self.sm.state;
        let wait = self.reply_wait(s, st);
        // states whose answer may be the listener's turn's first frame
        let frames_ok = matches!(st, CallerState::SetupAnnounce | CallerState::SetupConfirm | CallerState::SetupClaim
            | CallerState::HandOver | CallerState::NothingQueued | CallerState::IdleAck | CallerState::Grant
            | CallerState::Resume | CallerState::ChatGrant);
        self.set_reply_ear(st, frames_ok, t_end + wait);
        let w = (t_end + wait - self.now()).max(0.1);
        let after = self.sample_at(t_end);
        let mut got = self.hear(since, w, Some(after)).await;
        if let Some(Heard::Control { blind: true, .. }) = &got {
            if matches!(st, CallerState::Request | CallerState::Short | CallerState::Handshake) {
                self.weak_link = true;
            }
        }
        let mut name: Option<Name> = None;
        if let Some(Heard::Control { name: heard, end, .. }) = got.clone() {
            let n = Some(heard.msg);
            name = n;
            self.last_reply_end = Some(self.time_of(end));
            let cwid_follows = n.is_some_and(|n| is_listener_disconnect_cwid(&n));
            let disconnect = n.is_some_and(|n| is_listener_disconnect(&n));
            if cwid_follows || disconnect {
                self.emit(LinkAction::Note(LinkNote::PeerQrt));
            }
            if cwid_follows {
                if cw_id(&self.p, &self.p.src) && !self.audio_dead {
                    let call = self.p.src.clone();
                    self.transmit(BurstSpec::CwId { call, lead: CW_CALLER_HOLD }, self.last_reply_end, vec![]).await;
                    self.end_link(true, BusyAfter::Now);
                } else {
                    self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
                }
                return Step::Ended;
            }
            if disconnect {
                self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
                return Step::Ended;
            }
            if let Some(poll) = n.as_ref().filter(|_| frames_ok).and_then(listener_poll) {
                let ans = match &self.rx_last {
                    Some((true, Some(a))) => *a,
                    _ => resync(poll),
                };
                self.transmit(ctl(ans), self.last_reply_end, vec![]).await;
                let since = self.since_now();
                let after = self.sample_at(self.now());
                got = self.hear(since, POLL_ANSWER_LOOK, Some(after)).await;
                if !matches!(got, Some(Heard::Frame { .. })) {
                    return Step::Loop;
                }
            }
        }
        if let (Some(g @ Heard::Frame { .. }), true) = (got, frames_ok) {
            return self.listener_turn(g).await;
        }
        self.on_reply(name).await
    }

    /// The listener's turn, from its first frame `g`; then the caller's next state.
    async fn listener_turn(&mut self, g: Heard) -> Step {
        self.ear.prefer = None;
        self.peer_disconnected = false;
        let rx_before = self.rx_level;
        self.turn_reply = None;
        let (first_level, lvl_next, handed_back) = self.receive_turn(g).await;
        if self.turn_lost {
            self.timeout_id().await;
            self.end_link(true, BusyAfter::Now);
            return Step::Ended;
        }
        self.rx_level = lvl_next;
        self.last_heard = self.now();
        if let Some(tr) = self.turn_reply.take() {
            self.rx_level = rx_before;
            let n = match &tr {
                Heard::Control { name, .. } => Some(name.msg),
                _ => unreachable!(),
            };
            self.last_reply_end = Some(self.time_of(tr.end()));
            self.sm.reply_action(n);
            return Step::Loop;
        }
        if self.peer_disconnected {
            self.emit(LinkAction::Note(LinkNote::PeerQrt));
            self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
            return Step::Ended;
        }
        self.sm.other_turn_done();
        if handed_back {
            self.skip += 1;
        }
        let left = self.sm.pos < self.stream_len();
        let lvl = first_level.or(self.rx_level);
        if let Some(pe) = level_named(self.peer_expect) {
            self.sm.level = pe.min(self.send_top).max(1);
        } else if let Some(l) = lvl {
            self.sm.level = rules::turn_level(l.min(16), self.comp, rules::is_fs_line(&self.turn_data),
                                              self.turn_snr, Some(&self.thresholds));
        }
        if left {
            // the hand-back is the go-ahead to the caller's m49: a queue that fits one
            // frame above the turn cap is held for once more (m49 again)
            let held = handed_back && !self.sm.chat && self.sm.go_ahead();
            self.sm.go(if handed_back && !held { CallerState::Data } else { CallerState::Resume });
            self.sm.holds = 0;
        } else {
            self.sm.go(if handed_back { CallerState::IdleAck } else { CallerState::Idle });
        }
        self.last_reply_end = match (handed_back, self.ear.last_end) {
            (true, Some(e)) => Some(self.time_of(e)),
            _ => None,
        };
        self.idle_since = if self.sm.state == CallerState::Idle { Some(self.now()) } else { None };
        Step::Loop
    }

    /// The state machine on the listener's control burst `name` (None: nothing heard): the link
    /// up, given up or done.
    async fn on_reply(&mut self, name: Option<Name>) -> Step {
        let prev = self.sm.state;
        if name.is_some() {
            self.last_heard = self.now();
        } else if self.sm.polling && self.link_up && self.now() - self.last_heard > LINK_TIMEOUT {
            self.timeout_id().await;
            self.end_link(true, BusyAfter::Now);
            return Step::Ended;
        }
        let action = self.sm.reply_action(name);
        if matches!(prev, CallerState::SetupClaim | CallerState::Resume) && matches!(action, Action::Next | Action::Hold)
            && name.and_then(|n| n.msg()) == Some(code::GO_AHEAD) {
            self.skip += 1;
        }
        if action == Action::Connected {
            self.link_up = true;
            self.peer_heard = self.now();
            let line = format!("CONNECTED {} {} {}", self.p.src, self.p.dst, self.bw);
            self.pending(line);
        }
        if self.sm.state == CallerState::Failed {
            if self.link_up && !(self.want_disc || self.sm.want_disconnect) {
                while self.now() - self.last_heard < LINK_TIMEOUT
                    && !(self.want_drop || self.audio_dead || self.want_abort) {
                    self.event_wait(0.2).await;
                }
                self.timeout_id().await;
            }
            self.end_link(true, BusyAfter::Now);
            return Step::Ended;
        }
        if self.sm.state == CallerState::Done {
            return Step::Done;
        }
        Step::Loop
    }

    /// The listener's turn (it answered the caller's queue-empty burst with a frame): decode,
    /// deliver, answer each frame — a rate command from the caller's S/N, `caller f1 m2` for a
    /// failed frame, `caller f2 m49 s4` (m50 on a chat link) for its last (partial) frame — until
    /// it hands the turn back with m14. With the hand-back owed after the caller's m49 and nothing
    /// heard, the m49 goes again as `caller f0 m49` every ACK_REPLY_WAIT after the last one's end,
    /// until the link timeout. Returns (the level of its first frame, the level its next frame
    /// would come at, whether it handed the turn back).
    async fn receive_turn(&mut self, got: Heard) -> (Option<i32>, Option<i32>, bool) {
        let mut rsm = ListenerSM::new(&self.p.src);
        rsm.bw = self.bw;
        rsm.top = self.top;
        rsm.set_state(ListenerState::Data);
        rsm.compression = self.comp;
        rsm.pair_answers = false;
        if self.rx_rate.is_none() {
            self.rx_rate = Some(RatePolicy::new(self.bw, self.sm.registered));
        }
        rsm.rate = self.rx_rate.take();
        self.ear.pair_sm = Some(rsm);
        let r = self.turn_loop(got).await;
        self.rx_rate = self.ear.pair_sm.as_mut().and_then(|s| s.rate.take());
        r
    }

    fn rsm(&mut self) -> &mut ListenerSM {
        self.ear.pair_sm.as_mut().unwrap()
    }

    async fn turn_loop(&mut self, got: Heard) -> (Option<i32>, Option<i32>, bool) {
        let bw = self.bw;
        let skip_levels = rules::poll_skip_levels(bw);
        self.turn_data.clear();
        self.turn_snr = None;
        let mut got = Some(got);
        let mut quiet = 0;
        let mut level: Option<i32> = None;
        let mut first: Option<i32> = None;
        let mut resend: Option<(i32, i32)> = None;
        let mut guess: Option<i32> = None;
        let mut fail_level: Option<i32> = None;
        self.ear.last_end = None;
        let mut taken = false;
        // the end of the caller's m49 to the listener's last (partial) frame while its hand-back is
        // owed; unanswered for ACK_REPLY_WAIT, the m49 goes again in family 0 until the link
        // timeout
        let mut claim_end: Option<f64> = None;
        let mut heard_at = self.now();
        loop {
            if self.peer_lost {
                self.turn_lost = true;
                return (first, level, false);
            }
            if self.want_abort || self.want_drop || self.audio_dead {
                return (first, level, false);
            }
            let mut wait = TURN_LOOK;
            if got.is_some() {
                heard_at = self.now();
            }
            match got.clone() {
                None if claim_end.is_some() && !self.sm.chat => {
                    if self.want_disc || self.want_abort || self.want_drop || self.audio_dead {
                        return (first, level, false);
                    }
                    if self.now() - heard_at > LINK_TIMEOUT {
                        self.turn_lost = true;
                        return (first, level, false);
                    }
                    let due = claim_end.unwrap() + ACK_REPLY_WAIT;
                    if self.now() >= due {
                        let t = self.transmit(ctl(Name::caller(0, code::CLAIM)), None, vec![]).await;
                        claim_end = Some(t);
                    } else {
                        wait = (due - self.now()).clamp(0.1, TURN_LOOK);
                    }
                }
                None => {
                    quiet += 1;
                    if quiet >= TURN_QUIET {
                        return (first, level, false);
                    }
                }
                Some(Heard::Control { name, end, .. }) => {
                    let n = Some(name.msg);
                    if let Some(f) = n.and_then(|n| n.fam()) {
                        self.sm.heard_family = Some(f);
                    }
                    if n.is_some_and(|n| is_listener_hand_back(&n)) {
                        self.ear.last_end = Some(end);
                        return (first, level, true);
                    }
                    let chat_msg = if self.sm.chat { n.and_then(|n| n.msg()) } else { None };
                    if chat_msg == Some(code::NOTHING_QUEUED) {
                        return (first, level, false);
                    }
                    if chat_msg == Some(code::CLAIM) {
                        let go_ahead = self.sm.chat_ctl(code::GO_AHEAD);
                        let t = self.time_of(end);
                        self.transmit(ctl(go_ahead), Some(t), vec![]).await;
                        quiet = 0;
                        let since = self.since_now();
                        let after = self.sample_at(self.now());
                        got = self.hear(since, TURN_LOOK, Some(after)).await;
                        continue;
                    }
                    if n.is_some_and(|n| is_listener_disconnect(&n)) {
                        self.peer_disconnected = true;
                        return (first, level, false);
                    }
                    if !taken && !self.sm.chat && matches!(self.sm.state, CallerState::HandOver | CallerState::Grant)
                        && n.and_then(|n| n.msg()) == Some(code::ACK) {
                        self.turn_reply = got.clone();
                        return (first, level, false);
                    }
                    if let Some(poll) = n.as_ref().and_then(listener_poll).filter(|_| self.rx_last.is_some()) {
                        let last_ans = self.rx_last.as_ref().unwrap().1;
                        let rsm = self.rsm();
                        rsm.recovery = true;
                        let ok_last = last_ans.is_some() && poll != rsm.toggle;
                        let ans = if ok_last { last_ans.unwrap() } else { resync(poll) };
                        if !ok_last {
                            rsm.toggle = rsm.toggle.other();
                            if let Some(fl) = fail_level {
                                guess = Some(rules::poll_drop_level(fl, 0, skip_levels));
                                self.ear.prefer = guess;
                                self.ear.recent = None;
                            }
                        }
                        let t = self.time_of(end);
                        let t_end = self.transmit(ctl(ans), Some(t), vec![]).await;
                        if claim_end.is_some() {
                            claim_end = Some(t_end);
                        }
                        quiet = 0;
                        let since = self.since_now();
                        let after = self.sample_at(self.now());
                        got = self.hear(since, TURN_LOOK, Some(after)).await;
                        continue;
                    }
                    quiet += 1;
                    if quiet >= TURN_QUIET {
                        return (first, level, false);
                    }
                }
                Some(Heard::Frame { frame, b0, b1, onset, snr, tried, pair, short, .. }) => {
                    quiet = 0;
                    resend = None;
                    let ok = frame.as_ref().map(|f| f.crc_ok).unwrap_or(false);
                    if !taken && !ok {
                        let a = b0.min(onset.unwrap_or(b0)) - B;
                        if let DspAnswer::Named(Some(named)) = coro::ask(self, DspQuery::NameSpan { a, b: b1 }).await {
                            got = Some(named);
                            continue;
                        }
                    }
                    if let Some(f) = &frame {
                        if listen_sm::not_taken(bw).contains(&f.level) {
                            self.rx_last = Some((false, None));
                            fail_level = Some(f.level);
                            let mut since = self.since_now();
                            let k = match coro::ask(self, DspQuery::QuietFrom { from: b1 }).await {
                                DspAnswer::Sample(k) => k,
                                _ => b1,
                            };
                            since = since.max(b1 + B).max(k);
                            let after = self.sample_at(self.now());
                            got = self.hear(since, NOT_TAKEN_LOOK, Some(after)).await;
                            continue;
                        }
                    }
                    if first.is_none() {
                        if let Some(f) = &frame {
                            first = Some(f.level);
                        }
                    }
                    let steer = super::steer_target(&self.p);
                    let expect = self.rsm().expected_level();
                    self.rsm().set_steer(steer);
                    let in_data = self.rsm().state() == ListenerState::Data;
                    let mut ans = match &pair {
                        Some(ph) => self.rsm().heard_pair(ph.first.as_ref(), frame.as_ref(), snr, false),
                        None => self.rsm().heard_frame(frame.as_ref(), snr),
                    };
                    if in_data {
                        // energy as long as a frame that decoded to nothing
                        let lost = frame.is_none() && short.is_none() && pair.is_none();
                        super::steer_heard(&self.p, expect, &[pair.as_ref().and_then(|ph| ph.first.as_ref()), frame.as_ref()], lost);
                    }
                    taken = taken || ok;
                    if !ok {
                        self.rsm().recovery = true;
                    }
                    if let Some(f) = frame.as_ref().filter(|f| f.crc_ok && f.partial) {
                        if let Some(x) = level_named(f.extra) {
                            self.peer_expect = Some(x as i32);
                        }
                    }
                    let partial_ok = frame.as_ref().map(|f| f.crc_ok && f.partial).unwrap_or(false);
                    if partial_ok {
                        let asked = listen_sm::asked_family(frame.as_ref().unwrap());
                        let a = listen_sm::ack_in(if self.sm.chat { code::ACK } else { code::CLAIM }, asked);
                        ans = Some(as_caller(a));
                    } else if !ok {
                        ans = Some(Name::caller(1, code::REPEAT));
                    } else {
                        ans = ans.map(as_caller);
                    }
                    self.rx_last = Some((ok, ans));
                    level = if ok { Some(self.rsm().expected_level()) } else { None };
                    if !ok && !tried.is_empty() {
                        let base = guess.unwrap_or(tried[0]);
                        // steered climbs of +2..+4: the sender's repeat drops by the climb, as
                        // the state machine's expectation does
                        let g = if steer.is_some() && frame.is_some() { self.rsm().expected_level() } else { rules::repeat_level(base, 0, skip_levels) };
                        guess = Some(g);
                        resend = Some((g, base));
                        fail_level = Some(base);
                    } else if ok {
                        guess = None;
                    }
                    let evs = self.rsm().take_events();
                    for e in evs {
                        match e {
                            listen_sm::LinkEvent::Sn(v) => self.pending(format!("SN {}", f1(v))),
                            listen_sm::LinkEvent::Bitrate(l) => self.pending(bitrate(l as u32, self.p.bw, "RX")),
                            listen_sm::LinkEvent::Data(d) => {
                                self.turn_data.extend_from_slice(&d);
                                self.emit(LinkAction::Deliver { data: d, delay: DELIVER_CALLER });
                            }
                            _ => {}
                        }
                    }
                    if ok {
                        if let Some(v) = snr {
                            self.turn_snr = Some(v);
                        }
                    }
                    let t = self.time_of(b1);
                    let burst = BurstSpec::Control { name: ans.map(|a| a.to_string()).unwrap_or_default() };
                    let t_end = self.transmit(burst, Some(t), vec![]).await;
                    claim_end = (partial_ok && !self.sm.chat).then_some(t_end);
                }
            }
            self.ear.frames = true;
            self.ear.candidates = match level {
                None => (1..=self.send_top).collect(),
                Some(l) => ((l - 4).max(1)..=l).collect(),
            };
            match (level, resend) {
                (Some(l), _) => {
                    self.ear.prefer = Some(l);
                    self.ear.recent = None;
                }
                (None, Some((g, b))) => {
                    self.ear.prefer = Some(g);
                    self.ear.recent = Some(b);
                }
                (None, None) => {
                    self.ear.prefer = None;
                    self.ear.recent = None;
                }
            }
            let since = self.since_now();
            let after = self.sample_at(self.now());
            got = self.hear(since, wait, Some(after)).await;
        }
    }
}

/// The highest FSK level of mode `bw`.
pub fn fsk_top(bw: u32) -> i32 {
    if bw == 500 { 3 } else { 4 }
}

/// Whether `call` (this station's side of a link) sends a CW ID at the link's end.
pub fn cw_id(p: &LinkParams, call: &str) -> bool {
    p.cw_id_any || verityrf_modem::cwid::is_us_call(call)
}

impl Driven for Caller {
    fn io(&self) -> &Io {
        &self.io
    }

    fn host_event(&mut self, ev: LinkEvent, kind: BlockKind) -> bool {
        match ev {
            LinkEvent::HostData(d) => {
                self.last_write = d.clone();
                if rules::is_fq_line(&d) {
                    self.sm.fq_written();
                }
                if self.comp == Compression::Files {
                    self.sm.payload.extend(files_units(&d));
                } else {
                    self.sm.payload.extend(d);
                }
                self.sm.more_data();
                self.event_came = true;
            }
            LinkEvent::HostDisconnect => {
                self.want_disc = true;
                self.sm.disconnect();
                self.event_came = true;
            }
            LinkEvent::HostAbort => {
                self.want_abort = true;
                self.event_came = true;
            }
            LinkEvent::HostDrop => {
                self.want_drop = true;
                self.event_came = true;
            }
            LinkEvent::AudioGone => {
                self.audio_dead = true;
                self.event_came = true;
            }
            _ => return false,
        }
        match kind {
            BlockKind::EventWait => true,
            BlockKind::Listen => self.abort_on_disc && self.want_disc,
            _ => false,
        }
    }

    fn queue(&self) -> QueueView {
        QueueView {
            stream: self.sm.payload.len(),
            caller_pos: Some(self.sm.pos),
            caller_sending: matches!(self.sm.state, CallerState::Data | CallerState::Resume | CallerState::Disconnect),
            caller_on_frame: self.sm.current.as_ref().map(|c| c.is_frame()).unwrap_or(false),
            ..Default::default()
        }
    }

    fn clean(&mut self, d: CleanDrop) {
        if let CleanDrop::CallerFrom(p) = d {
            self.sm.payload.truncate(p);
        }
    }

    fn at_rest(&self) -> bool {
        false
    }
}
