//! The command port's command handling. Every
//! command gets exactly one reply line in order (`OK`, `WRONG`, or the command's own line),
//! with a few extra lines (`DISCONNECTED` after a refused CONNECT, the
//! sound-card-gone `OK` + `DISCONNECTED`). The engine is reached through `EngineControl`;
//! lines and timers go out through `HostOut`, so the whole is tested without sockets or audio.

use crate::protocol::{parse_number, upper_words, valid_call, version_answer, P2P_EXTRA, REGISTER_DELAY};

/// What the command handling sees of the engine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EngineView {
    /// A link is up (caller or listener).
    pub linked: bool,
    /// A call (or CQ) has been asked for and not yet taken up or ended.
    pub request: bool,
    /// The sound card is gone (MISSING SOUNDCARD).
    pub audio_dead: bool,
    /// The busy detector's / this station's transmit's BUSY state.
    pub busy: bool,
}

/// CLEANTXBUFFER's three answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clean {
    BufferEmpty,
    Ok,
    Failed,
}

impl Clean {
    pub fn line(self) -> &'static str {
        match self {
            Clean::BufferEmpty => "CLEANTXBUFFER BUFFEREMPTY",
            Clean::Ok => "CLEANTXBUFFER OK",
            // (the line ends in a space)
            Clean::Failed => "CLEANTXBUFFER FAILED ",
        }
    }
}

/// The requests the command port makes of the engine.
pub trait EngineControl {
    fn view(&self) -> EngineView;
    fn connect(&mut self, src: &str, dst: &str);
    /// `CONNECT SRC DST VIA D1 [D2]` (FM).
    fn connect_via(&mut self, src: &str, dst: &str, _vias: &[String]) {
        self.connect(src, dst)
    }
    /// `CQFRAME`: the engine sends `OK` with the burst's first lines when it is queued; `bw` is
    /// the bandwidth the frame names (HF).
    fn cq(&mut self, call: &str, bw: u32);
    fn disconnect(&mut self);
    fn abort(&mut self);
    /// LISTEN ON/OFF during a call or link: dropped with nothing on the air.
    fn drop_link(&mut self);
    fn wake(&mut self);
    fn clean_tx_buffer(&mut self) -> Clean;
}

/// Timers the command handling starts (fired back into `Host::fire`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostTimer {
    /// `REGISTERED ...` for these MYCALL calls (if still current).
    Registered(Vec<String>),
}

/// Where the host's lines and timers go.
pub trait HostOut {
    /// Lines in one write.
    fn send(&mut self, lines: &[String]);
    /// Call `Host::fire(t)` after `delay` s.
    fn after(&mut self, delay: f64, t: HostTimer);
}

/// The host's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub mycalls: Vec<String>,
    pub listen: bool,
    pub bw: u32,
    pub compression: String,
    pub cwid: bool,
    /// `TUNE ?`: the drive level.
    pub drive: i64,
    /// CHAT ON or LISTEN CQ (one flag).
    pub chat: bool,
    /// P2P SESSION (WINLINK SESSION: false).
    pub p2p: bool,
    pub ignore_dcd: bool,
    /// RETRIES n (None: `default_retries`).
    pub retries: Option<u32>,
    /// The attempts when no RETRIES is in force (the config's `modem.retries`, 15 by default, or
    /// on FM `modem.fm_retries`, 2 by default).
    pub default_retries: u32,
    /// A MYCALL refused during a link, applied when it ends.
    pub deferred_mycall: Option<Vec<String>>,
    /// The FM host interface (no BW commands; CONNECT ... VIA digipeaters).
    pub fm: bool,
    /// FM: "narrow" or "wide".
    pub fm_bw: String,
    /// How the transmitter is keyed (`ptt.method`: host, vox, rigctld, serial, cm108, trusdx).
    pub ptt_method: String,
    /// The protocol's table set in use ("pre2027" or "2027"), chosen at start-up.
    pub table_set: String,
}

fn s(x: &str) -> String {
    x.to_string()
}

