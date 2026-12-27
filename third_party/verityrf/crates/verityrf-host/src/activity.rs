//! The activity log: one human-readable line per link event, in the layout
//! `YYYY-MM-DD HH:MM:SS    text`, built from the host lines, the client's commands, the data
//! port's traffic and the link runners' notes (`LinkNote`).
//!
//! Lines and when they are made:
//! * `Connecting to CALL... n/N` — each connect request this station transmits (n of the RETRIES
//!   count)
//! * `Connected to CALL` (this station called) / `CALL connected` (it answered) — the CONNECTED
//!   line
//! * `Incoming connection...` — each connect request for one of this station's calls heard while
//!   listening
//! * `Connect request heard too late to answer by X s (decode took Y s)` — a connect request for
//!   one of this station's calls named after the caller's reply window had closed (a CPU too slow
//!   for the receiver); it is not answered
//! * `Incoming Connection failed` — the listener is back at rest (or ended) after an incoming
//!   connection that never linked
//! * `DISCONNECT command received` / `ABORT command received` — the client's command
//! * `QRT Received` — the other station's disconnect heard
//! * `CALL Average S/N: x.x dB` — at the link's end, the mean of the link's SN lines (none: no line)
//! * `Disconnected[ (Timeout)]      TX: n Bytes (Max: n bps)   RX: n Bytes (Max: n bps)   Session
//!   Time: mm:ss` — at DISCONNECTED after a call or a link: the data port's bytes each way during
//!   the session, the highest BITRATE each way after CONNECTED (0 when no bytes went that way),
//!   the time from CONNECTED (from the first request when the call never linked); `(Timeout)`
//!   when the link was lost
//! * `PORT TCP Port Closed unexpectedly` — the data client left during a call, an incoming
//!   connection or a link (PORT: the data port); `Data channel (WebSocket PORT) closed
//!   unexpectedly` when that client was on the `/host` WebSocket (PORT: the status port)
//! * `Wrong command: CMD` — a command answered WRONG with no session; `Inopportune command.
//!   Session is active yet: CMD` — answered WRONG during one, or LISTEN during one
//! * `Connect error: Soundcard device is not ready` — CONNECT with the sound card gone
//! * `Soundcard Input Device missing in action !` and `... Output ...` — every 10 s while the
//!   sound card is gone
//! * `PTT released: keyed longer than N s (ptt.max)` — the hardware PTT was held past `ptt.max`
//!   and released (the audio and the client's PTT lines go on as before)
//! * `WARNING: no application is connected (command port PORT or the /host WebSocket)` — once a
//!   minute while no command client is connected over either (PORT: the command port)
//! * `Command port PORT: client ADDR connected` (`Data port`, `KISS port`), `... client OLD
//!   replaced by NEW`, `... client NEW rejected (OLD stays connected)` and `... client ADDR
//!   disconnected` — the clients coming and going (ADDR: the client's address:port;
//!   `host.new_client` chooses replace or reject on the command and data ports); a client of the
//!   `/host` WebSocket is `ws:ADDR` on `Command channel (WebSocket PORT)` (`Data channel`,
//!   `KISS channel`; PORT: the status port)

use std::path::Path;

use verityrf_log::RotatingFile;

use serde::Serialize;

/// What a link runner reports for the activity log.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkNote {
    /// A connect request to `peer` goes out: attempt `n` of `of`.
    Calling { peer: String, n: u32, of: u32 },
    /// A connect request for one of this station's calls was heard.
    Incoming,
    /// The other station's disconnect was heard.
    PeerQrt,
    /// The link was lost (nothing heard for the link timeout).
    Timeout,
    /// A connect request for one of this station's calls was named `took` s after its end, `by`
    /// s after the caller's reply window closed: not answered.
    TooLate { by: f64, took: f64 },
}

/// One activity line. `kind`: `connect`, `disconnect`, `fail`, `warn` or `info`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub t: f64,
    pub kind: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Caller,
    Listener,
}

#[derive(Debug, Clone)]
struct Session {
    role: Role,
    peer: Option<String>,
    start: f64,
    connected: Option<f64>,
    tx: u64,
    rx: u64,
    max_tx: u32,
    max_rx: u32,
    snr_sum: f64,
    snr_n: u32,
    timeout: bool,
}

impl Session {
    fn new(role: Role, peer: Option<String>, t: f64) -> Self {
        Self { role, peer, start: t, connected: None, tx: 0, rx: 0, max_tx: 0, max_rx: 0,
               snr_sum: 0.0, snr_n: 0, timeout: false }
    }
}

