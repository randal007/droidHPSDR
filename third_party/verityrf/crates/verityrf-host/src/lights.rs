//! The burst lights: DATA, ACK, IDLE, NACK, BREAK, REQ and QRT, one per burst by its kind.
//! Each transmission gives its light (or lights: the CQ burst's lead-in is ACK, its frame DATA)
//! for its time on the air; each burst heard gives one too, marked as received.
//!
//! Kinds: a data frame (and a KISS broadcast) DATA, red when it is sent again after the other
//! station's message 2; the connect request (and its repeats, message 26) and response,
//! messages 1, 6, 7, 14, 21, 53, 54 and 55 ACK; message 49 BREAK; message 50 IDLE; message 46
//! QRT; message 19 NACK (red). Messages 2, 3, 12 and 13 (and any other) light nothing. REQ
//! stays dark.

use verityrf_modem::code;
use verityrf_modem::name::Name;

use crate::iface::BurstSpec;

/// The seven lights.
pub const LIGHTS: [&str; 7] = ["DATA", "ACK", "IDLE", "NACK", "BREAK", "REQ", "QRT"];

/// A transmission of pieces (a disconnect and its CW ID) lights its first piece for at most
/// this long, s.
pub const CONCAT_FIRST: f64 = 1.5;

/// One light for a stretch of a burst.
#[derive(Debug, Clone, PartialEq)]
pub struct Lit {
    pub light: &'static str,
    /// Red rather than the usual green.
    pub red: bool,
    /// From this many seconds into the burst, for `secs`.
    pub at: f64,
    pub secs: f64,
}

/// A lit light as sent on: which way the burst went, its name.
#[derive(Debug, Clone, PartialEq)]
pub struct LightEvent {
    /// The burst's start on the air (wall time; for a burst heard, when it was named).
    pub t: f64,
    pub tx: bool,
    pub name: String,
    pub lit: Lit,
}

/// The light of a control burst by its name (None: it lights nothing).
pub fn control_light(name: &str) -> Option<(&'static str, bool)> {
    message_light(name.parse::<crate::iface::HeardName>().ok()?.msg)
}

/// The light of control burst `n` (None: it lights nothing).
pub fn message_light(n: Name) -> Option<(&'static str, bool)> {
    if n.is_prefixed_response() || matches!(n, Name::Request) {
        return Some(("ACK", false));
    }
    match n.msg()? {
        code::RATE_HOLD | code::RATE_DOWN | code::RATE_UP1 | code::GO_AHEAD | code::NOTHING_QUEUED | code::REQUEST => {
            Some(("ACK", false))
        }
        // the setup bursts naming L3-L5
        m if code::SETUP.contains(&m) && (3..=5).contains(&verityrf_modem::listen_sm::setup_level(&n)) => Some(("ACK", false)),
        code::CLAIM => Some(("BREAK", false)),
        code::ACK => Some(("IDLE", false)),
        code::DISCONNECT => Some(("QRT", false)),
        code::RESYNC => Some(("NACK", true)),
        _ => None,
    }
}

/// The lights of a transmission of `secs` seconds; `lead` is the CQ burst's lead-in (its first
/// mark), `repeat` a frame sent again after the other station's message 2.
pub fn tx_lights(b: &BurstSpec, secs: f64, lead: Option<f64>, repeat: bool) -> Vec<Lit> {
    let one = |light, red| vec![Lit { light, red, at: 0.0, secs }];
    match b {
        BurstSpec::Control { name } => control_light(name).map(|(l, r)| one(l, r)).unwrap_or_default(),
        BurstSpec::Frame { .. } => one("DATA", repeat),
        BurstSpec::Broadcast { .. } => one("DATA", false),
        BurstSpec::Cq { .. } => match lead {
            Some(l) if l > 0.0 && l < secs => vec![Lit { light: "ACK", red: false, at: 0.0, secs: l },
                                                   Lit { light: "DATA", red: false, at: l, secs: secs - l }],
            _ => one("DATA", false),
        },
        BurstSpec::Concat(v) => v.first().map(|f| tx_lights(f, secs.min(CONCAT_FIRST), lead, repeat))
            .unwrap_or_default().into_iter().take(1).collect(),
        BurstSpec::CwId { .. } | BurstSpec::Silence(_) => vec![],
    }
}

/// The light of a burst heard, lit for `secs`: a control burst by its name, else a frame
/// (`good`: decoded with its CRC; DATA red when not).
pub fn rx_light(name: Option<Name>, good: bool, secs: f64) -> Option<Lit> {
    let (light, red) = match name {
        None => ("DATA", !good),
        Some(n) => message_light(n)?,
    };
    Some(Lit { light, red, at: 0.0, secs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(name: &str) -> Option<&'static str> {
        control_light(name).map(|x| x.0)
    }

    #[test]
    fn control_kinds() {
        assert_eq!(l("request"), Some("ACK"));
        assert_eq!(l("response"), Some("ACK"));
        assert_eq!(l("response L2"), Some("ACK"));
        assert_eq!(l("request@N1CALL"), Some("ACK"));
        for n in ["listener f1 m1", "listener f2 m6 s4", "caller f2 m7 s1", "caller f0 m14",
                  "listener f2 m14 s4", "caller f1 m55", "caller f0 m26", "caller f0 m21",
                  "caller f0 m53", "caller f1 m54"] {
            assert_eq!(l(n), Some("ACK"), "{n}");
        }
        assert_eq!(l("caller f2 m49 s4"), Some("BREAK"));
        assert_eq!(l("listener f0 m49"), Some("BREAK"));
        assert_eq!(l("listener f2 m50 s4"), Some("IDLE"));
        assert_eq!(l("listener f0 m46"), Some("QRT"));
        assert_eq!(l("caller f0 m46"), Some("QRT"));
        assert_eq!(control_light("listener f0 m19"), Some(("NACK", true)));
        assert_eq!(l("caller f0 m12"), None);
        assert_eq!(l("nonsense"), None);
    }

    #[test]
    fn transmissions() {
        let f = BurstSpec::Frame { level: 9, bytes: vec![], second: None, skip: 0 };
        assert_eq!(tx_lights(&f, 4.0, None, false), vec![Lit { light: "DATA", red: false, at: 0.0, secs: 4.0 }]);
        assert!(tx_lights(&f, 4.0, None, true)[0].red);
        let cq = BurstSpec::Cq { call: "N0CALL".into(), bw: 500 };
        assert_eq!(tx_lights(&cq, 5.4, Some(1.33), false),
                   vec![Lit { light: "ACK", red: false, at: 0.0, secs: 1.33 },
                        Lit { light: "DATA", red: false, at: 1.33, secs: 5.4 - 1.33 }]);
        let id = BurstSpec::CwId { call: "N0CALL".into(), lead: 0.1 };
        assert!(tx_lights(&id, 3.0, None, false).is_empty());
        let disc = BurstSpec::Concat(vec![BurstSpec::Control { name: "listener f0 m46".into() }, id]);
        assert_eq!(tx_lights(&disc, 5.0, None, false), vec![Lit { light: "QRT", red: false, at: 0.0, secs: 1.5 }]);
        assert_eq!(rx_light(None, true, 3.0), Some(Lit { light: "DATA", red: false, at: 0.0, secs: 3.0 }));
        assert!(rx_light(None, false, 3.0).unwrap().red);
        assert_eq!(rx_light(Some("caller f2 m50 s4".parse().unwrap()), false, 0.5).unwrap().light, "IDLE");
        assert!(rx_light(Some("caller f0 m12".parse().unwrap()), false, 0.5).is_none());
    }
}
