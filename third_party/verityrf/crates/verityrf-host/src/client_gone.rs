//! What the modem does when the application leaves during a session (`host.on_client_gone`).
//!
//! The rule follows the command client only: it carries the session's commands (CONNECT,
//! DISCONNECT, ABORT), and an application that holds it can still end the link. A data client
//! that leaves while the command client stays does not count (a /host WebSocket holds both and
//! closes both together).
//!
//! When the command client leaves while a session is under way (a call or CQ asked for, an
//! incoming connection being answered, or a link), and no command client has connected and the
//! session has not ended `host.client_gone_wait` s later, the session is ended through the
//! host's own paths: a link as by DISCONNECT, anything else as by ABORT. A note goes to the host
//! log and a line to the activity log. A command client that connects within the wait keeps
//! the session; a session that starts while no client is connected is not affected.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use verityrf_audio::now;

use crate::engine::HostEngine;
use crate::hub::Hub;

/// The longest `host.client_gone_wait`, s.
pub const MAX_WAIT: f64 = 300.0;

/// How often the watch looks at the clients and the session.
const POLL: Duration = Duration::from_millis(100);

/// `host.on_client_gone`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnClientGone {
    /// The session is ended once the wait has passed.
    #[default]
    Disconnect,
    /// The session goes on.
    Keep,
}

impl OnClientGone {
    /// `"disconnect"` or `"keep"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "disconnect" => Some(OnClientGone::Disconnect),
            "keep" => Some(OnClientGone::Keep),
            _ => None,
        }
    }
}

/// How a session left without its command client is ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A link: as the host's DISCONNECT.
    Disconnect,
    /// A call, CQ or an incoming connection not yet linked: as the host's ABORT.
    Abort,
}

/// The watch's state, advanced by [`Watch::step`].
#[derive(Debug, Clone, Default)]
pub struct Watch {
    /// The departure count last seen.
    seen: u64,
    /// When the command client left during the session being watched.
    since: Option<f64>,
}

impl Watch {
    /// Starts from `departures` (the hub's count now: earlier departures do not count).
    pub fn new(departures: u64) -> Self {
        Watch { seen: departures, since: None }
    }

    /// One look at time `t`: `departures` (count, time of the last) and `client` (a command
    /// client connected) from the hub, `session` (a session under way) from the engine, `linked`
    /// (CONNECTED sent to the host and no DISCONNECTED since). Returns the action due, once.
    pub fn step(&mut self, departures: (u64, f64), client: bool, session: bool, linked: bool, wait: f64,
                t: f64) -> Option<Act> {
        if client {
            self.seen = departures.0;
            self.since = None;
            return None;
        }
        if departures.0 != self.seen {
            self.seen = departures.0;
            self.since = session.then_some(departures.1);
        } else if !session {
            self.since = None;
        }
        match self.since {
            Some(s) if t - s >= wait => {
                self.since = None;
                Some(if linked { Act::Disconnect } else { Act::Abort })
            }
            _ => None,
        }
    }
}

/// The activity line for `act` after `wait` s.
pub fn text(act: Act, wait: f64) -> String {
    let w = if wait.fract() == 0.0 { format!("{wait:.0}") } else { format!("{wait}") };
    match act {
        Act::Disconnect => format!("No application connected for {w} s: disconnecting"),
        Act::Abort => format!("No application connected for {w} s: aborting the session"),
    }
}

