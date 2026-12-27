//! The link runners: `LinkMachine`s over the caller and listener state machines
//! (verityrf-modem's `CallerSM` / `ListenerSM`). They hold the link's timing — the reply
//! windows and deadlines, polls of an unanswered frame, the idle and chat keep-alives, the link
//! timeout, the CW ID rounds — and the host lines that go with each step; the engine carries
//! out their transmissions, listening windows and waits (`coro`).

mod caller;
mod coro;
mod listener;

use std::sync::Arc;

use verityrf_modem::code::{self, Poll};
use verityrf_modem::name::{self as burst, Name, Sender};

use crate::iface::*;

pub use caller::Caller;
pub use coro::Machine;
pub use listener::Listener;

/// The speed test's steering for the frames about to be heard: the level the receive state
/// machine moves the sender toward (None: its own rate decision).
fn steer_target(p: &LinkParams) -> Option<i32> {
    p.steer.as_ref().and_then(|s| s.target()).map(|t| t as i32)
}

/// The data frames just heard to the speed test's steering (a failed frame of unknown level at
/// `expect`, the level the state machine looked for). `lost`: a frame's energy came and nothing
/// decoded (no frame at all): a failed frame at `expect`.
fn steer_heard(p: &LinkParams, expect: i32, frames: &[Option<&verityrf_modem::listen_sm::RxFrame>], lost: bool) {
    let Some(s) = p.steer.as_ref() else { return };
    for f in frames.iter().flatten() {
        let l = if f.level > 0 { f.level } else { expect };
        s.heard(l.max(0) as u32, f.crc_ok);
    }
    if lost && frames.iter().all(|f| f.is_none()) {
        s.heard(expect.max(0) as u32, false);
    }
}

/// Samples per input block.
pub const B: i64 = 480;
pub const RATE: f64 = crate::protocol::RATE as f64;
/// s before the end of this station's burst (as heard with the other side's timing) from which
/// its reply is looked for.
pub const EARLY_REPLY: f64 = 0.25;
/// s after this station's unanswered frame's end before it polls.
pub const POLL_AFTER: f64 = 1.4;
/// s after this station's last poll's end before the next poll.
pub const POLL_REPEAT: f64 = 1.83;
/// s without hearing the other station before the link is given up.
pub const LINK_TIMEOUT: f64 = 60.0;
/// s without the caller heard (a request, a control burst named, a frame decoded) before an
/// answered request with no handshake taken is given up (about four of the caller's 3.24 s
/// request cycles).
pub const SETUP_QUIET: f64 = 12.0;
/// Unanswered connect requests (caller), or answers to a request with no handshake taken
/// (listener), before the call is given up, when the host sets no number.
pub const DEFAULT_TRIES: u32 = 15;
/// Polls of an unanswered frame of this station's (listener) before giving the turn up.
pub const TURN_POLLS: u32 = 10;
/// s of quiet after the other station's last burst before this station claims the channel at
/// rest.
pub const CLAIM_GAP: f64 = 0.15;
/// s between unanswered claims.
pub const CLAIM_EVERY: f64 = 3.0;
/// s after this station's m50 to a chat caller's last frame before a claim, its m21 not heard.
pub const REST_UNHEARD: f64 = 2.5;
/// s after this station's claim (message 49) to the other station's last frame, unanswered,
/// before it is sent again in family 0.
pub const ACK_REPLY_WAIT: f64 = 3.1;
/// s after the listener's acknowledgement (message 50) of the caller's go-ahead (message 14),
/// unanswered, before it is sent again.
pub const ACK_REPEAT_GAP: f64 = 2.1;
/// dB the request's reading must clear a level's threshold by for the handshake level.
pub const REQ_MARGIN: f64 = 6.0;
/// s after the request's end by which the response level is decided (later: L4).
pub const REQ_DECIDE: f64 = 0.25;
/// The share of this station's answer's span the caller's energy filled: it never heard that
/// answer.
pub const UNHEARD_LOUD: f64 = 0.8;
/// CW ID timing: silence between this station's disconnect burst and its ID; the holds before an ID
/// after the other's message 3; the PTT lead of an ID after a timeout or at a listener's end.
pub use verityrf_modem::cwid::{CALLER_GAP as CW_CALLER_GAP, CALLER_HOLD as CW_CALLER_HOLD,
                               LISTENER_HOLD as CW_LISTENER_HOLD, LISTENER_LEAD as CW_LISTENER_LEAD,
                               TIMEOUT_LEAD as CW_TIMEOUT_LEAD};