/// All digits (latin-1: 0-9 and the superscripts ¹ ² ³), not empty.
/// A `CQFRAME` call (HF): a base of 1-7 letters and digits, then no SSID, `T`, `R`, `X` or `L`
/// (sent as SSID 0), or an SSID whose leading digits make 1-19 (16-19 carry into the frame's
/// bandwidth code).
fn cq_call_ok(call: &str) -> bool {
    let (base, ssid) = match call.split_once('-') {
        Some((b, x)) => (b, Some(x)),
        None => (call, None),
    };
    let base_ok = (1..=7).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let ssid_ok = match ssid {
        None | Some("T" | "R" | "X" | "L") => true,
        Some(x) => {
            let d: String = x.chars().take_while(|c| c.is_ascii_digit()).collect();
            d.parse::<u32>().is_ok_and(|v| (1..=19).contains(&v))
        }
    };
    base_ok && ssid_ok
}

impl Host {
    pub fn new() -> Self {
        Self {
            mycalls: Vec::new(),
            listen: false,
            bw: 2300,
            compression: s("TEXT"),
            cwid: false,
            drive: -5,
            chat: false,
            p2p: false,
            ignore_dcd: false,
            retries: None,
            default_retries: 15,
            deferred_mycall: None,
            fm: false,
            fm_bw: s("narrow"),
            ptt_method: s("host"),
            table_set: s("pre2027"),
        }
    }

    /// The reply window's extra length after a connect request (P2P SESSION or CHAT ON).
    pub fn request_extra(&self, request_state: bool) -> f64 {
        if request_state && (self.p2p || self.chat) { P2P_EXTRA } else { 0.0 }
    }

    /// The call attempts of a connect: the client's RETRIES, else `default_retries`.
    pub fn tries(&self) -> u32 {
        self.retries.unwrap_or(self.default_retries)
    }

    fn one(out: &mut dyn HostOut, line: &str) {
        out.send(&[s(line)]);
    }