/// Watches the hub's command client and the engine's session on a thread of its own; stops
/// when dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Start the watch under `on` with `wait` s (None: `Keep`, nothing to watch). The thread ends
/// when the returned `Watcher` is dropped or the hub or the engine is gone.
pub fn start(hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, on: OnClientGone, wait: f64) -> Option<Watcher> {
    if on == OnClientGone::Keep {
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (h, e): (Weak<Hub>, Weak<dyn HostEngine>) = (Arc::downgrade(hub), Arc::downgrade(engine));
    let st = stop.clone();
    let mut w = Watch::new(hub.cmd_departures().0);
    thread::Builder::new().name("verityrf-client-gone".into()).spawn(move || {
        while !st.load(Ordering::SeqCst) {
            thread::sleep(POLL);
            let (Some(hub), Some(engine)) = (h.upgrade(), e.upgrade()) else { return };
            let dep = hub.cmd_departures();
            let st = hub.status();
            let (session, linked) = (engine.in_session(), st.state == "linked");
            if let Some(act) = w.step(dep, st.cmd_client, session, linked, wait, now()) {
                let t = text(act, wait);
                log::info!("{t}");
                hub.warn_and_note(&t);
                let mut c = engine.control();
                match act {
                    Act::Disconnect => c.disconnect(),
                    Act::Abort => c.abort(),
                }
            }
        }
    }).ok()?;
    Some(Watcher { stop })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_policy() {
        assert_eq!(OnClientGone::parse("disconnect"), Some(OnClientGone::Disconnect));
        assert_eq!(OnClientGone::parse("keep"), Some(OnClientGone::Keep));
        assert_eq!(OnClientGone::parse("abort"), None);
        assert_eq!(OnClientGone::default(), OnClientGone::Disconnect);
    }

    #[test]
    fn acts_once_after_the_wait() {
        let mut w = Watch::new(0);
        assert_eq!(w.step((0, 0.0), true, true, true, 10.0, 100.0), None);
        // the client leaves at 101 during a link
        assert_eq!(w.step((1, 101.0), false, true, true, 10.0, 101.1), None);
        assert_eq!(w.step((1, 101.0), false, true, true, 10.0, 110.9), None);
        assert_eq!(w.step((1, 101.0), false, true, true, 10.0, 111.0), Some(Act::Disconnect));
        assert_eq!(w.step((1, 101.0), false, true, true, 10.0, 112.0), None);
    }

    #[test]
    fn a_call_is_aborted() {
        let mut w = Watch::new(0);
        assert_eq!(w.step((1, 5.0), false, true, false, 0.0, 5.05), Some(Act::Abort));
    }

    #[test]
    fn a_client_back_in_time_keeps_the_session() {
        let mut w = Watch::new(0);
        assert_eq!(w.step((1, 0.0), false, true, true, 10.0, 1.0), None);
        assert_eq!(w.step((1, 0.0), true, true, true, 10.0, 5.0), None);
        assert_eq!(w.step((1, 0.0), true, true, true, 10.0, 20.0), None);
        // a quick leave and return between two looks
        assert_eq!(w.step((2, 21.0), true, true, true, 10.0, 40.0), None);
        // it leaves again: a new wait
        assert_eq!(w.step((3, 41.0), false, true, true, 10.0, 41.1), None);
        assert_eq!(w.step((3, 41.0), false, true, true, 10.0, 50.9), None);
        assert_eq!(w.step((3, 41.0), false, true, true, 10.0, 51.0), Some(Act::Disconnect));
    }

    #[test]
    fn no_session_no_action() {
        let mut w = Watch::new(0);
        // left while idle; a session that starts afterwards is not affected
        assert_eq!(w.step((1, 0.0), false, false, false, 1.0, 0.1), None);
        assert_eq!(w.step((1, 0.0), false, true, true, 1.0, 5.0), None);
        // left during a session that ends within the wait
        let mut w = Watch::new(0);
        assert_eq!(w.step((1, 0.0), false, true, true, 5.0, 0.1), None);
        assert_eq!(w.step((1, 0.0), false, false, false, 5.0, 2.0), None);
        assert_eq!(w.step((1, 0.0), false, true, true, 5.0, 6.0), None);
        // departures before the watch started do not count
        let mut w = Watch::new(4);
        assert_eq!(w.step((4, 0.0), false, true, true, 0.0, 9.0), None);
    }

    #[test]
    fn activity_text() {
        assert_eq!(text(Act::Disconnect, 10.0), "No application connected for 10 s: disconnecting");
        assert_eq!(text(Act::Abort, 2.5), "No application connected for 2.5 s: aborting the session");
    }
}
