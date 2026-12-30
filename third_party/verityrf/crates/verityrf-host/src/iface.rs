//! What the engine needs from the DSP (vara-dsp + verityrf-modem's tx/rx/cq/kiss/cwid) and
//! from the link state machines (verityrf-modem's link_sm/listen_sm, event-driven). The
//! engine owns the audio, the host lines and the timing; these traits own the signal and the
//! protocol decisions. `stub` has stand-ins so the host runs (and is tested) without them.

use verityrf_audio::Input;
pub use crate::activity::LinkNote;
pub use verityrf_modem::constellation::{Constellation, FSK_Y};
pub use crate::weak::Blind;
pub use verityrf_modem::listen_sm::ListenerState;

pub use verityrf_modem::listen_sm::RxFrame;
use verityrf_modem::name::Name;
pub use verityrf_modem::rules::Compression;

/// A control burst's name as heard: one of the link's messages, or a connect request to
/// another of this station's calls (`to`). Written `request`, `caller f0 m26@N1CALL`, ...
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardName {
    pub msg: Name,
    /// The call a connect request is for, when it is another of this station's calls (named
    /// on that call's tones, not the link's).
    pub to: Option<String>,
}

impl HeardName {
    /// One of the link's messages.
    pub fn link(msg: Name) -> HeardName {
        HeardName { msg, to: None }
    }

    /// The message, when it is one of the link's (not a request to another call).
    pub fn on_link(&self) -> Option<Name> {
        self.to.is_none().then_some(self.msg)
    }
}

impl std::fmt::Display for HeardName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.to {
            Some(c) => write!(f, "{}@{c}", self.msg),
            None => write!(f, "{}", self.msg),
        }
    }
}

impl std::str::FromStr for HeardName {
    type Err = verityrf_modem::name::BadName;
    fn from_str(s: &str) -> Result<HeardName, Self::Err> {
        let (m, to) = match s.split_once('@') {
            Some((m, c)) => (m, Some(c.to_string())),
            None => (s, None),
        };
        Ok(HeardName { msg: m.trim().parse()?, to })
    }
}

/// A burst to put on the air, named the way the modem names it.
#[derive(Debug, Clone, PartialEq)]
pub enum BurstSpec {
    /// A control burst by message name (`"caller f0 m46"`, `"listener f2 m14 s4"`,
    /// `"request"`, ...); the DSP knows the link's calls and bandwidth (`LinkSetup`).
    Control { name: String },
    /// A data frame at `level` from its frame bytes (and a pair's second frame); the preamble
    /// stream is the DSP's (one per link, drawn as frames are rendered); `skip` draws first.
    Frame { level: u32, bytes: Vec<u8>, second: Option<Vec<u8>>, skip: u32 },
    /// The CQ / beacon burst for `call`, naming bandwidth `bw`.
    Cq { call: String, bw: u32 },
    /// A KISS broadcast of `content` (type byte first).
    Broadcast { content: Vec<u8> },
    /// The CW ID of `call` after `lead` s of silence.
    CwId { call: String, lead: f64 },
    /// Several pieces in one transmission (a disconnect + CW ID).
    Concat(Vec<BurstSpec>),
    /// Silence, s.
    Silence(f64),
}

/// A rendered burst: 48 kHz samples, and host lines due at sample offsets in it (a KISS
/// broadcast's `BITRATE` per frame, the CQ burst's after its lead-in).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rendered {
    pub audio: Vec<f32>,
    pub marks: Vec<(usize, String)>,
}

/// What the end of a link does to a BUSY that is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BusyAfter {
    /// Left to the busy detector.
    Detector,
    /// BUSY OFF at once.
    Now,
    /// BUSY OFF this many seconds on (at once when not positive).
    After(f64),
}

/// The link's parameters, for the DSP's message book and preamble streams. A listener's
/// caller is empty until a call is answered; `others` are the listener's further calls (their
/// requests are named `request@CALL` / `caller f0 m26@CALL`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkSetup {
    pub caller: String,
    pub listener: String,
    pub bw: u32,
    pub we_call: bool,
    pub others: Vec<String>,
}