    /// One command line from the client (already stripped, not empty).
    pub fn command(&mut self, text: &str, eng: &mut dyn EngineControl, out: &mut dyn HostOut) {
        let words = upper_words(text);
        if words.is_empty() {
            return;
        }
        let w0 = words[0].as_str();
        let rest: Vec<&str> = words[1..].iter().map(String::as_str).collect();
        let two = words.iter().take(2).cloned().collect::<Vec<_>>().join(" ");
        let v = eng.view();
        // refused during a call or link: WRONG, nothing changes (a MYCALL is kept for later)
        let busy = v.linked || v.request;
        let r0 = rest.first().copied();
        match () {
            _ if w0 == "VERSION" => Self::one(out, &version_answer(self.fm)),
            _ if w0 == "MYCALL" => {
                if busy {
                    Self::one(out, "WRONG");
                    self.deferred_mycall = Some(rest.iter().map(|x| s(x)).collect());
                    return;
                }
                let calls: Vec<String> = rest.iter().map(|x| s(x)).collect();
                self.set_mycall(calls, true, out);
            }
            _ if two == "LISTEN ON" || two == "LISTEN OFF" => {
                self.listen = r0 == Some("ON");
                Self::one(out, "OK");
                if v.linked || v.request {
                    eng.drop_link();
                }
                eng.wake();
            }
            _ if w0 == "CONNECT" => {
                if v.audio_dead && rest.len() >= 2 {
                    out.send(&[s("OK"), s("DISCONNECTED")]);
                    return;
                }
                if v.linked {
                    Self::one(out, "WRONG");
                    return;
                }
                let vias: Vec<String> = if self.fm && rest.len() > 2 && rest[2] == "VIA" {
                    rest[3..].iter().map(|x| s(x)).collect()
                } else {
                    Vec::new()
                };
                let shape_ok = !self.fm || rest.len() == 2 || ((1..=2).contains(&vias.len()) && rest.len() == 3 + vias.len());
                if rest.len() < 2 || !shape_ok || !valid_call(rest[0]) || !valid_call(rest[1])
                    || !vias.iter().all(|v| valid_call(v)) {
                    Self::one(out, "WRONG");
                    // DISCONNECTED ends a client's wait for the call
                    Self::one(out, "DISCONNECTED");
                    return;
                }
                if v.audio_dead {
                    out.send(&[s("OK"), s("DISCONNECTED")]);
                    return;
                }
                Self::one(out, "OK");
                if vias.is_empty() {
                    eng.connect(rest[0], rest[1]);
                } else {
                    eng.connect_via(rest[0], rest[1], &vias);
                }
            }
            _ if w0 == "DISCONNECT" => {
                Self::one(out, "OK");
                eng.disconnect();
            }
            _ if w0 == "ABORT" => {
                Self::one(out, "OK");
                eng.abort();
            }
            _ if matches!(w0, "BW500" | "BW2300" | "BW2750") && rest.is_empty() => {
                if busy || self.fm {
                    Self::one(out, "WRONG");
                    return;
                }
                self.bw = w0[2..].parse().unwrap();
                Self::one(out, "OK");
            }
            _ if w0 == "COMPRESSION" && matches!(r0, Some("OFF" | "TEXT" | "FILES" | "ON")) => {
                let r = r0.unwrap();
                self.compression = if r == "ON" { s("TEXT") } else { s(r) };
                Self::one(out, "OK");
            }
            _ if matches!(two.as_str(), "CHAT ON" | "CHAT OFF" | "LISTEN CQ") => {
                if busy {
                    Self::one(out, "WRONG");
                    return;
                }
                // CHAT ON and LISTEN CQ set the chat flag and LISTEN ON; CHAT OFF clears the flag
                self.chat = r0 != Some("OFF");
                if self.chat {
                    self.listen = true;
                }
                Self::one(out, "OK");
                eng.wake();
            }
            _ if w0 == "CQFRAME" && !self.fm => {
                let call = r0.unwrap_or("");
                let bw = match rest.get(1).copied() {
                    Some("500") => 500,
                    Some("2300") => 2300,
                    Some("2750") => 2750,
                    _ => 0,
                };
                if rest.len() != 2 || bw == 0 || !cq_call_ok(call) || v.linked {
                    Self::one(out, "WRONG");
                    return;
                }
                if v.audio_dead {
                    out.send(&[s("OK"), s("DISCONNECTED")]);
                    return;
                }
                // OK goes with PENDING, PTT ON and BUSY ON in one write when the burst is queued
                eng.cq(call, bw);
            }
            _ if two == "WINLINK SESSION" || two == "P2P SESSION" => {
                self.p2p = w0 == "P2P";
                Self::one(out, "OK");
            }
            _ if two == "IGNOREKISSDCD ON" || two == "IGNOREKISSDCD OFF" => {
                self.ignore_dcd = r0 == Some("ON");
                Self::one(out, "OK");
            }
            _ if self.fm && (w0 == "CWID" || w0 == "GATEWAY") => Self::one(out, "WRONG"),
            _ if self.fm && w0 == "CQFRAME" && !rest.is_empty() && valid_call(rest[0]) && !v.linked => {
                Self::one(out, "OK");
                eng.cq(rest[0], 0);
            }
            _ if matches!(two.as_str(), "PUBLIC ON" | "PUBLIC OFF" | "CWID ON" | "CWID OFF"
                                        | "GATEWAY OFF") || w0 == "GATEWAY" => {
                if w0 == "CWID" {
                    self.cwid = r0 == Some("ON");
                }
                Self::one(out, "OK");
            }
            _ if w0 == "RETRIES" && rest.len() == 1 => {
                let n = parse_number(rest[0]).map(|v| v.clamp(0, 255)).unwrap_or(0);
                self.retries = if n == 0 { None } else { Some(n as u32) };
                Self::one(out, "OK");
            }
            _ if two == "TUNE ?" => {
                out.send(&[format!("TUNE {}", self.drive)]);
            }
            _ if (w0 == "TUNE" || w0 == "DRIVELEVEL") && rest.len() == 1 => {
                Self::one(out, "OK");
                if rest[0] != "OFF" {
                    if let Some(v) = parse_number(rest[0]) {
                        if (-30..=0).contains(&v) {
                            self.drive = v;
                        }
                    }
                }
            }
            _ if w0 == "CLEANTXBUFFER" && rest.is_empty() => {
                let r = eng.clean_tx_buffer();
                Self::one(out, r.line());
            }
            _ => Self::one(out, "WRONG"),
        }
    }