/// The port (or `/host` WebSocket channel) a client is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientPort {
    Command,
    Data,
    Kiss,
}

impl ClientPort {
    pub fn name(self) -> &'static str {
        match self {
            ClientPort::Command => "Command",
            ClientPort::Data => "Data",
            ClientPort::Kiss => "KISS",
        }
    }
}

/// A client came, was replaced, was rejected or left.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    Connected(String),
    /// (old, new)
    Replaced(String, String),
    /// (new, the client that stays)
    Rejected(String, String),
    Disconnected(String),
}

/// The activity line of a client event on `port` (number `n`; a `ws:` client: the `/host`
/// WebSocket's channel, `n` the status port).
pub fn client_line(port: ClientPort, n: u16, ev: &ClientEvent, t: f64) -> Entry {
    let ws = match ev {
        ClientEvent::Connected(a) | ClientEvent::Rejected(a, _) | ClientEvent::Disconnected(a) => a.starts_with("ws:"),
        ClientEvent::Replaced(_, a) => a.starts_with("ws:"),
    };
    let head = if ws { format!("{} channel (WebSocket {n}): client", port.name()) } else { format!("{} port {n}: client", port.name()) };
    let (kind, text) = match ev {
        ClientEvent::Connected(a) => ("info", format!("{head} {a} connected")),
        ClientEvent::Replaced(o, a) => ("info", format!("{head} {o} replaced by {a}")),
        ClientEvent::Rejected(a, o) => ("warn", format!("{head} {a} rejected ({o} stays connected)")),
        ClientEvent::Disconnected(a) => ("info", format!("{head} {a} disconnected")),
    };
    Entry { t, kind, text }
}

/// The activity log's state: fed the hub's lines, the runners' notes and a clock tick.
#[derive(Debug, Clone)]
pub struct Activity {
    cmd_port: u16,
    session: Option<Session>,
    last_cmd: Option<String>,
    audio_ok: bool,
    cmd_client: bool,
    /// The next times the no-client warning and the sound card lines are due.
    warn_at: Option<f64>,
    card_at: Option<f64>,
}

/// The bps figure of a `BITRATE (L)  N bps TX|RX` line.
fn bitrate_bps(text: &str) -> Option<u32> {
    let w: Vec<&str> = text.split_whitespace().collect();
    let i = w.iter().position(|x| *x == "bps")?;
    w.get(i.checked_sub(1)?)?.parse().ok()
}

/// `mm:ss` (minutes not wrapped).
pub fn session_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// The `Disconnected` summary line.
pub fn summary(timeout: bool, tx: u64, max_tx: u32, rx: u64, max_rx: u32, secs: f64) -> String {
    let head = if timeout { "Disconnected (Timeout)" } else { "Disconnected" };
    let mtx = if tx == 0 { 0 } else { max_tx };
    let mrx = if rx == 0 { 0 } else { max_rx };
    format!("{head}      TX: {tx} Bytes (Max: {mtx} bps)   RX: {rx} Bytes (Max: {mrx} bps)   Session Time: {}",
            session_time(secs))
}

/// `YYYY-MM-DD HH:MM:SS    text` in local time.
pub fn format_line(t: f64, text: &str) -> String {
    use chrono::TimeZone;
    let secs = t.floor() as i64;
    let ts = chrono::Local.timestamp_opt(secs, 0).single()
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default();
    format!("{ts}    {text}")
}