/// A pair's first frame as heard with its second (`Heard::Frame::pair`).
#[derive(Debug, Clone, PartialEq)]
pub struct PairHeard {
    /// The first frame when it decoded (None: it did not).
    pub first: Option<RxFrame>,
    /// The second's energy came and nothing decoded.
    pub failed: bool,
}

/// What a listening window heard.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// A control burst named `name` from input sample `start`; `end` is `start` plus the
    /// message's length. `blind`: named by its tones with no energy onset. `reading`: its
    /// control-burst S/N reading (dB, not smoothed) and missed tone slots, when taken.
    Control { name: HeardName, start: i64, end: i64, score: f64, blind: bool, reading: Option<(f64, usize)> },
    /// A frame (None: energy that decoded to nothing) spanning input samples [b0, b1), with
    /// its energy onset, the levels tried (first: the one tried first), its S/N (a good
    /// frame's), `short`: the burst was too short for any level (its length, s), and for a
    /// pair's second frame the first.
    Frame { frame: Option<RxFrame>, b0: i64, b1: i64, onset: Option<i64>, snr: Option<f64>,
            tried: Vec<i32>, short: Option<f64>, pair: Option<PairHeard> },
}

impl Heard {
    pub fn end(&self) -> i64 {
        match self {
            Heard::Control { end, .. } => *end,
            Heard::Frame { b1, .. } => *b1,
        }
    }
}

/// How to listen: from input sample `since` until wall time `until` (a burst whose onset
/// comes before `until` is named or decoded however long that takes), with the machine's
/// hints: `after`, where this station's own last burst ended (input samples; a frame's start
/// is placed from it when the onset is unreliable); `frames`: frames are decoded (else control
/// bursts only); the levels to try, the one preferred and the other's recent level; `pair`: the
/// other station sends two frames per transmission; the message names that may come with no
/// onset.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HearRequest {
    /// From this input sample (None: from now less `EARLY_REPLY`).
    pub since: Option<i64>,
    pub until: f64,
    pub after: Option<i64>,
    pub frames: bool,
    pub levels: Vec<i32>,
    pub prefer: Option<i32>,
    pub recent: Option<i32>,
    pub pair: bool,
    /// In pair mode, a lone good first frame (not partial) waits for its second: the
    /// machine has no pair's first held and answers pairs as a whole.
    pub pair_wait: bool,
    /// The messages the machine expects that may come with no energy onset (named by their
    /// tones alone; the weak-link paths only).
    pub blind: Blind,
    /// The link was made under the noise: its answers and frames are looked for with no onset.
    pub weak: bool,
    /// Wall-time limit for tones-only searches.
    pub blind_deadline: Option<f64>,
    /// droidHPSDR: the caller's whole window for the answer to its burst: at its end it's decided whether one has begun.
    pub reply: bool,
    /// The receive machine's state (the listener's states; a caller's receiver is `Listen`
    /// for control bursts only, else `Data`).
    pub state: Option<ListenerState>,
    /// This station is sending a turn of its own.
    pub sending: bool,
}

/// Questions a link machine asks of the DSP between listening windows (answered at once).
#[derive(Debug, Clone, PartialEq)]
pub enum DspQuery {
    /// Name a control burst in input samples [a, b) (a failed frame's span).
    NameSpan { a: i64, b: i64 },
    /// The connect request's control-burst S/N reading (dB) for the request named `name`
    /// starting at input sample `start` (None: no reading possible).
    RequestReading { name: String, start: i64 },
    /// The end (input sample) of the last loud block in [a, b), else `a`.
    LastLoud { a: i64, b: i64 },
    /// The share of the blocks in [a, b) that are loud.
    LoudFrac { a: i64, b: i64 },
    /// The first block from the one holding sample `from` that is not loud (its first sample).
    QuietFrom { from: i64 },
}

/// The DSP's answers.
#[derive(Debug, Clone, PartialEq)]
pub enum DspAnswer {
    Named(Option<Heard>),
    Reading(Option<f64>),
    Sample(i64),
    Frac(f64),
}