    /// MYCALL: up to five valid calls, `REGISTERED` ~5 s later; else WRONG, followed by one
    /// more OK when calls were given (FM: WRONG alone).
    pub fn set_mycall(&mut self, calls: Vec<String>, reply: bool, out: &mut dyn HostOut) {
        if calls.is_empty() || calls.len() > 5 || !calls.iter().all(|c| valid_call(c)) {
            if reply && !calls.is_empty() && !self.fm {
                out.send(&[s("WRONG"), s("OK")]);
            } else {
                Self::one(out, "WRONG");
            }
            return;
        }
        self.mycalls = calls.clone();
        if reply {
            Self::one(out, "OK");
        }
        out.after(REGISTER_DELAY, HostTimer::Registered(calls));
    }

    /// After DISCONNECTED: a MYCALL refused during the link is applied now (no reply line).
    pub fn link_ended(&mut self, out: &mut dyn HostOut) {
        if let Some(calls) = self.deferred_mycall.take() {
            self.set_mycall(calls, false, out);
        }
    }

    /// A timer started by the command handling has run out.
    pub fn fire(&mut self, t: HostTimer, out: &mut dyn HostOut) {
        match t {
            HostTimer::Registered(calls) => {
                if calls != self.mycalls {
                    return;
                }
                let mut line = s("REGISTERED");
                for c in &calls {
                    line.push(' ');
                    line.push_str(c);
                }
                out.send(&[line, s("ENCRYPTION DISABLED")]);
            }
        }
    }
}

/// What CLEANTXBUFFER looks at in the engine's queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueView {
    pub linked: bool,
    /// A listener link in progress (its state machine neither listening nor done).
    pub listener_link: bool,
    /// The listener's own queue, and whether it is sending now.
    pub listener_txq: usize,
    pub listener_sending: bool,
    /// The caller's stream length and acknowledged position (None: no caller state machine).
    pub stream: usize,
    pub caller_pos: Option<usize>,
    /// The caller state machine is sending its data (its data, resume or disconnect state), and
    /// the burst it is on is a data frame.
    pub caller_sending: bool,
    pub caller_on_frame: bool,
}