/// `YYYYMMDD-HHMMSS` in local time (for file names).
pub fn file_stamp(t: f64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(t.floor() as i64, 0).single()
        .map(|d| d.format("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_default()
}

/// The no-client warning's first and repeat delay, s.
pub const WARN_EVERY: f64 = 60.0;
/// The sound card lines' repeat, s.
pub const CARD_EVERY: f64 = 10.0;

impl Activity {
    pub fn new(cmd_port: u16) -> Self {
        Self { cmd_port, session: None, last_cmd: None, audio_ok: true, cmd_client: false,
               warn_at: None, card_at: None }
    }

    pub fn set_cmd_port(&mut self, port: u16) {
        self.cmd_port = port;
    }

    /// A call, an incoming connection or a link is in progress.
    pub fn active(&self) -> bool {
        self.session.is_some()
    }

    fn e(t: f64, kind: &'static str, text: impl Into<String>) -> Entry {
        Entry { t, kind, text: text.into() }
    }

    /// A host log line (`>` command, `<` line to the client, `D>` / `D<` data, `#` note).
    pub fn on_line(&mut self, dir: &str, text: &str, t: f64) -> Vec<Entry> {
        let mut out = Vec::new();
        match dir {
            ">" => {
                let up = text.trim().to_uppercase();
                let w0 = up.split_whitespace().next().unwrap_or("");
                match w0 {
                    "DISCONNECT" => out.push(Self::e(t, "disconnect", "DISCONNECT command received")),
                    "ABORT" => out.push(Self::e(t, "disconnect", "ABORT command received")),
                    "LISTEN" if self.active() => out.push(Self::e(
                        t, "warn", format!("Inopportune command. Session is active yet: {}", text.trim()))),
                    "CONNECT" if !self.audio_ok => {
                        out.push(Self::e(t, "fail", "Connect error: Soundcard device is not ready"))
                    }
                    _ => {}
                }
                self.last_cmd = Some(text.trim().to_string());
            }
            "<" => out.extend(self.host_line(text, t)),
            "D>" | "D<" => {
                let n: u64 = text.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
                if let Some(s) = self.session.as_mut() {
                    if dir == "D>" { s.tx += n } else { s.rx += n }
                }
            }
            _ => {}
        }
        out
    }

    fn host_line(&mut self, text: &str, t: f64) -> Vec<Entry> {
        let mut out = Vec::new();
        let w: Vec<&str> = text.split_whitespace().collect();
        match w.first().copied().unwrap_or("") {
            "WRONG" => {
                if let Some(c) = self.last_cmd.take() {
                    let up = c.to_uppercase();
                    if self.active() && !up.starts_with("LISTEN") {
                        out.push(Self::e(t, "warn", format!("Inopportune command. Session is active yet: {c}")));
                    } else if !self.active() {
                        out.push(Self::e(t, "warn", format!("Wrong command: {c}")));
                    }
                }
            }
            "CONNECTED" if w.len() >= 3 => {
                let s = self.session.get_or_insert_with(|| Session::new(Role::Listener, None, t));
                let peer = if s.role == Role::Caller { w[2] } else { w[1] }.to_string();
                s.peer = Some(peer.clone());
                s.connected = Some(t);
                let line = if s.role == Role::Caller { format!("Connected to {peer}") } else { format!("{peer} connected") };
                out.push(Self::e(t, "connect", line));
            }
            "DISCONNECTED" => {
                if let Some(s) = self.session.take() {
                    if s.connected.is_some() || s.role == Role::Caller {
                        if let (Some(p), true) = (&s.peer, s.snr_n > 0) {
                            out.push(Self::e(t, "info", format!("{p} Average S/N: {:.1} dB",
                                                                s.snr_sum / s.snr_n as f64)));
                        }
                        let from = s.connected.unwrap_or(s.start);
                        out.push(Self::e(t, "disconnect",
                                         summary(s.timeout, s.tx, s.max_tx, s.rx, s.max_rx, t - from)));
                    }
                }
            }
            "SN" => {
                if let (Some(s), Some(v)) = (self.session.as_mut(), w.get(1).and_then(|x| x.parse::<f64>().ok())) {
                    s.snr_sum += v;
                    s.snr_n += 1;
                }
            }
            "BITRATE" => {
                if let (Some(s), Some(b)) = (self.session.as_mut(), bitrate_bps(text)) {
                    if s.connected.is_some() {
                        if text.ends_with("TX") { s.max_tx = s.max_tx.max(b) } else { s.max_rx = s.max_rx.max(b) }
                    }
                }
            }
            "MISSING" if text == "MISSING SOUNDCARD" => {
                out.extend(self.set_audio_ok(false, t));
            }
            _ => {}
        }
        out
    }

    /// A link runner's note.
    pub fn on_note(&mut self, n: &LinkNote, t: f64) -> Vec<Entry> {
        match n {
            LinkNote::Calling { peer, n, of } => {
                if *n <= 1 || self.session.is_none() {
                    self.session = Some(Session::new(Role::Caller, Some(peer.clone()), t));
                }
                vec![Self::e(t, "connect", format!("Connecting to {peer}... {n}/{of}"))]
            }
            LinkNote::Incoming => {
                if self.session.is_none() {
                    self.session = Some(Session::new(Role::Listener, None, t));
                }
                vec![Self::e(t, "connect", "Incoming connection...")]
            }
            LinkNote::PeerQrt => vec![Self::e(t, "disconnect", "QRT Received")],
            LinkNote::Timeout => {
                if let Some(s) = self.session.as_mut() {
                    s.timeout = true;
                }
                vec![]
            }
            LinkNote::TooLate { by, took } => vec![Self::e(t, "warn", format!(
                "Connect request heard too late to answer by {by:.1} s (decode took {took:.1} s)"))],
        }
    }

    /// The listener machine is at rest again, or a machine ended: an incoming connection that
    /// never linked has failed.
    pub fn at_rest(&mut self, t: f64) -> Vec<Entry> {
        match &self.session {
            Some(s) if s.role == Role::Listener && s.connected.is_none() => {
                self.session = None;
                vec![Self::e(t, "fail", "Incoming Connection failed")]
            }
            _ => vec![],
        }
    }

    /// The data client left: on the TCP data port, or (`ws`: the status port) on the `/host`
    /// WebSocket.
    pub fn data_closed(&mut self, t: f64, ws: Option<u16>) -> Vec<Entry> {
        if !self.active() {
            return vec![];
        }
        let text = match ws {
            Some(port) => format!("Data channel (WebSocket {port}) closed unexpectedly"),
            None => format!("{} TCP Port Closed unexpectedly", self.cmd_port as u32 + 1),
        };
        vec![Self::e(t, "fail", text)]
    }

    /// The command client came or left.
    pub fn set_cmd_client(&mut self, on: bool, t: f64) {
        self.cmd_client = on;
        self.warn_at = if on { None } else { Some(t + WARN_EVERY) };
    }

    /// The sound card was lost (or came back).
    pub fn set_audio_ok(&mut self, ok: bool, t: f64) -> Vec<Entry> {
        if ok == self.audio_ok {
            return vec![];
        }
        self.audio_ok = ok;
        if ok {
            self.card_at = None;
            return vec![];
        }
        self.card_at = Some(t + CARD_EVERY);
        Self::card_lines(t)
    }

    /// The hardware PTT was released after being keyed longer than `max` s.
    pub fn ptt_max(max: f64, t: f64) -> Entry {
        Self::e(t, "warn", format!("PTT released: keyed longer than {max} s (ptt.max)"))
    }

    fn card_lines(t: f64) -> Vec<Entry> {
        vec![Self::e(t, "warn", "Soundcard Input Device missing in action !"),
             Self::e(t, "warn", "Soundcard Output Device missing in action !")]
    }

    /// The clock: the repeating warnings that are due by `t`.
    pub fn tick(&mut self, t: f64) -> Vec<Entry> {
        let mut out = Vec::new();
        if !self.cmd_client {
            match self.warn_at {
                None => self.warn_at = Some(t + WARN_EVERY),
                Some(w) if t >= w => {
                    out.push(Self::e(t, "warn", format!(
                        "WARNING: no application is connected (command port {} or the /host WebSocket)", self.cmd_port)));
                    let mut next = w + WARN_EVERY;
                    while next <= t {
                        next += WARN_EVERY;
                    }
                    self.warn_at = Some(next);
                }
                _ => {}
            }
        }
        if let Some(c) = self.card_at {
            if !self.audio_ok && t >= c {
                out.extend(Self::card_lines(t));
                self.card_at = Some(t + CARD_EVERY);
            }
        }
        out
    }
}

/// Open the activity log file for appending, rotated at `cap`.
pub fn open_file(path: &Path, cap: verityrf_log::Cap) -> std::io::Result<RotatingFile> {
    RotatingFile::open(path, cap)
}

/// Write one entry to the file in the log's layout.
pub fn write_entry(f: &mut RotatingFile, e: &Entry) {
    let _ = f.line(&format_line(e.t, &e.text));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(v: &[Entry]) -> Vec<String> {
        v.iter().map(|e| e.text.clone()).collect()
    }

    fn feed(a: &mut Activity, lines: &[(&str, &str, f64)]) -> Vec<String> {
        let mut out = Vec::new();
        for (d, l, t) in lines {
            out.extend(texts(&a.on_line(d, l, *t)));
        }
        out
    }

    #[test]
    fn caller_session_lines() {
        let mut a = Activity::new(8300);
        let mut out = Vec::new();
        out.extend(texts(&a.on_line(">", "CONNECT N0CALL N1CALL", 0.0)));
        out.extend(texts(&a.on_note(&LinkNote::Calling { peer: "N1CALL".into(), n: 1, of: 15 }, 0.1)));
        out.extend(texts(&a.on_note(&LinkNote::Calling { peer: "N1CALL".into(), n: 2, of: 15 }, 3.0)));
        out.extend(feed(&mut a, &[
            ("<", "BITRATE (4)  175 bps TX", 5.0),
            ("<", "CONNECTED N0CALL N1CALL 2300", 9.0),
            ("D>", "300 aa", 10.0),
            ("<", "BITRATE (6)  363 bps TX", 11.0),
            ("<", "BITRATE (9)  922 bps TX", 12.0),
            ("<", "SN 4.0", 13.0),
            ("<", "BITRATE (5)  270 bps RX", 13.0),
            ("<", "SN 5.1", 20.0),
            ("D<", "100 bb", 21.0),
            ("D<", "124 bb", 22.0),
            (">", "DISCONNECT", 40.0),
        ]));
        out.extend(texts(&a.on_note(&LinkNote::PeerQrt, 44.0)));
        out.extend(feed(&mut a, &[("<", "DISCONNECTED", 45.4)]));
        assert_eq!(out, vec![
            "Connecting to N1CALL... 1/15",
            "Connecting to N1CALL... 2/15",
            "Connected to N1CALL",
            "DISCONNECT command received",
            "QRT Received",
            "N1CALL Average S/N: 4.5 dB",
            "Disconnected      TX: 300 Bytes (Max: 922 bps)   RX: 224 Bytes (Max: 270 bps)   Session Time: 00:36",
        ]);
        assert!(!a.active());
    }

    #[test]
    fn unanswered_call_and_timeout() {
        let mut a = Activity::new(8300);
        for n in 1..=15 {
            a.on_note(&LinkNote::Calling { peer: "N1CALL".into(), n, of: 15 }, (n - 1) as f64 * 2.8);
        }
        let out = feed(&mut a, &[("<", "DISCONNECTED", 41.0)]);
        assert_eq!(out, vec!["Disconnected      TX: 0 Bytes (Max: 0 bps)   RX: 0 Bytes (Max: 0 bps)   Session Time: 00:41"]);

        a.on_note(&LinkNote::Calling { peer: "N1CALL".into(), n: 1, of: 15 }, 100.0);
        feed(&mut a, &[("<", "CONNECTED N0CALL N1CALL 500", 109.0), ("D>", "1866 x", 110.0),
                       ("<", "BITRATE (10)  1250 bps TX", 111.0)]);
        a.on_note(&LinkNote::Timeout, 189.0);
        let out = feed(&mut a, &[("<", "DISCONNECTED", 189.0)]);
        assert_eq!(out, vec!["Disconnected (Timeout)      TX: 1866 Bytes (Max: 1250 bps)   RX: 0 Bytes (Max: 0 bps)   Session Time: 01:20"]);
    }

    #[test]
    fn listener_lines() {
        let mut a = Activity::new(8300);
        let mut out = texts(&a.on_note(&LinkNote::Incoming, 0.0));
        out.extend(texts(&a.on_note(&LinkNote::Incoming, 3.0)));
        out.extend(feed(&mut a, &[("<", "CONNECTED N1CALL N0CALL 2300", 9.0), ("<", "SN -0.5", 12.0)]));
        out.extend(texts(&a.at_rest(12.5)));
        out.extend(texts(&a.on_note(&LinkNote::PeerQrt, 70.0)));
        out.extend(feed(&mut a, &[("<", "DISCONNECTED", 70.2)]));
        assert_eq!(out, vec![
            "Incoming connection...",
            "Incoming connection...",
            "N1CALL connected",
            "QRT Received",
            "N1CALL Average S/N: -0.5 dB",
            "Disconnected      TX: 0 Bytes (Max: 0 bps)   RX: 0 Bytes (Max: 0 bps)   Session Time: 01:01",
        ]);
        // an incoming connection that never links
        a.on_note(&LinkNote::Incoming, 100.0);
        assert_eq!(texts(&a.data_closed(110.0, None)), vec!["8301 TCP Port Closed unexpectedly"]);
        assert_eq!(texts(&a.data_closed(110.0, Some(8320))), vec!["Data channel (WebSocket 8320) closed unexpectedly"]);
        assert_eq!(texts(&a.at_rest(111.0)), vec!["Incoming Connection failed"]);
        assert!(a.at_rest(112.0).is_empty());
        assert!(a.data_closed(113.0, None).is_empty());
    }

    #[test]
    fn commands_refused() {
        let mut a = Activity::new(8300);
        let out = feed(&mut a, &[(">", "MYCALL N0CALL/P", 0.0), ("<", "WRONG", 0.0),
                                 (">", "ABORT", 1.0), ("<", "OK", 1.0)]);
        assert_eq!(out, vec!["Wrong command: MYCALL N0CALL/P", "ABORT command received"]);
        a.on_note(&LinkNote::Calling { peer: "N1CALL".into(), n: 1, of: 15 }, 2.0);
        let out = feed(&mut a, &[(">", "BW500", 3.0), ("<", "WRONG", 3.0), (">", "LISTEN OFF", 4.0),
                                 ("<", "OK", 4.0)]);
        assert_eq!(out, vec!["Inopportune command. Session is active yet: BW500",
                             "Inopportune command. Session is active yet: LISTEN OFF"]);
    }

    #[test]
    fn warnings_repeat() {
        let mut a = Activity::new(8310);
        assert!(a.tick(0.0).is_empty());
        assert!(a.tick(59.0).is_empty());
        assert_eq!(texts(&a.tick(60.0)), vec!["WARNING: no application is connected (command port 8310 or the /host WebSocket)"]);
        assert!(a.tick(119.0).is_empty());
        assert_eq!(a.tick(120.5).len(), 1);
        a.set_cmd_client(true, 121.0);
        assert!(a.tick(500.0).is_empty());
        a.set_cmd_client(false, 500.0);
        assert!(a.tick(559.0).is_empty());
        assert_eq!(a.tick(560.0).len(), 1);
        a.set_cmd_client(true, 561.0);
        let l = feed(&mut a, &[("<", "MISSING SOUNDCARD", 600.0)]);
        assert_eq!(l, vec!["Soundcard Input Device missing in action !", "Soundcard Output Device missing in action !"]);
        assert!(a.tick(605.0).is_empty());
        assert_eq!(a.tick(610.0).len(), 2);
        assert_eq!(feed(&mut a, &[(">", "CONNECT N0CALL N1CALL", 611.0)]),
                   vec!["Connect error: Soundcard device is not ready"]);
    }

    #[test]
    fn ptt_max_line() {
        let e = Activity::ptt_max(30.0, 5.0);
        assert_eq!((e.kind, e.text.as_str()), ("warn", "PTT released: keyed longer than 30 s (ptt.max)"));
        assert_eq!(Activity::ptt_max(2.5, 5.0).text, "PTT released: keyed longer than 2.5 s (ptt.max)");
    }

    #[test]
    fn client_lines() {
        let a = "127.0.0.1:51234".to_string();
        let b = "192.0.2.7:40001".to_string();
        let l = |p, n, e: ClientEvent| { let x = client_line(p, n, &e, 1.0); (x.kind, x.text) };
        assert_eq!(l(ClientPort::Command, 8300, ClientEvent::Connected(a.clone())),
                   ("info", "Command port 8300: client 127.0.0.1:51234 connected".into()));
        assert_eq!(l(ClientPort::Data, 8301, ClientEvent::Replaced(a.clone(), b.clone())),
                   ("info", "Data port 8301: client 127.0.0.1:51234 replaced by 192.0.2.7:40001".into()));
        assert_eq!(l(ClientPort::Command, 8300, ClientEvent::Rejected(b.clone(), a.clone())),
                   ("warn", "Command port 8300: client 192.0.2.7:40001 rejected (127.0.0.1:51234 stays connected)".into()));
        assert_eq!(l(ClientPort::Kiss, 8100, ClientEvent::Disconnected(b)),
                   ("info", "KISS port 8100: client 192.0.2.7:40001 disconnected".into()));
    }

    #[test]
    fn line_layout() {
        let l = format_line(1_782_000_000.7, "QRT Received");
        assert_eq!(l.len(), 19 + 4 + "QRT Received".len());
        assert_eq!(&l[19..23], "    ");
        assert_eq!(session_time(3.0 * 3600.0 + 61.0), "181:01");
    }

    #[test]
    fn a_websocket_client_is_named_by_its_channel() {
        let e = client_line(ClientPort::Command, 8320, &ClientEvent::Connected("ws:127.0.0.1:5000".into()), 0.0);
        assert_eq!(e.text, "Command channel (WebSocket 8320): client ws:127.0.0.1:5000 connected");
        let e = client_line(ClientPort::Data, 8301, &ClientEvent::Disconnected("127.0.0.1:5001".into()), 0.0);
        assert_eq!(e.text, "Data port 8301: client 127.0.0.1:5001 disconnected");
    }
}