/// The DSP side the engine drives.
pub trait Dsp: Send {
    /// The mode of the next link (receivers built and warmed on first use).
    fn set_mode(&mut self, bw: u32);
    /// A link starts (its message book, its preamble stream).
    fn link(&mut self, setup: &LinkSetup);
    /// Render a burst whole at 48 kHz with peak `amp`.
    fn render(&mut self, burst: &BurstSpec, amp: f32) -> Rendered;
    /// Listen on `input` as asked; `abort` is polled (a host request ends the wait).
    fn hear(&mut self, input: &Input, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard>;
    /// Answer a link machine's question about the input.
    fn query(&mut self, _input: &Input, q: &DspQuery) -> DspAnswer {
        match q {
            DspQuery::NameSpan { .. } => DspAnswer::Named(None),
            DspQuery::RequestReading { .. } => DspAnswer::Reading(None),
            DspQuery::LastLoud { a, .. } => DspAnswer::Sample(*a),
            DspQuery::LoudFrac { .. } => DspAnswer::Frac(0.0),
            DspQuery::QuietFrom { from } => DspAnswer::Sample(*from),
        }
    }
    /// The last good frame's received symbol points since the last call (None: none kept).
    fn take_points(&mut self) -> Option<Constellation> {
        None
    }
    /// The frequency offset of the last burst `hear` returned, when it measured one (a good
    /// frame's correction, a named control burst's offset).
    fn take_offset(&mut self) -> Option<crate::offset::Sample> {
        None
    }
    /// How far the last `hear` fell behind its input at the most: the input that came in while
    /// it worked between two waits, samples (None: not measured).
    fn take_behind(&mut self) -> Option<i64> {
        None
    }
    /// The S/N thresholds per level (dB) of the current mode, for the rate decisions.
    fn snr_thresholds(&self) -> Vec<f64> {
        Vec::new()
    }
}

/// The idle monitor's findings (busy detector, CQ frames, KISS broadcasts heard).
#[derive(Debug, Clone, PartialEq)]
pub enum MonitorEvent {
    Busy(bool),
    /// Lines for the host (`BITRATE (1)  18 bps RX`, `SN x.x`, `CQFRAME call 500`).
    Lines(Vec<String>),
    /// A broadcast heard: its KISS content for the KISS clients.
    Kiss(Vec<u8>),
}

/// The monitor that runs while no link is up (the busy detector, CQ frames, KISS broadcasts heard).
pub trait IdleMonitor: Send {
    /// Look at the input since the last call. `active`: neither a link nor the station's own
    /// burst holds the channel; `cq_wanted`: CHAT ON / LISTEN CQ (CQ frames are reported).
    fn poll(&mut self, input: &Input, active: bool, cq_wanted: bool) -> Vec<MonitorEvent>;
    /// The bandwidth mode the channel is watched in (the passband the busy detector looks at).
    fn set_bw(&mut self, _bw: u32) {}
}

/// Events into a link state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkEvent {
    /// The link starts (caller: the call is asked for; listener: listening for a call).
    Start,
    /// A burst asked for went out: its span on the air (wall times).
    Sent { start: f64, end: f64 },
    /// A listening window heard something, or nothing (`None`) by its end.
    Heard(Option<Heard>),
    /// A wait (`LinkAction::Wait`) ended.
    Waited,
    /// The DSP's answer to `LinkAction::Ask`.
    Answer(DspAnswer),
    /// Bytes from the data port.
    HostData(Vec<u8>),
    HostDisconnect,
    HostAbort,
    /// LISTEN ON/OFF during the call or link: dropped with nothing more on the air.
    HostDrop,
    /// The sound card is gone.
    AudioGone,
    /// The sound card is back after `AudioGone` (input samples coming, output open).
    AudioBack,
    /// While a listener machine waits for a call: `urgent`, a request (CONNECT, CQ, a KISS
    /// broadcast) is waiting (the listening window ends at once); else LISTEN OFF or new
    /// MYCALL calls (taken at the next look). Sent once per change.
    HostChanged { urgent: bool },
}