/// CLEANTXBUFFER, the engine's rule: nothing queued -> BUFFEREMPTY; else only on a link where
/// the other station has the turn -> the unsent queue dropped,
/// OK; otherwise FAILED. Returns the answer and what to drop: `Some(Listener)` the listener's
/// queue, `Some(CallerFrom(pos))` the caller's stream from `pos`.
pub fn clean_rule(q: &QueueView) -> (Clean, Option<CleanDrop>) {
    let left = if q.listener_link {
        q.listener_txq as i64
    } else {
        q.stream as i64 - q.caller_pos.unwrap_or(0) as i64
    };
    if left <= 0 {
        return (Clean::BufferEmpty, None);
    }
    if !q.linked {
        return (Clean::Failed, None);
    }
    if q.listener_link {
        if q.listener_sending {
            return (Clean::Failed, None);
        }
        return (Clean::Ok, Some(CleanDrop::Listener));
    }
    let Some(pos) = q.caller_pos else { return (Clean::Failed, None) };
    if q.caller_sending || q.caller_on_frame {
        return (Clean::Failed, None);
    }
    (Clean::Ok, Some(CleanDrop::CallerFrom(pos)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanDrop {
    Listener,
    CallerFrom(usize),
}

#[cfg(test)]
mod fm_tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<(String, String, Vec<String>)>,
        cqs: Vec<(String, u32)>,
    }

    impl EngineControl for Fake {
        fn view(&self) -> EngineView {
            EngineView::default()
        }
        fn connect(&mut self, src: &str, dst: &str) {
            self.calls.push((src.into(), dst.into(), Vec::new()));
        }
        fn connect_via(&mut self, src: &str, dst: &str, vias: &[String]) {
            self.calls.push((src.into(), dst.into(), vias.to_vec()));
        }
        fn cq(&mut self, call: &str, bw: u32) {
            self.cqs.push((call.into(), bw));
        }
        fn disconnect(&mut self) {}
        fn abort(&mut self) {}
        fn drop_link(&mut self) {}
        fn wake(&mut self) {}
        fn clean_tx_buffer(&mut self) -> Clean {
            Clean::BufferEmpty
        }
    }

    #[derive(Default)]
    struct Lines(Vec<String>);

    impl HostOut for Lines {
        fn send(&mut self, lines: &[String]) {
            self.0.extend(lines.iter().cloned());
        }
        fn after(&mut self, _: f64, _: HostTimer) {}
    }

    /// The answers to CQFRAME (HF): a bandwidth of 500, 2300 or 2750 is required; an SSID of
    /// 0 or above 19 is refused, a letter suffix T / R / X / L taken, a base without a digit or
    /// of two characters taken.
    #[test]
    fn hf_cqframe_calls_and_bandwidths() {
        let mut h = Host::new();
        let (mut e, mut o) = (Fake::default(), Lines::default());
        for c in ["N0CALL 500", "N1CALL-1 2300", "N1CALL-2 2750", "N1CALL-16 500", "N1CALL-T 500",
                  "N1CALL-X 500", "N1CALL-01 500", "n1call-2 500", "N1 500", "NOCALL 500"] {
            h.command(&format!("CQFRAME {c}"), &mut e, &mut o);
        }
        assert!(o.0.is_empty(), "{:?}", o.0);
        for c in ["N0CALL", "N1CALL-0 500", "N1CALL-00 500", "N1CALL-20 500", "N1CALL 1000"] {
            h.command(&format!("CQFRAME {c}"), &mut e, &mut o);
        }
        assert_eq!(o.0, ["WRONG"; 5]);
        let bws: Vec<u32> = e.cqs.iter().map(|c| c.1).collect();
        assert_eq!(bws, [500, 2300, 2750, 500, 500, 500, 500, 500, 500, 500]);
        assert_eq!(e.cqs[7].0, "N1CALL-2");
    }

    #[test]
    fn fm_connect_via_and_no_bw() {
        let mut h = Host::new();
        h.fm = true;
        let (mut e, mut o) = (Fake::default(), Lines::default());
        h.command("CONNECT N0CALL N1CALL VIA N2CALL", &mut e, &mut o);
        h.command("CONNECT N0CALL N1CALL VIA N2CALL N2CALL-1", &mut e, &mut o);
        h.command("CONNECT N0CALL N1CALL", &mut e, &mut o);
        h.command("BW2300", &mut e, &mut o);
        h.command("CWID ON", &mut e, &mut o);
        h.command("CQFRAME N0CALL", &mut e, &mut o);
        h.command("CQFRAME N0CALL WIDE", &mut e, &mut o);
        assert_eq!(o.0, ["OK", "OK", "OK", "WRONG", "WRONG", "OK", "OK"]);
        assert_eq!(e.calls[0].2, ["N2CALL"]);
        assert_eq!(e.calls[1].2, ["N2CALL", "N2CALL-1"]);
        assert!(e.calls[2].2.is_empty());
    }

    /// VERSION answers in the host's current mode: the modem type word and the protocol version
    /// follow a switch between HF and FM.
    #[test]
    fn version_follows_the_mode() {
        let mut h = Host::new();
        let (mut e, mut o) = (Fake::default(), Lines::default());
        h.command("VERSION", &mut e, &mut o);
        h.fm = true;
        h.command("VERSION", &mut e, &mut o);
        h.fm = false;
        h.command("VERSION", &mut e, &mut o);
        assert_eq!(o.0, ["VERSION VerityRF HF v4.9.1", "VERSION VerityRF FM v4.4.1", "VERSION VerityRF HF v4.9.1"]);
    }

    #[test]
    fn fm_invalid_mycall_is_wrong_alone() {
        let mut h = Host::new();
        h.fm = true;
        let (mut e, mut o) = (Fake::default(), Lines::default());
        h.command("MYCALL TOOLONGCALL", &mut e, &mut o);
        h.command("MYCALL N0CALL N1CALL N2CALL N0CALL-1 N1CALL-1 N2CALL-1", &mut e, &mut o);
        h.command("MYCALL", &mut e, &mut o);
        assert_eq!(o.0, ["WRONG", "WRONG", "WRONG"]);
    }

    #[test]
    fn hf_ignores_via() {
        let mut h = Host::new();
        let (mut e, mut o) = (Fake::default(), Lines::default());
        h.command("CONNECT N0CALL N1CALL VIA N2CALL", &mut e, &mut o);
        h.command("BW2300", &mut e, &mut o);
        assert_eq!(o.0, ["OK", "OK"]);
        assert!(e.calls[0].2.is_empty());
    }
}