/// The listener's poll of an unanswered frame (the caller hears it): families 0 and 1, or
/// family 2 with the 1-symbol sync.
pub fn listener_poll(n: &Name) -> Option<Poll> {
    match *n {
        Name::Burst { sender: Sender::Listener, fam, msg, sync }
            if fam < burst::TWO_TONE || (fam == burst::TWO_TONE && sync == Some(burst::SHORT_SYNC)) =>
        {
            Poll::from_msg(msg)
        }
        _ => None,
    }
}

/// The listener's disconnect: family 0, or family 2 with either sync.
pub fn is_listener_disconnect(n: &Name) -> bool {
    matches!(*n, Name::Burst { sender: Sender::Listener, fam, msg: code::DISCONNECT, sync }
        if fam == 0 || (fam == burst::TWO_TONE && matches!(sync, Some(burst::SHORT_SYNC) | Some(burst::LONG_SYNC))))
}

/// The listener's go-ahead handing the channel back: families 0 and 1, or family 2 with the
/// 4-symbol sync.
pub fn is_listener_hand_back(n: &Name) -> bool {
    matches!(*n, Name::Burst { sender: Sender::Listener, fam, msg: code::GO_AHEAD, sync }
        if fam < burst::TWO_TONE || (fam == burst::TWO_TONE && sync == Some(burst::LONG_SYNC)))
}

/// The listener's message 3: its CW ID follows, the link ends.
pub fn is_listener_disconnect_cwid(n: &Name) -> bool {
    n.is(Sender::Listener, code::DISCONNECT_CWID)
}

/// A connect request: the first (`request`) or a repeat (`caller f0 m26`).
pub fn is_connect_request(n: &Name) -> bool {
    *n == Name::Request || *n == Name::caller(0, code::REQUEST)
}

/// A burst heard that is the other station's: a control burst named, or a frame (or a pair's
/// first) that decoded. Energy that decoded to nothing is not: the link timeout runs from
/// the last of these.
pub fn from_peer(h: &Heard) -> bool {
    match h {
        Heard::Control { .. } => true,
        Heard::Frame { frame, pair, .. } => {
            frame.as_ref().is_some_and(|f| f.crc_ok)
                || pair.as_ref().and_then(|p| p.first.as_ref()).is_some_and(|f| f.crc_ok)
        }
    }
}

/// A connect request (`request`, or the second round's `caller f0 m26`), to any of this
/// station's calls.
pub fn is_request(h: &Heard) -> bool {
    match h {
        Heard::Control { name, .. } => is_connect_request(&name.msg),
        Heard::Frame { .. } => false,
    }
}

/// A burst of the linked station's on the link: `from_peer`, connect requests left out (a
/// station calling this one anew is not the link going on).
pub fn link_heard(h: &Heard) -> bool {
    from_peer(h) && !is_request(h)
}

/// A level carried as a number in which 0 names no level (a frame's expectation byte, a level
/// not yet set): the level, if one is named.
pub fn level_named<T: Copy + PartialEq + Default>(l: Option<T>) -> Option<T> {
    l.filter(|&x| x != T::default())
}

/// `x * RATE` truncated toward zero, for a duration in seconds.
pub fn samples(x: f64) -> i64 {
    (x * RATE) as i64
}

/// Records `caller` as the caller the link setup was last reported for. True when no caller
/// was recorded or another one was: the setup is then reported again.
pub fn note_setup_caller(reported: &mut Option<String>, caller: &str) -> bool {
    if reported.as_deref() == Some(caller) {
        return false;
    }
    *reported = Some(caller.to_string());
    true
}

/// A control burst to transmit.
pub fn ctl(name: Name) -> BurstSpec {
    BurstSpec::Control { name: name.to_string() }
}

/// `x` with one decimal (rounded to nearest, ties to even on the binary value).
pub fn f1(x: f64) -> String {
    format!("{x:.1}")
}

/// The link machines over verityrf-modem's state machines.
pub struct RealLinks;

impl LinkFactory for RealLinks {
    fn caller(&self, p: &LinkParams, clock: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Caller::machine(p.clone(), clock)
    }
    fn listener(&self, p: &LinkParams, clock: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Listener::machine(p.clone(), clock)
    }
}

#[cfg(test)]
mod tests {
    use super::note_setup_caller;

    #[test]
    fn setup_is_reported_for_the_first_caller_and_each_new_one() {
        let mut reported = None;
        // the first caller named is reported, whatever its call
        assert!(note_setup_caller(&mut reported, "N0CALL"));
        assert_eq!(reported.as_deref(), Some("N0CALL"));
        assert!(!note_setup_caller(&mut reported, "N0CALL"));
        assert!(note_setup_caller(&mut reported, "N1CALL"));
        assert!(!note_setup_caller(&mut reported, "N1CALL"));
        assert!(note_setup_caller(&mut reported, "N0CALL"));
    }
}