/// Actions out of a link state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkAction {
    /// Transmit `burst` the turnaround after wall time `after_end` (None: at once), with `lines`
    /// (plus any pending ones) and PTT ON in one write as its audio starts.
    Transmit { burst: BurstSpec, after_end: Option<f64>, lines: Vec<String> },
    /// Listen as asked.
    Listen(HearRequest),
    /// Nothing until wall time `until` (host events are passed in meanwhile; the machine
    /// answers a new action when one ends the wait).
    Wait { until: f64 },
    /// A question for the DSP (answered with `LinkEvent::Answer`).
    Ask(DspQuery),
    /// The link's parameters for the DSP (the message book, the preamble streams).
    Setup(LinkSetup),
    /// The pending lines to the host now, in one write (if any).
    FlushPending,
    /// Lines to the host now, in one write.
    Lines(Vec<String>),
    /// Lines that go with the next PTT ON (CONNECTED, BITRATE, SN, ...); `front` puts them
    /// first (BUFFER).
    Pending { lines: Vec<String>, front: bool },
    /// Received bytes for the data port, `delay` s from now (FIFO).
    Deliver { data: Vec<u8>, delay: f64 },
    /// Received bytes held until this station's next PTT ON (the listener delivers then).
    DeliverAtPtt(Vec<u8>),
    /// The link is up (the engine's `linked`).
    Linked,
    /// The link has ended: `DISCONNECTED` (if `tell`), then a BUSY that is on goes off as
    /// `busy_after` says. The actions after it in the same batch are carried
    /// out, then the machine is done.
    End { tell: bool, busy_after: BusyAfter },
    /// The link has ended under a machine that goes on (LISTEN ON/OFF on a linked listener):
    /// `DISCONNECTED`, then BUSY as `busy_after` says; the machine listens on, muted,
    /// until it next hears something, then ends with `End { tell: false }`.
    Dropped { busy_after: BusyAfter },
    /// After this station's disconnect + CW ID: BUSY ON if the other's ID comes within 1 s, BUSY
    /// OFF `BUSY_OFF_HEARD` after it ends (`announce` false: a listener after its message 3).
    BusyAfterId { announce: bool },
    /// A link event for the activity log.
    Note(LinkNote),
}

/// What CLEANTXBUFFER needs from a running link.
pub use crate::commands::QueueView;

/// A link state machine: events in, actions out.
pub trait LinkMachine: Send {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction>;
    /// The queue for CLEANTXBUFFER.
    fn queue(&self) -> QueueView;
    /// CLEANTXBUFFER's drop.
    fn clean(&mut self, drop: crate::commands::CleanDrop);
    /// A listener machine still waiting for a call (not linked).
    fn at_rest(&self) -> bool;
}

/// The link parameters from the host's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkParams {
    pub mycalls: Vec<String>,
    pub src: String,
    pub dst: String,
    pub bw: u32,
    pub compression: Compression,
    pub cwid: bool,
    /// Caller: a prefixed connect response on an OFF link without CWID is answered with the
    /// bare request (then the short response) before the handshake; off: the handshake follows
    /// any response heard.
    pub two_rounds: bool,
    /// Every call sends a CW ID at the link's end (else only a US-format call).
    pub cw_id_any: bool,
    pub chat: bool,
    pub tries: u32,
    /// The reply window's extra length after a request (P2P SESSION / CHAT ON).
    pub request_extra: f64,
    pub turnaround: f64,
    /// The speed test's level steering of the receive side (None: none).
    pub steer: Option<std::sync::Arc<crate::steer::Steer>>,
}

/// Wall time <-> input sample index (the input stream's clock).
pub trait StreamClock: Send + Sync {
    fn time_of(&self, sample: i64) -> f64;
    fn sample_at(&self, t: f64) -> i64;
}

impl StreamClock for Input {
    fn time_of(&self, sample: i64) -> f64 {
        Input::time_of(self, sample)
    }
    fn sample_at(&self, t: f64) -> i64 {
        Input::sample_at(self, t)
    }
}

/// Builds the link state machines.
pub trait LinkFactory: Send + Sync {
    fn caller(&self, p: &LinkParams, clock: std::sync::Arc<dyn StreamClock>) -> Box<dyn LinkMachine>;
    fn listener(&self, p: &LinkParams, clock: std::sync::Arc<dyn StreamClock>) -> Box<dyn LinkMachine>;
}
