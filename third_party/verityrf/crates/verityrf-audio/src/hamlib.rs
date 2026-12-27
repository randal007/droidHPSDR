//! Rig control through Hamlib (`verityrf_hamlib_sys`): a radio model on a serial port (or a
//! network address) keyed by CAT, or by the RTS / DTR line of the same port.
//!
//! One thread owns the Hamlib rig ([`RigHandle`]); everything else sends it jobs, and a PTT job
//! goes ahead of the others. [`HamlibPtt`] is the [`Ptt`] device on top: its latency is the
//! median round trip of 5 reads at open, added to the lead as for rigctld.
//!
//! A `usb:` port (a USB serial adapter driven by `crate::usb`, as on Android) is reached
//! through a pseudo-terminal: Hamlib opens the terminal's slave side, and two pump threads copy
//! bytes between its master side and the USB port, which is set to the model's speed and
//! framing (8N2 for the 5-byte Yaesu CAT). RTS / DTR PTT is then keyed on the USB port itself.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

use serde::Serialize;
use verityrf_hamlib_sys as h;

use crate::ptt::Ptt;
use crate::rigpanel::{Control, PanelCaps, PanelValues, Read};

/// What keys the transmitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PttBy {
    /// The rig's CAT PTT command.
    Cat,
    /// The RTS line of the rig's port.
    Rts,
    /// The DTR line of the rig's port.
    Dtr,
}

impl PttBy {
    pub fn parse(s: &str) -> Option<PttBy> {
        Some(match s {
            "cat" => PttBy::Cat,
            "rts" => PttBy::Rts,
            "dtr" => PttBy::Dtr,
            _ => return None,
        })
    }
}

/// The level a control line (RTS, DTR) of the rig's serial port is set to at open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineState {
    /// Cleared (inactive).
    #[default]
    Low,
    /// Set (active).
    High,
    /// Not touched: as the operating system leaves it at open (Linux, macOS: set).
    Leave,
}

impl LineState {
    pub fn parse(s: &str) -> Option<LineState> {
        Some(match s {
            "low" => LineState::Low,
            "high" => LineState::High,
            "leave" => LineState::Leave,
            _ => return None,
        })
    }

    /// The line's level (None: left as it is).
    pub fn level(self) -> Option<bool> {
        match self {
            LineState::Low => Some(false),
            LineState::High => Some(true),
            LineState::Leave => None,
        }
    }
}

/// How the rig is reached and keyed.
#[derive(Debug, Clone, PartialEq)]
pub struct RigSettings {
    /// Hamlib's model id (3081: Icom IC-9700, 1023: Yaesu FT-897).
    pub model: u32,
    /// A serial port (/dev/ttyUSB0, /dev/serial/by-id/…, COM3), a `usb:` device, or host:port.
    pub port: String,
    /// Serial speed; 0: the model's default.
    pub baud: u32,
    /// Icom CI-V address ("0xA2", "162"); "": the model's default.
    pub civaddr: String,
    /// Further Hamlib settings by token name.
    pub conf: Vec<(String, String)>,
    pub ptt: PttBy,
    /// The serial port's RTS and DTR lines at open; the line `ptt` keys by is left to PTT, and
    /// `rts_state` / `dtr_state` in `conf` take the place of these.
    pub rts: LineState,
    pub dtr: LineState,
    /// CAT PTT with the data (rear) audio input on rigs that choose it by command.
    pub ptt_data: bool,
    /// Read the frequency and mode this often, s (0: never); see `Shared::poll_held`.
    pub poll: f64,
    /// Never set anything on the rig beyond PTT (frequency, mode and split refused).
    pub read_only: bool,
    /// The frequency may be set (`rig.set_freq`), the mode may be set (`rig.set_mode`).
    pub set_freq: bool,
    pub set_mode: bool,
    /// This handle keys the transmitter (released at open); false: it only reads (another
    /// program's rigctld, for display).
    pub keys: bool,
    /// The modes and frequencies `[rig]` sets, and which protocol runs.
    pub presets: Presets,
    /// Receiving and transmitting on different frequencies.
    pub split: Split,
    /// Hz added to every frequency set on the radio and taken off every frequency read from
    /// it (VerityRF's own and its rigctld clients').
    pub freq_offset_hz: f64,
}

/// How split is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitKind {
    #[default]
    Off,
    /// The rig's own split: set up once (TX VFO and frequency), the rig changes over on PTT.
    Rig,
    /// One VFO retuned to the TX frequency before each key and back after each release.
    Vfo,
}

/// Split's frequencies (Hz) and its VFO: `Rig`, the transmit VFO; `Vfo`, the VFO retuned.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Split {
    pub kind: SplitKind,
    pub vfo: h::Vfo,
    pub rx_hz: f64,
    pub tx_hz: f64,
}

/// A retune slower than this skips the transmission (VFO split): it would cost the start of
/// the answer.
pub const RETUNE_LIMIT: f64 = 0.25;
/// A retune slower than this is too slow for ARQ turnarounds with the peer (warned in Settings).
pub const RETUNE_ARQ: f64 = 0.05;

/// What `[rig]` sets for VARA HF and VARA FM (frequency 0: none), and which one runs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Presets {
    pub hf_mode: String,
    pub fm_mode: String,
    pub hf_width: i64,
    pub fm_width: i64,
    pub hf_freq_hz: f64,
    pub fm_freq_hz: f64,
    pub fm: bool,
}

impl Presets {
    /// The mode and passband for FM (`fm`) or HF; None: the protocol that runs.
    pub fn mode(&self, fm: Option<bool>) -> (String, i64, &'static str) {
        if fm.unwrap_or(self.fm) { (self.fm_mode.clone(), self.fm_width, "FM") } else { (self.hf_mode.clone(), self.hf_width, "HF") }
    }

    pub fn freq(&self, fm: Option<bool>) -> (f64, &'static str) {
        if fm.unwrap_or(self.fm) { (self.fm_freq_hz, "FM") } else { (self.hf_freq_hz, "HF") }
    }
}

/// What the rig thread knows of the rig.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct RigState {
    pub model: u32,
    /// "Icom IC-9700".
    pub name: String,
    pub port: String,
    /// Opened and answering.
    pub ok: bool,
    pub keyed: bool,
    /// The last error ("" while fine).
    pub error: String,
    /// The last mode set that the radio did not take: "PKTUSB asked, the radio reads PKTFM"
    /// ("" when it took it).
    pub mode_error: String,
    /// The measured command round trip, ms.
    pub round_trip_ms: f64,
    /// The last frequency read, Hz (0: not read yet), less `freq_offset_hz`.
    pub freq_hz: f64,
    /// The offset taken off every frequency read and added to every frequency set, Hz.
    pub freq_offset_hz: f64,
    /// The last mode read (Hamlib's name: "PKTUSB"), and its passband, Hz.
    pub mode: String,
    pub width_hz: i64,
    /// Split as last read (None: not read).
    pub split: Option<bool>,
    /// The transmit frequency while split, Hz.
    pub tx_freq_hz: Option<f64>,
    /// When the frequency and mode were last read, s since the Unix epoch (0: never).
    pub updated: f64,
    pub read_only: bool,
    /// The frequency, the mode may be set from the Monitor.
    pub can_set_freq: bool,
    pub can_set_mode: bool,
    /// How long the last key and release commands took, ms.
    pub key_ms: Option<f64>,
    pub unkey_ms: Option<f64>,
    /// VFO split: the slowest retune measured, ms.
    pub retune_ms: Option<f64>,
    /// The slowest single read (frequency or mode) measured, ms: a key waits at most this long
    /// behind a read in flight.
    pub read_max_ms: Option<f64>,
    /// Why the frequency and mode are not read now ("": they are), as `state()` is taken.
    pub poll_held: String,
    /// How often the frequency and mode are read, s (0: never).
    pub poll: f64,
    /// The modes the radio transmits in (Hamlib's names; empty: not known).
    pub modes: Vec<String>,
    /// Seconds since the frequency and mode were last read (None: never), as `state()` is taken.
    pub age_s: Option<f64>,
    /// The protocol that runs ("HF", "FM") and its mode, passband and frequency from `[rig]`
    /// (the frequency 0: none).
    pub protocol: String,
    pub preset_mode: String,
    pub preset_width_hz: i64,
    pub preset_freq_hz: f64,
    /// The Radio page's values while a page has asked for them in the last
    /// `PANEL_KEEP` (None: not asked for since the rig opened).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel: Option<PanelValues>,
}

type Job = Box<dyn FnOnce(&mut Owner) + Send>;

struct Queue {
    urgent: VecDeque<Job>,
    jobs: VecDeque<Job>,
    stop: bool,
}

struct Shared {
    q: Mutex<Queue>,
    cv: Condvar,
    state: Mutex<RigState>,
    /// VerityRF is in a link or transmitting (keyed, a tune; not for a busy channel): set by
    /// the engine; the rigctld server refuses its clients' changes and keys meanwhile.
    quiet: AtomicBool,
    /// No reads: the transmitter is keyed (by this station or a client), set by the engine.
    hold: AtomicBool,
    /// A link is up: reads only when the slowest read measured is under `LINK_READ_MAX`, or
    /// when `gap_until` leaves room for a read before the earliest key.
    link: AtomicBool,
    /// The engine will not key before this (it is hearing the other station's frame, or no
    /// timer or reply of its own can come sooner); None: not known.
    gap_until: Mutex<Option<Instant>>,
    /// The last PTT command; reads wait `POLL_AFTER_PTT` after it.
    last_ptt: Mutex<Option<Instant>>,
    /// When the transmitter is to be keyed next (a burst queued); no read starts from
    /// `POLL_BEFORE_KEY` before it until the key.
    key_due: Mutex<Option<Instant>>,
    /// When the transmitter is to be released next (a burst's end known); while keyed no read
    /// starts that would still be in flight then.
    unkey_due: Mutex<Option<Instant>>,
    /// The Radio page's reads run until then (kept alive by the page).
    panel_until: Mutex<Option<Instant>>,
    /// The engine is tuning (its tone keyed): the transmit meters are read.
    tune: AtomicBool,
    /// The controls the rig offers (read at open).
    caps: Mutex<Arc<PanelCaps>>,
}

impl Shared {
    /// A Radio page has asked for the panel within `PANEL_KEEP`.
    fn panel_on(&self) -> bool {
        self.panel_until.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| Instant::now() < t)
    }

    /// A PTT command is queued.
    fn ptt_queued(&self) -> bool {
        !self.q.lock().unwrap_or_else(|e| e.into_inner()).urgent.is_empty()
    }

    /// A PTT command is queued or due, or no room is left for another read: a poll stops
    /// between its reads.
    fn ptt_waiting(&self) -> bool {
        !self.q.lock().unwrap_or_else(|e| e.into_inner()).urgent.is_empty() || self.poll_held().is_some()
    }

    /// Why a read may not go out now (None: it may): just after a PTT command, a key near,
    /// keyed with the release near (a read would still be in flight at it), keyed in a link
    /// with the release not known and reads slower than `LINK_READ_MAX`, or not keyed in a link
    /// with reads that could hold up a key by more than `LINK_READ_MAX` and no gap before the
    /// earliest key that holds one with `GAP_MARGIN` to spare. Reads go on while keyed.
    fn poll_held(&self) -> Option<&'static str> {
        let sh = self;
        let (keyed, read_max) = {
            let s = sh.state.lock().unwrap_or_else(|e| e.into_inner());
            (s.keyed, s.read_max_ms)
        };
        let recent = sh.last_ptt.lock().unwrap_or_else(|e| e.into_inner())
            .is_some_and(|t| t.elapsed() < POLL_AFTER_PTT);
        if recent || sh.key_near() {
            return Some("next to a PTT command");
        }
        let read = read_max.map_or(READ_UNKNOWN, |m| Duration::from_secs_f64(m / 1e3));
        let fast = read <= LINK_READ_MAX;
        if keyed || sh.hold.load(Ordering::Relaxed) {
            let now = Instant::now();
            let due = *sh.unkey_due.lock().unwrap_or_else(|e| e.into_inner());
            return match due.filter(|d| now < *d + KEY_DUE_STALE) {
                Some(d) if now + read + GAP_MARGIN >= d => Some("next to a PTT command"),
                Some(_) => None,
                None if sh.link.load(Ordering::Relaxed) && !fast => Some("while transmitting in a link (release time not known)"),
                None => None,
            };
        }
        if sh.link.load(Ordering::Relaxed) && !read_max.is_some_and(|m| m <= LINK_READ_MAX.as_secs_f64() * 1e3) {
            let left = sh.gap_until.lock().unwrap_or_else(|e| e.into_inner())
                .map_or(Duration::ZERO, |g| g.saturating_duration_since(Instant::now()));
            if left <= 2 * read + GAP_MARGIN {
                return Some("waiting for a gap in the link");
            }
        }
        None
    }

    /// The transmitter is keyed (by this station or a client).
    fn transmitting(&self) -> bool {
        self.hold.load(Ordering::Relaxed) || self.state.lock().unwrap_or_else(|e| e.into_inner()).keyed
    }

    /// A key is due within `POLL_BEFORE_KEY` (or due and not yet made, for `KEY_DUE_STALE`).
    fn key_near(&self) -> bool {
        let now = Instant::now();
        self.key_due.lock().unwrap_or_else(|e| e.into_inner())
            .is_some_and(|d| now + POLL_BEFORE_KEY >= d && now < d + KEY_DUE_STALE)
    }

    fn set_state(&self, f: impl FnOnce(&mut RigState)) {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// The rig thread's side: the Hamlib rig and the USB bridge it talks through.
pub struct Owner {
    pub rig: h::Rig,
    pub settings: RigSettings,
    /// The model's PTT type (`h::PTT_TYPE_*`).
    pub ptt_type: i64,
    bridge: Option<Bridge>,
    shared: Arc<Shared>,
    /// The next of the panel's reads (`PanelCaps::reads`).
    panel_next: usize,
}

impl Owner {
    /// Key or release the transmitter.
    pub fn ptt(&mut self, on: bool) -> Result<(), String> {
        if !self.settings.keys {
            return Err("this rig is only read here".into());
        }
        self.ensure_open()?;
        if let (Some(b), PttBy::Rts | PttBy::Dtr) = (&self.bridge, self.settings.ptt) {
            let r = if self.settings.ptt == PttBy::Rts { b.port.set_rts(on) } else { b.port.set_dtr(on) };
            return r.map_err(|e| format!("{}: {e}", self.settings.port));
        }
        if self.settings.ptt == PttBy::Cat {
            // Hamlib's set_ptt answers OK without a word to the radio when the rig's PTT type
            // is None: the rig's own type is checked before every command
            let t = self.rig.ptt_type().map_err(|e| e.to_string())?;
            if t != h::PTT_TYPE_RIG && t != h::PTT_TYPE_RIG_MICDATA {
                return Err(format!("Hamlib's PTT type for this rig is {}, not CAT: not keyed",
                                   h::ptt_type_name(t).unwrap_or("unknown")));
            }
        }
        let v = if !on {
            h::PTT_OFF
        } else if self.settings.ptt == PttBy::Cat && self.ptt_type == h::PTT_TYPE_RIG_MICDATA {
            if self.settings.ptt_data { h::PTT_ON_DATA } else { h::PTT_ON_MIC }
        } else {
            h::PTT_ON
        };
        *self.shared.last_ptt.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.rig.set_ptt(h::VFO_CURR, v).map_err(|e| e.to_string())
    }

    /// Close and open the rig again (after the link to it was lost).
    pub fn reopen(&mut self) -> Result<(), String> {
        let _ = self.rig.close();
        self.ensure_open()
    }

    /// Open the rig when a failed reopen left it closed.
    pub fn ensure_open(&mut self) -> Result<(), String> {
        if !self.rig.is_open() {
            self.rig.open().map_err(|e| e.to_string())?;
            let _ = self.rig.set_cache_timeout_ms(0);
        }
        Ok(())
    }

    pub fn set_state(&self, f: impl FnOnce(&mut RigState)) {
        self.shared.set_state(f);
    }

    fn may_poll(&self) -> bool {
        self.shared.poll_held().is_none()
    }

    /// VerityRF is not idle (`RigHandle::set_quiet`).
    pub fn quiet(&self) -> bool {
        self.shared.quiet.load(Ordering::Relaxed)
    }

    /// Why a read may not go out now (`RigHandle::reads_held`).
    pub fn reads_held(&self) -> Option<&'static str> {
        self.shared.poll_held()
    }

    /// A link is up (`RigHandle::set_poll_gates`).
    pub fn in_link(&self) -> bool {
        self.shared.link.load(Ordering::Relaxed)
    }

    /// The engine is tuning (`RigHandle::set_tune`).
    pub fn tuning(&self) -> bool {
        self.shared.tune.load(Ordering::Relaxed)
    }

    /// The transmitter is keyed (`RigHandle::transmitting`).
    pub fn transmitting(&self) -> bool {
        self.shared.transmitting()
    }
    /// One timed read; the slowest kept in the state.
    fn timed<R>(&mut self, f: impl FnOnce(&mut h::Rig) -> h::Result<R>) -> Result<R, String> {
        let t = Instant::now();
        let r = f(&mut self.rig).map_err(|e| e.to_string());
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if r.is_ok() {
            self.set_state(|s| s.read_max_ms = Some(s.read_max_ms.map_or(ms, |m| m.max(ms))));
        }
        r
    }

    /// Read the frequency and mode (and split, when the rig is set up for it) into the state.
    /// A PTT command queued or due, or no room left before a key, stops it between reads (the
    /// frequency read is kept).
    pub fn poll(&mut self) {
        let r = (|| -> Result<(f64, Option<(String, i64)>), String> {
            self.ensure_open()?;
            let f = self.timed(|r| r.get_freq(h::VFO_CURR))?;
            if self.shared.ptt_waiting() {
                return Ok((f, None));
            }
            let (m, w) = self.timed(|r| r.get_mode(h::VFO_CURR))?;
            Ok((f, Some((m, w))))
        })();
        match r {
            Ok((f, mode)) => {
                let full = mode.is_some();
                self.set_state(|s| {
                    s.freq_hz = f;
                    if let Some((m, w)) = mode {
                        s.mode = m;
                        s.width_hz = w;
                    }
                    s.updated = unix_now();
                    s.ok = true;
                    s.error.clear();
                });
                if full && self.settings.split.kind == SplitKind::Rig && !self.shared.ptt_waiting() {
                    self.read_split();
                }
            }
            Err(e) => self.set_state(|s| {
                if s.ok {
                    log::warn!("rig: {} does not answer: {e}", s.name);
                }
                s.ok = false;
                s.error = e;
            }),
        }
    }

    /// Refuse a change of frequency, mode or split: read-only, or keyed.
    fn may_change(&self, what: &str) -> Result<(), String> {
        if self.settings.read_only {
            return Err(format!("{what}: the rig is read-only (rig.control = \"read\")"));
        }
        if self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).keyed {
            return Err(format!("{what}: not while transmitting"));
        }
        Ok(())
    }

    /// Set the current VFO's frequency, Hz, and read it back into the state.
    pub fn set_freq(&mut self, hz: f64) -> Result<(), String> {
        self.may_change("set frequency")?;
        if !self.settings.set_freq {
            return Err("set frequency: off (rig.set_freq)".into());
        }
        self.tune_freq(hz)
    }

    /// Set the current VFO's frequency, Hz, and read it back into the state (the checks done).
    fn tune_freq(&mut self, hz: f64) -> Result<(), String> {
        check_freq(hz)?;
        self.ensure_open()?;
        self.rig.set_freq(h::VFO_CURR, hz).map_err(|e| e.to_string())?;
        let f = self.rig.get_freq(h::VFO_CURR).unwrap_or(hz);
        self.set_state(|s| {
            s.freq_hz = f;
            s.updated = unix_now();
        });
        Ok(())
    }

    /// Set the current VFO's mode (Hamlib's name) and passband (Hz; 0: the radio's normal one
    /// for the mode).
    pub fn set_mode(&mut self, mode: &str, width: i64) -> Result<(), String> {
        self.may_change("set mode")?;
        if !self.settings.set_mode {
            return Err("set mode: off (rig.set_mode)".into());
        }
        self.tune_mode(mode, width)
    }

    /// Set the current VFO's mode and passband, read back (the checks done).
    fn tune_mode(&mut self, mode: &str, width: i64) -> Result<(), String> {
        self.ensure_open()?;
        let w = if width > 0 { width } else { h::PASSBAND_NORMAL };
        // Hamlib answers OK once the command is written: the 5-byte Yaesu radios' acknowledgement
        // says nothing of whether the mode was taken. The mode is read back from the radio after
        // it has had time to apply it, sent once more when it reads another, and a mode the
        // radio still does not read is an error naming both.
        let since_ptt = self.shared.last_ptt.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed());
        if let Some(d) = since_ptt.filter(|d| *d < MODE_AFTER_PTT) {
            std::thread::sleep(MODE_AFTER_PTT - d);
        }
        let mut read = self.send_mode(mode, w)?;
        if let Some((m, _)) = read.as_ref().filter(|(m, _)| m != mode) {
            log::warn!("rig: mode {mode} not taken, the radio reads {m}: sending it again");
            std::thread::sleep(MODE_RETRY_GAP);
            read = self.send_mode(mode, w)?;
        }
        let Some((got, gw)) = read else {
            self.set_state(|s| s.mode_error.clear());
            return Ok(());
        };
        let wrong = got != mode;
        self.set_state(|s| {
            s.mode = got.clone();
            s.width_hz = gw;
            s.updated = unix_now();
            s.mode_error = if wrong { format!("{mode} asked, the radio reads {got}") } else { String::new() };
        });
        if wrong {
            return Err(format!("set mode {mode}: sent twice, the radio still reads {got}{}", sub_mode_hint(mode, &got)));
        }
        Ok(())
    }

    /// One mode command, then the mode read from the radio `MODE_SETTLE` later (None: the read
    /// failed).
    fn send_mode(&mut self, mode: &str, width: i64) -> Result<Option<(String, i64)>, String> {
        self.rig.set_mode(h::VFO_CURR, mode, width).map_err(|e| e.to_string())?;
        std::thread::sleep(MODE_SETTLE);
        Ok(self.rig.get_mode(h::VFO_CURR).ok())
    }
}

/// What sets the reading when a data mode reads back as another one of the same command: the
/// FT-817/857/897 have one DIG mode whose menu (DIG MODE) Hamlib reads as RTTY, RTTYR, PKTLSB
/// or PKTUSB.
fn sub_mode_hint(asked: &str, got: &str) -> &'static str {
    let dig = ["PKTUSB", "PKTLSB", "RTTY", "RTTYR"];
    if asked != got && dig.contains(&asked) && dig.contains(&got) {
        " (a Yaesu FT-817/857/897's DIG MODE menu chooses it: USER-U reads PKTUSB)"
    } else {
        ""
    }
}

/// A mode is read back this long after its command: over the FT-817/857/897's ~60 ms to
/// process a command and Hamlib's 50 ms cache of their status.
const MODE_SETTLE: Duration = Duration::from_millis(120);
/// The wait before a mode the radio did not take is sent again.
const MODE_RETRY_GAP: Duration = Duration::from_millis(300);
/// A mode command goes out at least this long after a PTT command.
const MODE_AFTER_PTT: Duration = Duration::from_millis(150);

impl Owner {
    /// Settings' Check: frequency, mode, VFO and the median round trip of 5 reads; never keys.
    pub fn check_text(&mut self) -> Result<String, String> {
        self.ensure_open()?;
        let t = Instant::now();
        let f = self.rig.get_freq(h::VFO_CURR).map_err(|e| e.to_string())?;
        let (m, w) = self.rig.get_mode(h::VFO_CURR).map_err(|e| e.to_string())?;
        let read_ms = t.elapsed().as_secs_f64() * 1e3;
        let vfo = self.rig.get_vfo().ok().map(vfo_name);
        let mut rt = Vec::new();
        for _ in 0..5 {
            let t = Instant::now();
            if self.rig.get_ptt(h::VFO_CURR).is_err() {
                self.rig.get_freq(h::VFO_CURR).map_err(|e| e.to_string())?;
            }
            rt.push(t.elapsed().as_secs_f64() * 1e3);
        }
        rt.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let rt = rt[2];
        self.set_state(|s| {
            s.freq_hz = f;
            s.mode = m.clone();
            s.width_hz = w;
            s.updated = unix_now();
            s.ok = true;
            s.error.clear();
            s.round_trip_ms = rt;
        });
        Ok(format!("{} answered: {}{} {m}{}{}; CAT round trip {rt:.1} ms (frequency and mode read in {read_ms:.0} ms)",
                   model_name(self.settings.model), fmt_freq(f), self.offset_note(), if w > 0 { format!(" {w} Hz") } else { String::new() },
                   vfo.map(|v| format!(", VFO {v}")).unwrap_or_default()))
    }

    /// Set the mode `[rig]` names for FM / HF (None: the protocol that runs) and read it back:
    /// "PKTUSB → PKTFM".
    pub fn apply_mode(&mut self, fm: Option<bool>) -> Result<String, String> {
        let (m, w, which) = self.settings.presets.mode(fm);
        let before = self.rig.get_mode(h::VFO_CURR).map(|x| x.0).unwrap_or_else(|_| "?".into());
        self.set_mode(&m, w)?;
        let after = self.rig.get_mode(h::VFO_CURR).map_err(|e| format!("read back: {e}"))?.0;
        let ok = after == m;
        Ok(format!("{which} mode: {before} → {after}{}", if ok { String::new() } else { format!(" (asked for {m})") }))
    }

    /// Set the frequency `[rig]` names for FM / HF (None: the protocol that runs) and read it back.
    pub fn apply_freq(&mut self, fm: Option<bool>) -> Result<String, String> {
        let (f, which) = self.settings.presets.freq(fm);
        if f <= 0.0 {
            return Err(format!("no {which} frequency set (rig.{}_freq_hz)", which.to_lowercase()));
        }
        let before = self.rig.get_freq(h::VFO_CURR).map(fmt_freq).unwrap_or_else(|_| "?".into());
        self.set_freq(f)?;
        let after = self.rig.get_freq(h::VFO_CURR).map_err(|e| format!("read back: {e}"))?;
        Ok(format!("{which} frequency: {before} → {}{}{}", fmt_freq(after), self.offset_note(),
                   if (after - f).abs() < 1.0 { String::new() } else { format!(" (asked for {})", fmt_freq(f)) }))
    }
}

impl Owner {
    /// Set up split as `[rig]` asks (at start, idle): the rig's split (RX frequency, TX VFO,
    /// TX frequency), or the VFO retune's RX frequency. Read back into the state.
    pub fn setup_split(&mut self) -> Result<String, String> {
        let sp = self.settings.split;
        self.may_change("split")?;
        self.ensure_open()?;
        match sp.kind {
            SplitKind::Off => Ok(String::new()),
            SplitKind::Rig => {
                if sp.rx_hz > 0.0 {
                    check_freq(sp.rx_hz)?;
                    self.rig.set_freq(h::VFO_CURR, sp.rx_hz).map_err(|e| e.to_string())?;
                }
                check_freq(sp.tx_hz)?;
                self.rig.set_split_vfo(h::VFO_CURR, true, sp.vfo).map_err(|e| e.to_string())?;
                self.rig.set_split_freq(h::VFO_CURR, sp.tx_hz).map_err(|e| e.to_string())?;
                self.read_split();
                let s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Ok(format!("rig split {}: RX {} TX {}{}", if s.split == Some(true) { "on" } else { "NOT on" },
                           fmt_freq(s.freq_hz), s.tx_freq_hz.map(fmt_freq).unwrap_or_else(|| "?".into()), self.offset_note()))
            }
            SplitKind::Vfo => {
                check_freq(sp.rx_hz)?;
                check_freq(sp.tx_hz)?;
                self.rig.set_freq(sp.vfo, sp.rx_hz).map_err(|e| e.to_string())?;
                self.set_state(|s| {
                    s.split = Some(true);
                    s.tx_freq_hz = Some(sp.tx_hz);
                });
                Ok(format!("VFO {} retuned around each transmission: RX {} TX {}{}", vfo_name(sp.vfo),
                           fmt_freq(sp.rx_hz), fmt_freq(sp.tx_hz), self.offset_note()))
            }
        }
    }

    /// " (offset -66 Hz)" while a frequency offset is set ("" without one): after a frequency
    /// shown, which is the true one, not the radio's dial.
    fn offset_note(&self) -> String {
        let o = self.rig.freq_offset().round();
        if o == 0.0 { String::new() } else { format!(" (offset {o:+.0} Hz)") }
    }

    /// The rig's split state and frequencies, read into the state.
    fn read_split(&mut self) {
        let on = self.rig.get_split_vfo(h::VFO_CURR).ok().map(|x| x.0);
        let rx = self.rig.get_freq(h::VFO_CURR).ok();
        let tx = if on == Some(true) { self.rig.get_split_freq(h::VFO_CURR).ok() } else { None };
        self.set_state(|s| {
            s.split = on;
            s.tx_freq_hz = tx;
            if let Some(f) = rx {
                s.freq_hz = f;
            }
        });
    }

    /// VFO split: retune `vfo` to `hz` and confirm it; the time it took, s.
    fn retune(&mut self, hz: f64) -> Result<f64, String> {
        let t = Instant::now();
        let v = self.settings.split.vfo;
        self.rig.set_freq(v, hz).map_err(|e| e.to_string())?;
        let got = self.rig.get_freq(v).map_err(|e| e.to_string())?;
        if (got - hz).abs() > 1.0 {
            return Err(format!("retune to {} read back {}", fmt_freq(hz), fmt_freq(got)));
        }
        Ok(t.elapsed().as_secs_f64())
    }

    /// Settings' split test: the rig's split set up and read back, or one VFO retune cycle
    /// RX -> TX -> RX without keying, timed, with the ARQ warning.
    pub fn split_test(&mut self) -> Result<String, String> {
        let sp = self.settings.split;
        match sp.kind {
            SplitKind::Off => Err("split is off (rig.split)".into()),
            SplitKind::Rig => {
                let t = self.setup_split()?;
                let s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if s.split != Some(true) {
                    return Err(format!("{t}: the radio does not report split on"));
                }
                let tx_vfo = self.rig.get_split_vfo(h::VFO_CURR).map(|x| vfo_name(x.1)).unwrap_or_default();
                Ok(format!("{t}, TX VFO {tx_vfo}"))
            }
            SplitKind::Vfo => {
                self.may_change("split")?;
                self.ensure_open()?;
                let up = self.retune(sp.tx_hz)?;
                let down = self.retune(sp.rx_hz)?;
                let worst = up.max(down);
                self.set_state(|s| s.retune_ms = Some(worst * 1e3));
                Ok(format!("VFO {} retune RX → TX {:.0} ms, TX → RX {:.0} ms{}", vfo_name(sp.vfo), up * 1e3, down * 1e3,
                           if worst > RETUNE_LIMIT {
                               format!(": too slow, transmissions would be skipped (over {:.0} ms); use the radio's own split", RETUNE_LIMIT * 1e3)
                           } else if worst > RETUNE_ARQ {
                               ": too slow for ARQ turnarounds against VARA (the start of each answer is lost); use the radio's own split, or a turnaround of 0.3 s or more between VerityRF stations".into()
                           } else {
                               String::new()
                           }))
            }
        }
    }
}

/// "A", "B", "Main", "Sub", "current".
pub fn vfo_name(v: h::Vfo) -> String {
    match v {
        h::VFO_A => "A".into(),
        h::VFO_B => "B".into(),
        h::VFO_MAIN => "Main".into(),
        h::VFO_SUB => "Sub".into(),
        h::VFO_CURR => "current".into(),
        x if x & (1 << 23) != 0 => "Main A".into(),
        x if x & (1 << 24) != 0 => "Main B".into(),
        x if x & (1 << 21) != 0 => "Sub A".into(),
        x if x & (1 << 22) != 0 => "Sub B".into(),
        x => format!("{x:#x}"),
    }
}

impl Owner {
    /// A rigctld client's `F`: allowed unless read-only or keyed (set_freq is VerityRF's own).
    pub fn client_set_freq(&mut self, hz: f64) -> Result<(), String> {
        self.may_change("set frequency")?;
        check_freq(hz)?;
        self.ensure_open()?;
        self.rig.set_freq(h::VFO_CURR, hz).map_err(|e| e.to_string())?;
        self.set_state(|s| {
            s.freq_hz = hz;
            s.updated = unix_now();
        });
        Ok(())
    }

    /// A rigctld client's `M` (passband 0 or less: the radio's normal one).
    pub fn client_set_mode(&mut self, mode: &str, width: i64) -> Result<(), String> {
        self.may_change("set mode")?;
        self.ensure_open()?;
        let w = if width > 0 { width } else { h::PASSBAND_NORMAL };
        // the state takes the mode read from the radio, not the one asked for
        let read = self.send_mode(mode, w)?;
        self.set_state(|s| {
            if let Some((m, w)) = read {
                s.mode_error = if m != mode { format!("{mode} asked, the radio reads {m}") } else { String::new() };
                s.mode = m;
                s.width_hz = w;
            }
            s.updated = unix_now();
        });
        Ok(())
    }

    pub fn client_set_vfo(&mut self, v: h::Vfo) -> Result<(), String> {
        self.may_change("set VFO")?;
        self.ensure_open()?;
        self.rig.set_vfo(v).map_err(|e| e.to_string())
    }

    pub fn client_set_split(&mut self, on: bool, tx: h::Vfo) -> Result<(), String> {
        self.may_change("set split")?;
        self.ensure_open()?;
        self.rig.set_split_vfo(h::VFO_CURR, on, tx).map_err(|e| e.to_string())?;
        self.set_state(|s| s.split = Some(on));
        Ok(())
    }
}

/// A frequency a rig may be set to: 10 kHz to 10 GHz (the radio refuses what it cannot tune).
impl Owner {
    fn panel_values(&self, f: impl FnOnce(&mut PanelValues)) {
        self.set_state(|s| f(s.panel.get_or_insert_with(PanelValues::default)));
    }

    /// One of the panel's reads into its values (a refused read leaves the value out).
    fn panel_read(&mut self, r: Read) -> Result<(), String> {
        use crate::rigpanel::{func_bit, level_bit, vfo_label};
        match r {
            Read::Level(n) => {
                let Some(b) = level_bit(n) else { return Ok(()) };
                let v = self.timed(|r| r.get_level(h::VFO_CURR, b));
                self.panel_values(|p| match v { Ok(x) => { p.levels.insert(n.into(), x); } Err(_) => { p.levels.remove(n); } });
            }
            Read::Func(n) => {
                let Some(b) = func_bit(n) else { return Ok(()) };
                let v = self.timed(|r| r.get_func(h::VFO_CURR, b));
                self.panel_values(|p| match v { Ok(x) => { p.funcs.insert(n.into(), x); } Err(_) => { p.funcs.remove(n); } });
            }
            Read::Rit | Read::Xit | Read::Step => {
                let w = match r { Read::Rit => h::Offset::Rit, Read::Xit => h::Offset::Xit, _ => h::Offset::Step };
                let v = self.timed(|r| r.get_offset(h::VFO_CURR, w)).ok();
                self.panel_values(|p| match r { Read::Rit => p.rit_hz = v, Read::Xit => p.xit_hz = v, _ => p.step_hz = v });
            }
            Read::Vfo => {
                let v = self.timed(|r| r.get_vfo()).ok().and_then(vfo_label).map(String::from);
                self.panel_values(|p| p.vfo = v);
            }
        }
        Ok(())
    }

    /// The panel's tick, while reads are allowed: the meters for the state the radio is in
    /// (transmit meters while keyed, receive meters otherwise), then the next `PANEL_READS`
    /// controls while receiving and not in a link.
    pub fn panel_tick(&mut self) {
        if self.ensure_open().is_err() || self.shared.poll_held().is_some() || self.shared.ptt_queued() {
            return;
        }
        let caps = self.shared.caps.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let keyed = self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).keyed;
        let ours = keyed || self.shared.hold.load(Ordering::Relaxed);
        // keyed at the radio: the radio says so
        let mut tx = ours;
        if !ours && caps.read_ptt {
            let r = self.timed(|r| r.get_ptt(h::VFO_CURR)).ok().map(|p| p != h::PTT_OFF);
            self.panel_values(|p| p.radio_tx = r);
            tx = r == Some(true);
        } else if ours {
            self.panel_values(|p| p.radio_tx = Some(true));
        }
        let mut got = Vec::new();
        for m in caps.meters.iter().filter(|m| m.tx == tx) {
            if self.shared.ptt_waiting() {
                break;
            }
            let Some(b) = crate::rigpanel::level_bit(m.name) else { continue };
            if let Ok(v) = self.timed(|r| r.get_level(h::VFO_CURR, b)) {
                got.push((m.name, v));
            }
        }
        let now = unix_now();
        self.panel_values(|p| {
            p.meters.retain(|k, _| caps.meters.iter().any(|m| m.name == k && m.tx == tx));
            for (n, v) in got {
                p.meters.insert(n.into(), v);
            }
            p.meters_at = now;
        });
        if tx || self.shared.link.load(Ordering::Relaxed) {
            return;
        }
        let reads = caps.reads();
        for _ in 0..PANEL_READS.min(reads.len()) {
            if self.shared.ptt_waiting() {
                break;
            }
            let r = reads[self.panel_next % reads.len()];
            self.panel_next = (self.panel_next + 1) % reads.len();
            let _ = self.panel_read(r);
        }
    }

    /// Set a checked control (`RigHandle::panel_set`) and read it back.
    pub fn panel_set(&mut self, c: &Control) -> Result<String, String> {
        use crate::rigpanel::{func_bit, level_bit, vfo_bit};
        let caps = self.shared.caps.lock().unwrap_or_else(|e| e.into_inner()).clone();
        self.may_change("radio control")?;
        self.ensure_open()?;
        let (r, said) = match c {
            Control::Level(n, x) => {
                let b = level_bit(n).ok_or_else(|| format!("no level {n}"))?;
                self.rig.set_level(h::VFO_CURR, b, *x).map_err(|e| e.to_string())?;
                let l = caps.level(n).map(|l| l.label).unwrap_or("level");
                let r = caps.reads().into_iter().find(|r| *r == Read::Level(l_name(&caps, n)));
                (r, format!("{l} {}", fmt_level(&caps, n, *x)))
            }
            Control::Func(n, on) => {
                let b = func_bit(n).ok_or_else(|| format!("no function {n}"))?;
                self.rig.set_func(h::VFO_CURR, b, *on).map_err(|e| e.to_string())?;
                let l = caps.func(n).map(|f| f.label).unwrap_or("function");
                (caps.reads().into_iter().find(|r| matches!(r, Read::Func(x) if x == n)), format!("{l} {}", if *on { "on" } else { "off" }))
            }
            Control::Rit(hz) => {
                self.rig.set_offset(h::VFO_CURR, h::Offset::Rit, *hz).map_err(|e| e.to_string())?;
                (Some(Read::Rit), format!("RIT {hz:+} Hz"))
            }
            Control::Xit(hz) => {
                self.rig.set_offset(h::VFO_CURR, h::Offset::Xit, *hz).map_err(|e| e.to_string())?;
                (Some(Read::Xit), format!("XIT {hz:+} Hz"))
            }
            Control::Step(hz) => {
                self.rig.set_offset(h::VFO_CURR, h::Offset::Step, *hz).map_err(|e| e.to_string())?;
                (Some(Read::Step), format!("tuning step {hz} Hz"))
            }
            Control::Vfo(n) => {
                let v = vfo_bit(n).ok_or_else(|| format!("no VFO {n}"))?;
                self.rig.set_vfo(v).map_err(|e| e.to_string())?;
                (caps.read_vfo.then_some(Read::Vfo), format!("VFO {n}"))
            }
            Control::VfoToggle => {
                self.rig.vfo_toggle().map_err(|e| e.to_string())?;
                (None, "VFO A/B toggled".into())
            }
            Control::Freq(hz) => {
                self.tune_freq(*hz)?;
                (None, fmt_freq(*hz))
            }
            Control::Mode(m) => {
                self.tune_mode(m, 0)?;
                (None, format!("mode {m}"))
            }
        };
        if let Some(r) = r.filter(|r| caps.reads().contains(r)) {
            let _ = self.panel_read(r);
        }
        if matches!(c, Control::Vfo(_) | Control::VfoToggle) {
            self.poll();
        }
        Ok(said)
    }
}

/// The `&'static` name of level `n` in `caps` (the reads hold the static names).
fn l_name(caps: &PanelCaps, n: &str) -> &'static str {
    caps.level(n).map(|l| l.name).unwrap_or("")
}

/// A level's value in words ("40 %", "10 dB", "Fast", "-200 Hz").
fn fmt_level(caps: &PanelCaps, n: &str, x: f64) -> String {
    use crate::rigpanel::Kind;
    match caps.level(n) {
        Some(l) if l.kind == Kind::Choice => l.choices.iter().find(|c| c.value == x).map(|c| c.label.clone())
            .unwrap_or_else(|| format!("{x}")),
        Some(l) if l.kind == Kind::Frac && l.max <= 1.0 => format!("{:.0} %", x * 100.0),
        Some(l) if l.kind == Kind::Hz => format!("{x:+.0} Hz"),
        _ => format!("{x}"),
    }
}

pub fn check_freq(hz: f64) -> Result<(), String> {
    if !(10e3..=10e9).contains(&hz) {
        return Err(format!("{hz} Hz is not a radio frequency (10 kHz to 10 GHz)"));
    }
    Ok(())
}

/// The modes `rig.hf_mode` and `rig.fm_mode` take (Hamlib's names).
pub const MODES: &[&str] = &["USB", "PKTUSB", "LSB", "PKTLSB", "FM", "PKTFM", "FMN", "PKTFMN", "AM", "PKTAM"];

/// The modes of `MODES` for `model`: each family (USB, LSB, FM, AM) its transmit ranges list
/// (Hamlib's caps), with its data mode first. Hamlib's caps leave most data modes out (an
/// Icom's USB-D is set as PKTUSB without being listed), so a family brings its data modes.
/// Empty when Hamlib does not say (an unknown model, or Hamlib not built in).
pub fn model_modes(model: u32) -> Vec<String> {
    let bits = h::tx_ranges(model).iter().fold(0u64, |a, r| a | r.modes);
    let has = |m: &str| {
        let b = h::parse_mode(m);
        b != 0 && bits & b != 0
    };
    let mut out = Vec::new();
    for (plain, family) in [("USB", &["PKTUSB", "USB"][..]), ("LSB", &["PKTLSB", "LSB"]),
                            ("FM", &["PKTFM", "FM", "PKTFMN", "FMN"]), ("AM", &["PKTAM", "AM"])] {
        if has(plain) || family.iter().any(|m| has(m)) {
            out.extend(family.iter().map(|m| m.to_string()));
        }
    }
    out
}

/// The modes suggested for VARA HF and VARA FM among `modes` (all of `MODES` when empty): the
/// data mode where the radio has one (it takes the data input), else the plain mode.
pub fn suggested_modes(modes: &[String]) -> (String, String) {
    let has = |m: &str| modes.is_empty() || modes.iter().any(|x| x == m);
    let pick = |a: &str, b: &str| if has(a) || !has(b) { a.to_string() } else { b.to_string() };
    (pick("PKTUSB", "USB"), pick("PKTFM", "FM"))
}

/// The transmit frequency ranges of `model`, Hz, merged where they touch or overlap; empty when
/// Hamlib does not say.
pub fn model_tx_ranges(model: u32) -> Vec<(f64, f64)> {
    let mut r: Vec<(f64, f64)> = h::tx_ranges(model).into_iter().filter(|x| x.end_hz > x.start_hz)
        .map(|x| (x.start_hz, x.end_hz)).collect();
    r.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (s, e) in r {
        match out.last_mut() {
            Some(l) if s <= l.1 + 1.0 => l.1 = l.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

/// The rig, owned by a thread of its own; clones share it. It is closed (PTT released first)
/// when the last clone is dropped, and that drop waits up to `CLOSE_WAIT` for the port to be
/// closed: a rig thread still inside a Hamlib call then is left to finish on its own, with an
/// error logged.
#[derive(Clone)]
pub struct RigHandle {
    inner: Arc<HandleInner>,
}

struct HandleInner {
    split: SplitKind,
    shared: Arc<Shared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    desc: String,
}

impl Drop for HandleInner {
    fn drop(&mut self) {
        {
            let mut q = self.shared.q.lock().unwrap_or_else(|e| e.into_inner());
            q.stop = true;
        }
        self.shared.cv.notify_all();
        let t = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = t {
            if !crate::rt::join_within(t, CLOSE_WAIT) {
                let keyed = self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).keyed;
                if keyed {
                    log::error!("rig: {}: the rig does not answer and was keyed: PTT release NOT confirmed, \
                                 check the transmitter; its thread did not end within {} s and is left \
                                 running (port not closed)", self.desc, CLOSE_WAIT.as_secs());
                } else {
                    log::error!("rig: {}: the rig thread did not end within {} s (a Hamlib call not \
                                 returning): left running, port not closed", self.desc, CLOSE_WAIT.as_secs());
                }
            }
        }
    }
}

/// How long dropping the last `RigHandle` waits for the rig thread to release PTT and close
/// the port.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// The rig the engine runs with, for the status port and Settings' Check.
static CURRENT: Mutex<Option<Weak<HandleInner>>> = Mutex::new(None);

/// The running engine's rig (if any) will not be keyed for `secs` from now (None: not known):
/// `RigHandle::set_gap`.
pub fn set_gap(secs: Option<f64>) {
    if let Some(r) = current() {
        r.set_gap(secs);
    }
}

/// The rig the running engine owns, if any.
pub fn current() -> Option<RigHandle> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade)
        .map(|inner| RigHandle { inner })
}

/// The model's name, "Icom IC-9700" (or "model N").
pub fn model_name(model: u32) -> String {
    h::model(model).map(|m| format!("{} {}", m.mfg, m.name)).unwrap_or_else(|| format!("model {model}"))
}

impl RigHandle {
    /// Open the rig in a thread of its own; waits up to `timeout` for Hamlib's open.
    pub fn open(settings: RigSettings, timeout: Duration) -> Result<RigHandle, String> {
        if !h::available() {
            return Err(h::Error::NotBuilt.to_string());
        }
        let name = model_name(settings.model);
        let desc = format!("{name} on {}", settings.port);
        let shared = Arc::new(Shared {
            q: Mutex::new(Queue { urgent: VecDeque::new(), jobs: VecDeque::new(), stop: false }),
            cv: Condvar::new(),
            state: Mutex::new(RigState { model: settings.model, name: name.clone(), port: settings.port.clone(),
                                         read_only: settings.read_only,
                                         can_set_freq: settings.set_freq && !settings.read_only,
                                         can_set_mode: settings.set_mode && !settings.read_only,
                                         poll: settings.poll, modes: model_modes(settings.model),
                                         protocol: if settings.presets.fm { "FM" } else { "HF" }.into(),
                                         preset_mode: settings.presets.mode(None).0,
                                         preset_width_hz: settings.presets.mode(None).1,
                                         preset_freq_hz: settings.presets.freq(None).0,
                                         freq_offset_hz: settings.freq_offset_hz,
                                         ..Default::default() }),
            quiet: AtomicBool::new(false),
            hold: AtomicBool::new(false),
            link: AtomicBool::new(false),
            last_ptt: Mutex::new(None),
            key_due: Mutex::new(None),
            unkey_due: Mutex::new(None),
            gap_until: Mutex::new(None),
            panel_until: Mutex::new(None),
            tune: AtomicBool::new(false),
            caps: Mutex::new(Arc::new(PanelCaps::default())),
        });
        let (tx, rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let sh = shared.clone();
        let split = settings.split.kind;
        let thread = std::thread::Builder::new()
            .name("verityrf-rig".into())
            .spawn(move || {
                let mut owner = match open_owner(settings, sh.clone()) {
                    Ok(o) => {
                        let _ = tx.send(Ok(()));
                        o
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                sh.set_state(|s| s.ok = true);
                run(&mut owner, &sh);
                // released before the port closes
                if sh.state.lock().unwrap_or_else(|e| e.into_inner()).keyed {
                    let _ = owner.ptt(false);
                }
                let _ = owner.rig.close();
            })
            .map_err(|e| e.to_string())?;
        let inner = Arc::new(HandleInner { split, shared, thread: Mutex::new(Some(thread)), desc });
        match rx.recv_timeout(timeout) {
            Ok(Ok(())) => Ok(RigHandle { inner }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(format!("{}: no answer within {:.0} s", inner.desc, timeout.as_secs_f64())),
        }
    }

    /// Make this the rig the status port reports (the engine's own).
    pub fn make_current(&self) {
        *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&self.inner));
    }

    pub fn describe(&self) -> String {
        self.inner.desc.clone()
    }

    pub fn state(&self) -> RigState {
        let mut s = self.inner.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        s.age_s = (s.updated > 0.0).then(|| (unix_now() - s.updated).max(0.0));
        s.poll_held = self.inner.shared.poll_held().unwrap_or("").into();
        s
    }

    /// Run `f` on the rig thread and wait up to `timeout` for its answer; `urgent` jobs go
    /// ahead of the queued ones.
    pub fn call<R: Send + 'static>(&self, urgent: bool, timeout: Duration,
                                   f: impl FnOnce(&mut Owner) -> Result<R, String> + Send + 'static)
                                   -> Result<R, String> {
        let (tx, rx) = mpsc::sync_channel(1);
        let job: Job = Box::new(move |o| {
            let _ = tx.send(f(o));
        });
        {
            let mut q = self.inner.shared.q.lock().unwrap_or_else(|e| e.into_inner());
            if q.stop {
                return Err("the rig is closed".into());
            }
            if urgent { q.urgent.push_back(job) } else { q.jobs.push_back(job) }
        }
        self.inner.shared.cv.notify_all();
        rx.recv_timeout(timeout).unwrap_or_else(|e| match e {
            mpsc::RecvTimeoutError::Timeout => Err(format!("{}: no answer within {:.1} s", self.inner.desc,
                                                           timeout.as_secs_f64())),
            mpsc::RecvTimeoutError::Disconnected => Err("the rig is closed".into()),
        })
    }

    /// Time `n` reads (PTT state, else frequency) on the rig: their median round trip, s.
    pub fn round_trip(&self, n: usize) -> Result<f64, String> {
        self.call(false, Duration::from_secs(30), move |o| {
            let mut rt = Vec::new();
            let mut ptt_ok = true;
            for _ in 0..n.max(1) {
                let t = Instant::now();
                if ptt_ok && o.rig.get_ptt(h::VFO_CURR).is_err() {
                    ptt_ok = false;
                }
                if !ptt_ok {
                    o.rig.get_freq(h::VFO_CURR).map_err(|e| e.to_string())?;
                }
                rt.push(t.elapsed().as_secs_f64());
            }
            rt.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let m = rt[rt.len() / 2];
            o.set_state(|s| s.round_trip_ms = m * 1e3);
            Ok(m)
        })
    }

    /// VerityRF is not idle (`set_quiet`).
    pub fn is_quiet(&self) -> bool {
        self.inner.shared.quiet.load(Ordering::Relaxed)
    }

    /// Why a read may not go out now (None: it may): keyed, next to a PTT command, or a
    /// link without a gap for it.
    pub fn reads_held(&self) -> Option<&'static str> {
        self.inner.shared.poll_held()
    }

    /// A link is up (`set_poll_gates`).
    pub fn in_link(&self) -> bool {
        self.inner.shared.link.load(Ordering::Relaxed)
    }

    /// The engine is tuning (`set_tune`).
    pub fn tuning(&self) -> bool {
        self.inner.shared.tune.load(Ordering::Relaxed)
    }

    /// The transmitter is keyed, by this station or a client (`set_poll_gates`' `hold`, or a
    /// PTT command made).
    pub fn transmitting(&self) -> bool {
        self.inner.shared.transmitting()
    }

    pub fn split_kind(&self) -> SplitKind {
        self.inner.split
    }

    /// Set split up as `[rig]` asks (at start, idle).
    pub fn setup_split(&self) -> Result<String, String> {
        self.call(false, Duration::from_secs(20), |o| o.setup_split())
    }

    /// The transmitter is keyed (`hold`, also by a client: reads go on until its release is
    /// near) and a link is up (`link`: reads gated by its rule).
    pub fn set_poll_gates(&self, hold: bool, link: bool) {
        self.inner.shared.hold.store(hold, Ordering::Relaxed);
        self.inner.shared.link.store(link, Ordering::Relaxed);
    }

    /// The engine will not key for `secs` from now (None: not known); in a link with reads
    /// slower than `LINK_READ_MAX` reads go out only inside such a gap.
    /// The transmitter is to be released at wall time `at`: while keyed no read starts that
    /// would still be in flight then (the slowest read measured plus `GAP_MARGIN`).
    pub fn unkey_soon(&self, at: f64) {
        let d = Instant::now() + Duration::from_secs_f64((at - unix_now()).max(0.0));
        *self.inner.shared.unkey_due.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
    }

    pub fn set_gap(&self, secs: Option<f64>) {
        let g = secs.filter(|s| *s > 0.0).map(|s| Instant::now() + Duration::from_secs_f64(s.min(3600.0)));
        *self.inner.shared.gap_until.lock().unwrap_or_else(|e| e.into_inner()) = g;
    }

    pub fn set_quiet(&self, on: bool) {
        self.inner.shared.quiet.store(on, Ordering::Relaxed);
    }

    /// The engine is tuning (`on`): while keyed for it, the panel reads the transmit meters.
    pub fn set_tune(&self, on: bool) {
        self.inner.shared.tune.store(on, Ordering::Relaxed);
    }

    /// A Radio page is open: the panel's reads run for `PANEL_KEEP` more; the controls the
    /// rig offers.
    pub fn panel_keepalive(&self) -> Arc<PanelCaps> {
        let sh = &self.inner.shared;
        *sh.panel_until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + PANEL_KEEP);
        sh.set_state(|s| {
            s.panel.get_or_insert_with(PanelValues::default);
        });
        sh.cv.notify_all();
        sh.caps.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Change one of the panel's controls (checked against the rig's capabilities), and read
    /// it back: what was set, in words.
    pub fn panel_set(&self, c: Control) -> Result<String, String> {
        let caps = self.inner.shared.caps.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let c = c.check(&caps)?;
        self.call(false, Duration::from_secs(10), move |o| o.panel_set(&c))
    }

    /// Set the frequency, Hz (refused while keyed or read-only).
    pub fn set_freq(&self, hz: f64) -> Result<(), String> {
        self.call(false, Duration::from_secs(10), move |o| o.set_freq(hz))
    }

    /// Set the mode (Hamlib's name) and passband, Hz (0: normal); refused while keyed or
    /// read-only.
    pub fn set_mode(&self, mode: &str, width: i64) -> Result<(), String> {
        let m = mode.to_string();
        self.call(false, Duration::from_secs(10), move |o| o.set_mode(&m, width))
    }

    /// The frequency (Hz), mode and passband (Hz) of the current VFO, read from the rig.
    pub fn read(&self) -> Result<(f64, String, i64), String> {
        self.call(false, Duration::from_secs(10), |o| {
            o.poll();
            let s = o.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if s.ok { Ok((s.freq_hz, s.mode, s.width_hz)) } else { Err(s.error) }
        })
    }
}

/// No reads this long after a PTT command (the radio's switch between transmit and receive);
/// a reply's key in a link is gated by `LINK_READ_MAX`, the gap and `POLL_BEFORE_KEY`.
const POLL_AFTER_PTT: Duration = Duration::from_millis(250);
/// A held poll is tried again this often until it may go out.
const POLL_RETRY: Duration = Duration::from_millis(50);
/// A read in a link's gap leaves this much of the gap over twice the slowest read.
const GAP_MARGIN: Duration = Duration::from_millis(50);
/// The read time assumed before any read was measured.
const READ_UNKNOWN: Duration = Duration::from_millis(250);
/// No read starts this long before a queued burst's key.
const POLL_BEFORE_KEY: Duration = Duration::from_millis(500);
/// A due key not made (the burst dropped) stops holding reads this long after its time.
const KEY_DUE_STALE: Duration = Duration::from_secs(5);
/// In a link reads go out only when the slowest read measured is at most this: a key that
/// comes while one is in flight waits for it.
pub const LINK_READ_MAX: Duration = Duration::from_millis(50);

enum Next {
    Job(Job),
    Poll,
    Panel,
    Stop,
}

/// How long a Radio page's request keeps the panel's reads going.
pub const PANEL_KEEP: Duration = Duration::from_secs(5);
/// How often the panel reads the meters (and its next few controls).
const PANEL_EVERY: Duration = Duration::from_millis(250);
/// The panel's control reads per tick, after the meters.
const PANEL_READS: usize = 3;

fn run(owner: &mut Owner, sh: &Arc<Shared>) {
    let poll = (owner.settings.poll > 0.0).then(|| Duration::from_secs_f64(owner.settings.poll.max(0.2)));
    let mut next_poll = Instant::now();
    let mut next_panel = Instant::now();
    loop {
        let next = {
            let mut q = sh.q.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = q.urgent.pop_front() {
                    break Next::Job(j);
                }
                if q.stop {
                    break Next::Stop;
                }
                if let Some(j) = q.jobs.pop_front() {
                    break Next::Job(j);
                }
                let now = Instant::now();
                if poll.is_some() && now >= next_poll {
                    next_poll = now + poll.unwrap_or(PANEL_EVERY);
                    break Next::Poll;
                }
                let panel = sh.panel_on();
                if panel && now >= next_panel {
                    next_panel = now + PANEL_EVERY;
                    break Next::Panel;
                }
                let wake = [poll.map(|_| next_poll), panel.then_some(next_panel)].into_iter().flatten().min();
                q = match wake {
                    None => sh.cv.wait(q).unwrap_or_else(|e| e.into_inner()),
                    Some(w) => sh.cv.wait_timeout(q, w.saturating_duration_since(now)).unwrap_or_else(|e| e.into_inner()).0,
                };
            }
        };
        match next {
            Next::Job(j) => j(owner),
            Next::Poll => {
                if owner.may_poll() {
                    owner.poll();
                } else if let Some(p) = poll {
                    next_poll = Instant::now() + POLL_RETRY.min(p);
                }
            }
            Next::Panel => owner.panel_tick(),
            Next::Stop => return,
        }
    }
}

/// Seconds since the Unix epoch.
pub fn unix_time() -> f64 {
    unix_now()
}

fn unix_now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The Hamlib settings (token, value) for `s`, the rig's own path given as `path`.
pub fn conf_for(s: &RigSettings, path: &str, bridged: bool) -> Vec<(String, String)> {
    let mut c = vec![("rig_pathname".to_string(), path.to_string())];
    if s.baud > 0 {
        c.push(("serial_speed".into(), s.baud.to_string()));
    }
    if !s.civaddr.trim().is_empty() {
        c.push(("civaddr".into(), s.civaddr.trim().to_string()));
    }
    match (s.ptt, bridged) {
        // the CAT command, named on every rig rather than taken from Hamlib's defaults
        (PttBy::Cat, _) => {
            let micdata = h::model(s.model).is_some_and(|m| m.ptt_type == h::PTT_TYPE_RIG_MICDATA);
            c.push(("ptt_type".into(), if micdata { "RIGMICDATA" } else { "RIG" }.into()));
        }
        // keyed on the USB port itself, not through the terminal
        (_, true) => c.push(("ptt_type".into(), "None".into())),
        (PttBy::Rts, false) => {
            c.push(("ptt_type".into(), "RTS".into()));
            c.push(("ptt_pathname".into(), path.to_string()));
        }
        (PttBy::Dtr, false) => {
            c.push(("ptt_type".into(), "DTR".into()));
            c.push(("ptt_pathname".into(), path.to_string()));
        }
    }
    // the control lines the port opens with, set by Hamlib right after its open
    let serial = h::model(s.model).is_some_and(|m| m.port_type == h::PORT_SERIAL);
    if serial && !bridged && !is_pty(path) {
        let (rts, dtr) = line_levels(s);
        for (k, level) in [("rts_state", rts), ("dtr_state", dtr)] {
            if s.conf.iter().any(|(n, _)| n == k) {
                continue;
            }
            // Hamlib refuses an RTS state with hardware handshake (RTS is the handshake)
            if k == "rts_state" && hardware_handshake(s) {
                continue;
            }
            if let Some(l) = level {
                c.push((k.into(), if l { "ON" } else { "OFF" }.into()));
            }
        }
    }
    c.extend(s.conf.iter().cloned());
    c
}

/// The levels the rig port's RTS and DTR lines are set to at open (None: left as they are):
/// the line PTT keys by is left to PTT; otherwise `rts_state` / `dtr_state` in `conf` ("ON",
/// "OFF", "Unset"), else `rts` / `dtr`.
pub fn line_levels(s: &RigSettings) -> (Option<bool>, Option<bool>) {
    let one = |ptt: PttBy, key: &str, state: LineState| -> Option<bool> {
        if s.ptt == ptt {
            return None;
        }
        match s.conf.iter().rev().find(|(n, _)| n == key) {
            Some((_, v)) => match v.as_str() {
                "ON" => Some(true),
                "OFF" => Some(false),
                _ => None,
            },
            None => state.level(),
        }
    };
    (one(PttBy::Rts, "rts_state", s.rts), one(PttBy::Dtr, "dtr_state", s.dtr))
}

/// The rig's serial handshake is hardware (RTS/CTS): `serial_handshake` in `conf`, else the
/// model's default.
fn hardware_handshake(s: &RigSettings) -> bool {
    if let Some((_, v)) = s.conf.iter().rev().find(|(n, _)| n == "serial_handshake") {
        return v == "Hardware";
    }
    h::Rig::new(s.model).ok().and_then(|mut r| r.get_conf("serial_handshake").ok()).is_some_and(|v| v.trim() == "Hardware")
}

/// `path` is a pseudo-terminal (no control lines to set).
#[cfg(target_os = "linux")]
fn is_pty(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    // Unix98 pty slaves are character devices with majors 136-143, BSD-style slaves major 3
    std::fs::metadata(path).is_ok_and(|m| {
        let major = libc::major(m.rdev());
        (136..=143).contains(&major) || major == 3
    })
}

#[cfg(all(unix, not(target_os = "linux")))]
fn is_pty(path: &str) -> bool {
    std::fs::canonicalize(path).ok().and_then(|p| p.to_str().map(|p| {
        p.strip_prefix("/dev/ttys").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            || p.starts_with("/dev/pts/")
    })).unwrap_or(false)
}

#[cfg(not(unix))]
fn is_pty(_path: &str) -> bool {
    false
}

fn open_owner(settings: RigSettings, shared: Arc<Shared>) -> Result<Owner, String> {
    let what = format!("{} on {}", model_name(settings.model), settings.port);
    let mut rig = h::Rig::new(settings.model).map_err(|e| e.to_string())?;
    let m = h::model(settings.model);
    let ptt_type = m.as_ref().map(|m| m.ptt_type).unwrap_or(h::PTT_TYPE_UNKNOWN);
    if settings.keys && settings.ptt == PttBy::Cat && m.as_ref().and_then(|m| m.cat_ptt()) == Some(false) {
        return Err(format!("{what}: Hamlib has no CAT PTT for this model; key it by RTS or DTR (ptt.hamlib_ptt)"));
    }
    let bridge = if crate::usb::is_usb_name(&settings.port) {
        Some(Bridge::open(&settings, &mut rig).map_err(|e| format!("{what}: {e}"))?)
    } else {
        None
    };
    let path = bridge.as_ref().map(|b| b.slave.clone()).unwrap_or_else(|| settings.port.clone());
    let conf = conf_for(&settings, &path, bridge.is_some());
    for (k, v) in &conf {
        rig.set_conf(k, v).map_err(|e| format!("{what}: {e}"))?;
    }
    let lines_set = conf.iter().any(|(k, _)| k == "rts_state" || k == "dtr_state");
    rig.open().map_err(|e| if lines_set {
        format!("{what}: {e} (a port without RTS / DTR lines: set rig.rts and rig.dtr to \"leave\")")
    } else {
        format!("{what}: {e}")
    })?;
    // reads ask the rig, not Hamlib's cache
    let _ = rig.set_cache_timeout_ms(0);
    rig.set_freq_offset(settings.freq_offset_hz);
    let mut o = Owner { rig, settings, ptt_type, bridge, shared, panel_next: 0 };
    *o.shared.caps.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(PanelCaps::read(&o.rig));
    // the transmitter starts released
    if o.settings.keys {
        if let Err(e) = o.ptt(false) {
            log::warn!("rig: {what}: releasing PTT at open: {e}");
        }
    }
    Ok(o)
}

/// A pseudo-terminal whose slave side Hamlib opens, its master side pumped to a USB serial port.
struct Bridge {
    port: Arc<crate::usb::serial::Port>,
    slave: String,
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    #[cfg(unix)]
    _slave_fd: std::os::fd::OwnedFd,
}

impl Bridge {
    #[cfg(unix)]
    fn open(s: &RigSettings, rig: &mut h::Rig) -> io::Result<Bridge> {
        use crate::usb::serial::{Line, Parity, Port};
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        // the model's framing and speed, from Hamlib's defaults for it
        let get = |rig: &mut h::Rig, k: &str| rig.get_conf(k).ok().and_then(|v| v.trim().parse::<u32>().ok());
        let baud = if s.baud > 0 { s.baud } else { get(rig, "serial_speed").unwrap_or(9600) };
        let line = Line {
            data_bits: get(rig, "data_bits").map_or(8, |v| v as u8),
            stop_bits: get(rig, "stop_bits").map_or(1, |v| v as u8),
            parity: rig.get_conf("serial_parity").ok().and_then(|p| Parity::parse(&p)).unwrap_or_default(),
        };
        let port = Arc::new(Port::open_line(&s.port, baud, line)?);
        // the control lines as the settings ask (the PTT line is released at the rig's open)
        let (rts, dtr) = line_levels(s);
        if let Some(l) = rts {
            port.set_rts(l)?;
        }
        if let Some(l) = dtr {
            port.set_dtr(l)?;
        }
        let (master, slave_fd, slave) = open_pty()?;
        let master = Arc::new(master);
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        // terminal → radio
        {
            let (m, p, st) = (master.clone(), port.clone(), stop.clone());
            threads.push(std::thread::Builder::new().name("verityrf-rig-out".into()).spawn(move || {
                let mut buf = [0u8; 256];
                while !st.load(Ordering::Relaxed) {
                    let mut pfd = libc::pollfd { fd: m.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                    if unsafe { libc::poll(&mut pfd, 1, 100) } <= 0 {
                        continue;
                    }
                    let n = unsafe { libc::read(m.as_raw_fd(), buf.as_mut_ptr() as *mut _, buf.len()) };
                    if n <= 0 {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    if let Err(e) = p.write(&buf[..n as usize]) {
                        log::warn!("rig: USB serial write: {e}");
                    }
                }
            })?);
        }
        // radio → terminal
        {
            let (m, st) = (master.clone(), stop.clone());
            let mut rd = port.reader()?;
            threads.push(std::thread::Builder::new().name("verityrf-rig-in".into()).spawn(move || {
                let mut buf = [0u8; 256];
                while !st.load(Ordering::Relaxed) {
                    match rd.read(&mut buf, Duration::from_millis(100)) {
                        Ok(0) => {}
                        Ok(n) => {
                            let mut off = 0;
                            while off < n {
                                let w = unsafe { libc::write(m.as_raw_fd(), buf[off..n].as_ptr() as *const _, n - off) };
                                if w <= 0 {
                                    break;
                                }
                                off += w as usize;
                            }
                        }
                        Err(e) => {
                            log::warn!("rig: USB serial read: {e}");
                            std::thread::sleep(Duration::from_millis(200));
                        }
                    }
                }
            })?);
        }
        let _ = OwnedFd::from_raw_fd;
        log::info!("rig: {} bridged to {slave} at {baud} baud {}", s.port, line.describe());
        Ok(Bridge { port, slave, stop, threads, _slave_fd: slave_fd })
    }

    #[cfg(not(unix))]
    fn open(s: &RigSettings, _rig: &mut h::Rig) -> io::Result<Bridge> {
        Err(io::Error::new(io::ErrorKind::Unsupported,
                           format!("{}: a usb: device is not supported for Hamlib here; name the COM port", s.port)))
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// A raw pseudo-terminal: its master, an open slave descriptor (kept so the master never reads
/// end-of-file) and the slave's path.
#[cfg(unix)]
pub fn open_pty() -> io::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd, String)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    unsafe {
        let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        if m < 0 {
            return Err(io::Error::last_os_error());
        }
        let master = OwnedFd::from_raw_fd(m);
        if libc::grantpt(m) != 0 || libc::unlockpt(m) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut name = [0 as libc::c_char; 128];
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let r = libc::ptsname_r(m, name.as_mut_ptr(), name.len());
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let r = {
            let p = libc::ptsname(m);
            if p.is_null() {
                -1
            } else {
                libc::strncpy(name.as_mut_ptr(), p, name.len() - 1);
                0
            }
        };
        if r != 0 {
            return Err(io::Error::last_os_error());
        }
        let path = std::ffi::CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
        let cpath = std::ffi::CString::new(path.clone()).unwrap();
        let s = libc::open(cpath.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        if s < 0 {
            return Err(io::Error::last_os_error());
        }
        let slave = OwnedFd::from_raw_fd(s);
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(s, &mut t) == 0 {
            libc::cfmakeraw(&mut t);
            libc::tcsetattr(s, libc::TCSANOW, &t);
        }
        Ok((master, slave, path))
    }
}

/// Another program's rigctld, read for display (`ptt.method = "rigctld"` with `rig.control =
/// "read"`): Hamlib's NET rigctl model on a connection of its own; it never keys or sets.
pub fn rigctld_reader(addr: &str, poll: f64) -> Result<RigHandle, String> {
    RigHandle::open(RigSettings { freq_offset_hz: 0.0, model: 2, port: addr.to_string(), baud: 0, civaddr: String::new(), conf: vec![],
                                  ptt: PttBy::Cat, rts: LineState::Leave, dtr: LineState::Leave, ptt_data: false, poll, read_only: true, set_freq: false,
                                  set_mode: false, keys: false, presets: Presets::default(), split: Split::default() },
                    Duration::from_secs(10))
}

/// A PTT device with a rig reader beside it, kept open as long as the device.
pub struct WithRig {
    pub ptt: Box<dyn Ptt>,
    pub rig: RigHandle,
}

impl Ptt for WithRig {
    fn set(&mut self, on: bool) -> io::Result<()> {
        self.ptt.set(on)
    }
    fn lead(&self) -> f64 {
        self.ptt.lead()
    }
    fn tail(&self) -> f64 {
        self.ptt.tail()
    }
    fn latency(&self) -> f64 {
        self.ptt.latency()
    }
    fn describe(&self) -> String {
        self.ptt.describe()
    }
    fn check(&mut self) -> io::Result<String> {
        self.ptt.check()
    }
    fn key_soon(&mut self, at: f64) {
        self.ptt.key_soon(at)
    }
    fn unkey_soon(&mut self, at: f64) {
        self.ptt.unkey_soon(at);
        self.rig.unkey_soon(at);
    }
}

/// PTT through the rig thread.
pub struct HamlibPtt {
    rig: RigHandle,
    pub lead: f64,
    pub tail: f64,
    pub latency: f64,
}

impl HamlibPtt {
    /// The PTT of `rig`, its latency measured (5 reads, the median).
    /// With VFO split the measured TX retune is added (it goes before keying).
    pub fn new(rig: RigHandle, lead: f64, tail: f64) -> HamlibPtt {
        let mut latency = match rig.round_trip(5) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("rig: {}: round trip not measured: {e}", rig.describe());
                0.0
            }
        };
        if rig.split_kind() == SplitKind::Vfo {
            match rig.call(false, Duration::from_secs(20), |o| o.split_test()) {
                Ok(t) => log::info!("rig: {t}"),
                Err(e) => log::warn!("rig: split retune not measured: {e}"),
            }
            if let Some(ms) = rig.state().retune_ms {
                latency += ms / 1e3;
            }
        }
        HamlibPtt { rig, lead, tail, latency }
    }

    pub fn rig(&self) -> &RigHandle {
        &self.rig
    }
}

/// How long a PTT command may take before it counts as failed.
const PTT_TIMEOUT: Duration = Duration::from_secs(10);

impl Ptt for HamlibPtt {
    fn set(&mut self, on: bool) -> io::Result<()> {
        *self.rig.inner.shared.last_ptt.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        if on {
            *self.rig.inner.shared.key_due.lock().unwrap_or_else(|e| e.into_inner()) = None;
        } else {
            *self.rig.inner.shared.unkey_due.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let t0 = Instant::now();
        let r = self.rig.call(true, PTT_TIMEOUT, move |o| {
            let vfo_split = o.settings.split.kind == SplitKind::Vfo;
            if on && vfo_split {
                // to the TX frequency, confirmed, before keying; a failed or slow retune skips
                // the transmission rather than sending on the receive frequency
                let tx = o.settings.split.tx_hz;
                match o.retune(tx) {
                    Ok(t) if t <= RETUNE_LIMIT => o.set_state(|s| s.retune_ms = Some(s.retune_ms.unwrap_or(0.0).max(t * 1e3))),
                    Ok(t) => {
                        let rx = o.settings.split.rx_hz;
                        let _ = o.retune(rx);
                        return Err(format!("split: retune to TX took {:.0} ms (over {:.0} ms): not keyed", t * 1e3, RETUNE_LIMIT * 1e3));
                    }
                    Err(e) => {
                        let rx = o.settings.split.rx_hz;
                        let _ = o.retune(rx);
                        return Err(format!("split: retune to TX failed ({e}): not keyed"));
                    }
                }
            }
            let mut r = o.ptt(on);
            if r.is_err() && on {
                // the link to the rig may have been lost: open it again once
                if o.reopen().is_ok() {
                    r = o.ptt(on);
                }
            } else if r.is_err() {
                // a release is tried again
                for _ in 0..3 {
                    std::thread::sleep(Duration::from_millis(50));
                    r = o.ptt(false);
                    if r.is_ok() {
                        break;
                    }
                    if o.reopen().is_ok() {
                        r = o.ptt(false);
                        if r.is_ok() {
                            break;
                        }
                    }
                }
            }
            if !on && vfo_split && r.is_ok() {
                // back to the receive frequency, tried again on failure
                let rx = o.settings.split.rx_hz;
                let mut ok = false;
                for _ in 0..3 {
                    if o.retune(rx).is_ok() {
                        ok = true;
                        break;
                    }
                }
                if !ok {
                    log::error!("rig: split: retune back to RX {} failed", fmt_freq(rx));
                    o.set_state(|s| s.error = format!("retune back to RX {} failed", fmt_freq(rx)));
                }
            }
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            match &r {
                Ok(()) => o.set_state(|s| {
                    if on { s.key_ms = Some(ms) } else { s.unkey_ms = Some(ms) }
                    s.keyed = on;
                    s.ok = true;
                    s.error.clear();
                }),
                Err(e) => o.set_state(|s| {
                    s.ok = false;
                    s.error = e.clone();
                    if !on {
                        log::error!("rig: PTT release failed: {e}");
                    }
                }),
            }
            r
        });
        r.map_err(io::Error::other)
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn latency(&self) -> f64 {
        self.latency
    }
    fn key_soon(&mut self, at: f64) {
        let d = Instant::now() + Duration::from_secs_f64((at - unix_now()).max(0.0));
        *self.rig.inner.shared.key_due.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
    }
    fn unkey_soon(&mut self, at: f64) {
        self.rig.unkey_soon(at);
    }
    fn describe(&self) -> String {
        format!("Hamlib {} (lead {:.3} s, latency {:.3} s, tail {:.3} s)", self.rig.describe(), self.lead,
                self.latency, self.tail)
    }
    fn check(&mut self) -> io::Result<String> {
        let (f, m, _) = self.rig.read().map_err(io::Error::other)?;
        Ok(format!("{}: {:.0} Hz {m}", self.rig.describe(), f))
    }
}

/// Settings' Check: open the rig (or use the engine's own when it is this one), read its
/// frequency and mode and time the round trip; never keys.
pub fn check(settings: &RigSettings) -> Result<String, String> {
    let (rig, own) = match current().filter(|r| {
        let s = r.state();
        s.model == settings.model && s.port == settings.port
    }) {
        Some(r) => (r, true),
        None => (RigHandle::open(settings.clone(), Duration::from_secs(20))?, false),
    };
    let t = rig.call(false, Duration::from_secs(30), |o| o.check_text())?;
    Ok(if own { format!("{t} (the engine's open rig)") } else { t })
}

/// "14.105.000 MHz".
pub fn fmt_freq(hz: f64) -> String {
    let k = hz.round() as u64;
    format!("{}.{:03}.{:03} MHz", k / 1_000_000, (k / 1000) % 1000, k % 1000)
}

/// Stand-in radios on a pseudo-terminal, for tests: an Icom CI-V radio (it echoes each frame
/// and answers) and a 5-byte Yaesu CAT radio (FT-817/857/897). Every byte received is kept.
#[cfg(unix)]
#[doc(hidden)]
pub mod fake {
    use super::*;
    use std::os::fd::{AsRawFd, OwnedFd};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        Icom,
        Yaesu5,
    }

    /// The radio's state as the fake keeps it.
    #[derive(Debug, Clone, Default)]
    pub struct Radio {
        pub freq: u64,
        pub ptt: bool,
        /// Every byte received, in order.
        pub rx: Vec<u8>,
        /// Answer nothing (a radio switched off).
        pub mute: bool,
        /// Icom: mode byte (01 USB, 05 FM) and data flag; Yaesu: mode byte (0A DIG, 0C PKT).
        pub mode: u8,
        pub data: bool,
        pub split: bool,
        pub freq_b: u64,
        pub vfo_b: bool,
        /// Answer this late, ms (a slow radio).
        pub delay_ms: u64,
        /// Yaesu: the TX status always reads transmitting (a backend that misreads it).
        pub ptt_stuck: bool,
        /// Yaesu: this many mode commands are acknowledged but not taken; u32::MAX:
        /// every one.
        pub ignore_modes: u32,
        /// Yaesu: the DIG MODE menu (0 RTTY-L, 1 RTTY-U, 2 PSK-L, 3 PSK-U, 4 USER-L, 5 USER-U).
        pub dig_mode: u8,
    }

    pub struct FakeRig {
        pub path: String,
        pub radio: Arc<Mutex<Radio>>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
        _slave: OwnedFd,
    }

    impl Drop for FakeRig {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn bcd(f: u64) -> [u8; 5] {
        let mut b = [0u8; 5];
        let mut f = f;
        for x in &mut b {
            let lo = (f % 10) as u8;
            f /= 10;
            let hi = (f % 10) as u8;
            f /= 10;
            *x = (hi << 4) | lo;
        }
        b
    }

    fn unbcd(b: &[u8]) -> u64 {
        b.iter().rev().fold(0, |a, x| a * 100 + ((x >> 4) * 10 + (x & 15)) as u64)
    }

    impl FakeRig {
        pub fn start(kind: Kind) -> FakeRig {
            let (master, slave, path) = open_pty().expect("pty");
            let radio = Arc::new(Mutex::new(Radio { freq: 144_174_000, freq_b: 144_300_000, mode: 1, dig_mode: 5, ..Default::default() }));
            let stop = Arc::new(AtomicBool::new(false));
            let (r, st) = (radio.clone(), stop.clone());
            let thread = std::thread::spawn(move || {
                let fd = master.as_raw_fd();
                let mut buf: Vec<u8> = Vec::new();
                let mut b = [0u8; 256];
                let send = |d: &[u8]| unsafe {
                    libc::write(fd, d.as_ptr() as *const _, d.len());
                };
                while !st.load(Ordering::Relaxed) {
                    let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                    if unsafe { libc::poll(&mut pfd, 1, 50) } <= 0 {
                        continue;
                    }
                    let n = unsafe { libc::read(fd, b.as_mut_ptr() as *mut _, b.len()) };
                    if n <= 0 {
                        continue;
                    }
                    let mut rad = r.lock().unwrap();
                    rad.rx.extend_from_slice(&b[..n as usize]);
                    if rad.mute {
                        continue;
                    }
                    if rad.delay_ms > 0 {
                        let d = rad.delay_ms;
                        drop(rad);
                        std::thread::sleep(Duration::from_millis(d));
                        rad = r.lock().unwrap();
                    }
                    buf.extend_from_slice(&b[..n as usize]);
                    match kind {
                        Kind::Yaesu5 => {
                            while buf.len() >= 5 {
                                let cmd: Vec<u8> = buf.drain(..5).collect();
                                let rep: Vec<u8> = match cmd[4] {
                                    0x01 => {
                                        rad.freq = unbcd(&[cmd[3], cmd[2], cmd[1], cmd[0]]) * 10;
                                        vec![]
                                    }
                                    0x03 => {
                                        let d = bcd(rad.freq / 10);
                                        vec![d[3], d[2], d[1], d[0], rad.mode]
                                    }
                                    0x07 => {
                                        if rad.ignore_modes > 0 {
                                            if rad.ignore_modes != u32::MAX {
                                                rad.ignore_modes -= 1;
                                            }
                                        } else {
                                            rad.mode = cmd[0];
                                        }
                                        // acknowledged whether taken or not, as the FT-897 does
                                        vec![0x00]
                                    }
                                    0x08 => {
                                        rad.ptt = true;
                                        vec![0x00]
                                    }
                                    0x88 => {
                                        rad.ptt = false;
                                        vec![0x00]
                                    }
                                    0x02 => {
                                        rad.split = true;
                                        vec![0x00]
                                    }
                                    0x82 => {
                                        rad.split = false;
                                        vec![0x00]
                                    }
                                    0x81 => {
                                        rad.vfo_b = !rad.vfo_b;
                                        let (a, b) = (rad.freq, rad.freq_b);
                                        rad.freq = b;
                                        rad.freq_b = a;
                                        vec![]
                                    }
                                    // TX status: bit 7 clear while transmitting; RX status
                                    0xF7 => vec![if rad.ptt || rad.ptt_stuck { 0x00 } else { 0x80 } | if rad.split { 0x00 } else { 0x20 }],
                                    0xE7 => vec![0x00],
                                    // EEPROM read: two bytes from the address; 0x78 holds the DIG MODE menu in bits 5-7
                                    0xBB => vec![if cmd[1] == 0x78 { rad.dig_mode << 5 } else { 0x00 }, 0x00],
                                    _ => vec![],
                                };
                                if !rep.is_empty() {
                                    send(&rep);
                                }
                            }
                        }
                        Kind::Icom => {
                            while let Some(end) = buf.iter().position(|&x| x == 0xfd) {
                                let fr: Vec<u8> = buf.drain(..=end).collect();
                                if fr.len() < 6 || fr[0] != 0xfe || fr[1] != 0xfe {
                                    continue;
                                }
                                send(&fr); // the CI-V bus echo
                                let (to, from, cmd) = (fr[2], fr[3], fr[4]);
                                let body = &fr[5..fr.len() - 1];
                                let mut rep = vec![0xfe, 0xfe, from, to];
                                let ok = |rep: &mut Vec<u8>| rep.extend([0xfb]);
                                match cmd {
                                    0x03 => {
                                        rep.push(0x03);
                                        rep.extend(bcd(rad.freq));
                                    }
                                    0x05 => {
                                        rad.freq = unbcd(&body[..5]);
                                        ok(&mut rep);
                                    }
                                    0x04 => rep.extend([0x04, rad.mode, 0x01]),
                                    0x06 => {
                                        rad.mode = body[0];
                                        ok(&mut rep);
                                    }
                                    0x25 if body.len() > 1 => {
                                        let f = unbcd(&body[1..6]);
                                        if body[0] == 0 { rad.freq = f } else { rad.freq_b = f }
                                        ok(&mut rep);
                                    }
                                    0x25 => {
                                        rep.extend([0x25, body[0]]);
                                        rep.extend(bcd(if body[0] == 0 { rad.freq } else { rad.freq_b }));
                                    }
                                    0x26 if body.len() > 1 => {
                                        rad.mode = body[1];
                                        rad.data = body.get(2).is_some_and(|d| *d != 0);
                                        ok(&mut rep);
                                    }
                                    0x26 => rep.extend([0x26, body[0], rad.mode, rad.data as u8, 0x01]),
                                    0x1a if body.first() == Some(&0x06) && body.len() == 1 => {
                                        rep.extend([0x1a, 0x06, rad.data as u8, 0x01])
                                    }
                                    0x1c if body.len() == 1 => rep.extend([0x1c, 0x00, rad.ptt as u8]),
                                    0x1c if body.len() >= 2 => {
                                        rad.ptt = body[1] != 0;
                                        ok(&mut rep);
                                    }
                                    0x0f if body.is_empty() => rep.extend([0x0f, rad.split as u8]),
                                    0x0f => {
                                        rad.split = body[0] == 1;
                                        ok(&mut rep);
                                    }
                                    0x07 if body.first() == Some(&0xd2) && body.len() == 1 => rep.extend([0x07, 0xd2, 0x00]),
                                    0x07 => {
                                        if body.first() == Some(&0x01) {
                                            rad.vfo_b = true;
                                        } else if body.first() == Some(&0x00) {
                                            rad.vfo_b = false;
                                        }
                                        ok(&mut rep);
                                    }
                                    0x19 => rep.extend([0x19, 0x00, to]),
                                    0x16 if body.first() == Some(&0x5a) && body.len() == 1 => rep.extend([0x16, 0x5a, 0x00]),
                                    _ => ok(&mut rep),
                                }
                                rep.push(0xfd);
                                send(&rep);
                            }
                        }
                    }
                }
            });
            FakeRig { path, radio, stop, thread: Some(thread), _slave: slave }
        }

        pub fn rx(&self) -> Vec<u8> {
            self.radio.lock().unwrap().rx.clone()
        }

        pub fn clear(&self) {
            self.radio.lock().unwrap().rx.clear();
        }

        pub fn set_mute(&self, on: bool) {
            self.radio.lock().unwrap().mute = on;
        }

        pub fn ptt(&self) -> bool {
            self.radio.lock().unwrap().ptt
        }
    }

    /// Whether `needle` occurs in `hay`.
    pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::fake::{FakeRig, Kind, contains};
    use super::*;

    fn settings(model: u32, port: &str, ptt: PttBy) -> RigSettings {
        RigSettings { freq_offset_hz: 0.0, model, port: port.into(), baud: 0, civaddr: String::new(), conf: vec![], ptt, rts: LineState::Low,
                      dtr: LineState::Low, ptt_data: true,
                      poll: 0.0, read_only: false, set_freq: false, set_mode: false, keys: true,
                      presets: Presets { hf_mode: "PKTUSB".into(), fm_mode: "PKTFM".into(), hf_freq_hz: 14_105_000.0,
                                         fm_freq_hz: 145_175_000.0, ..Default::default() },
                      split: Split::default() }
    }

    #[test]
    fn the_panel_on_the_dummy_rig() {
        if !h::available() {
            return;
        }
        let rig = RigHandle::open(settings(1, "", PttBy::Cat), Duration::from_secs(10)).unwrap();
        assert!(rig.state().panel.is_none());
        let caps = rig.panel_keepalive();
        assert!(caps.level("AF").is_some_and(|l| l.set));
        // the meters and the controls come in while the page keeps the panel alive
        let t = Instant::now();
        loop {
            rig.panel_keepalive();
            let p = rig.state().panel.unwrap();
            if p.meters.contains_key("STRENGTH") && p.levels.contains_key("AF") && p.funcs.contains_key("NB") && p.vfo.is_some() {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "{p:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(rig.panel_set(Control::Level("AF".into(), 0.3)).unwrap(), "AF gain 30 %");
        assert!((rig.state().panel.unwrap().levels["AF"] - 0.3).abs() < 1e-6);
        let pre = caps.level("PREAMP").unwrap().choices[1].clone();
        assert_eq!(rig.panel_set(Control::Level("PREAMP".into(), pre.value)).unwrap(), format!("Preamp {}", pre.label));
        assert_eq!(rig.state().panel.unwrap().levels["PREAMP"], pre.value);
        assert_eq!(rig.panel_set(Control::Func("NB".into(), true)).unwrap(), "Noise blanker on");
        assert!(rig.state().panel.unwrap().funcs["NB"]);
        assert_eq!(rig.panel_set(Control::Rit(150)).unwrap(), "RIT +150 Hz");
        assert_eq!(rig.state().panel.unwrap().rit_hz, Some(150));
        assert_eq!(rig.panel_set(Control::Vfo("VFOB".into())).unwrap(), "VFO VFOB");
        assert_eq!(rig.state().panel.unwrap().vfo.as_deref(), Some("VFOB"));
        assert!(rig.panel_set(Control::Level("NOSUCH".into(), 1.0)).is_err());
        // keyed (a burst or a tune): the transmit meters
        rig.set_poll_gates(true, false);
        let t = Instant::now();
        while !rig.state().panel.unwrap().meters.keys().any(|k| k == "SWR" || k == "ALC" || k.starts_with("RFPOWER")) {
            rig.panel_keepalive();
            assert!(t.elapsed() < Duration::from_secs(5), "{:?}", rig.state().panel);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!rig.state().panel.unwrap().meters.contains_key("STRENGTH"));
        // keyed with the release near: nothing
        rig.unkey_soon(unix_now() + 0.05);
        std::thread::sleep(Duration::from_millis(100));
        let at = rig.state().panel.unwrap().meters_at;
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(rig.state().panel.unwrap().meters_at, at);
        rig.set_poll_gates(false, false);
        // in a link: the meters go on (a fast rig), the controls do not
        rig.set_poll_gates(false, true);
        let at = rig.state().panel.unwrap().meters_at;
        let t = Instant::now();
        while rig.state().panel.unwrap().meters_at == at {
            rig.panel_keepalive();
            assert!(t.elapsed() < Duration::from_secs(5), "no meters in a link");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn ic9700_cat_ptt_bytes() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let rig = RigHandle::open(settings(3081, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        let mut p = HamlibPtt::new(rig.clone(), 0.05, 0.02);
        assert!(p.latency >= 0.0 && p.latency < 0.5, "{}", p.latency);
        fake.clear();
        p.set(true).unwrap();
        assert!(fake.ptt());
        assert!(contains(&fake.rx(), &[0xfe, 0xfe, 0xa2, 0xe0, 0x1c, 0x00, 0x01, 0xfd]), "{:02x?}", fake.rx());
        assert!(rig.state().keyed);
        fake.clear();
        p.set(false).unwrap();
        assert!(!fake.ptt());
        assert!(contains(&fake.rx(), &[0xfe, 0xfe, 0xa2, 0xe0, 0x1c, 0x00, 0x00, 0xfd]), "{:02x?}", fake.rx());
        let (f, _, _) = rig.read().unwrap();
        assert_eq!(f, 144_174_000.0);
        assert!(p.describe().contains("Icom IC-9700"), "{}", p.describe());
    }

    #[test]
    fn civaddr_setting_is_used() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.civaddr = "0x94".into();
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let mut p = HamlibPtt::new(rig, 0.0, 0.0);
        fake.clear();
        p.set(true).unwrap();
        p.set(false).unwrap();
        assert!(contains(&fake.rx(), &[0xfe, 0xfe, 0x94, 0xe0, 0x1c, 0x00, 0x01, 0xfd]), "{:02x?}", fake.rx());
    }

    #[test]
    fn ft897_cat_ptt_bytes() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let rig = RigHandle::open(settings(1023, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        let mut p = HamlibPtt::new(rig, 0.05, 0.02);
        fake.clear();
        p.set(true).unwrap();
        assert!(fake.ptt());
        assert!(contains(&fake.rx(), &[0, 0, 0, 0, 0x08]), "{:02x?}", fake.rx());
        fake.clear();
        p.set(false).unwrap();
        assert!(!fake.ptt());
        assert!(contains(&fake.rx(), &[0, 0, 0, 0, 0x88]), "{:02x?}", fake.rx());
    }

    /// Rigs of `model` in this process set up with PTT None (opened on a stand-in radio, as a
    /// read-only Check) and RTS / DTR (set up, not opened).
    pub(crate) fn other_ptt_types(model: u32, kind: Kind) -> (FakeRig, RigHandle, Vec<h::Rig>) {
        let fake = FakeRig::start(kind);
        let mut s = settings(model, &fake.path, PttBy::Cat);
        s.keys = false;
        s.conf = vec![("ptt_type".into(), "None".into())];
        let none = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let mut rigs = Vec::new();
        for v in ["RTS", "DTR", "None"] {
            let mut r = h::Rig::new(model).unwrap();
            r.set_conf("ptt_type", v).unwrap();
            r.set_conf("ptt_pathname", "/dev/null").unwrap();
            rigs.push(r);
        }
        (fake, none, rigs)
    }

    #[test]
    fn cat_ptt_keys_beside_rigs_with_other_ptt_types() {
        if !h::available() {
            return;
        }
        let on_off = |kind: Kind| match kind {
            Kind::Yaesu5 => (vec![0u8, 0, 0, 0, 0x08], vec![0u8, 0, 0, 0, 0x88]),
            _ => (vec![0x1cu8, 0x00, 0x01, 0xfd], vec![0x1cu8, 0x00, 0x00, 0xfd]),
        };
        for (model, kind) in [(1023, Kind::Yaesu5), (3081, Kind::Icom)] {
            let (on, off) = on_off(kind);
            let key = |fake: &FakeRig, p: &mut HamlibPtt| {
                fake.clear();
                p.set(true).unwrap();
                assert!(fake.ptt() && contains(&fake.rx(), &on), "model {model} keyed: {:02x?}", fake.rx());
                fake.clear();
                p.set(false).unwrap();
                assert!(!fake.ptt() && contains(&fake.rx(), &off), "model {model} released: {:02x?}", fake.rx());
            };
            // the others first, then the CAT rig opened
            let others = other_ptt_types(model, kind);
            let fake = FakeRig::start(kind);
            let rig = RigHandle::open(settings(model, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
            let mut p = HamlibPtt::new(rig, 0.0, 0.0);
            key(&fake, &mut p);
            drop(others);
            key(&fake, &mut p);
            // the CAT rig open first, the others set up while it is
            let others = other_ptt_types(model, kind);
            key(&fake, &mut p);
            drop((p, others));
        }
    }

    #[test]
    fn cat_ptt_refused_when_the_rigs_ptt_type_is_not_cat() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let rig = RigHandle::open(settings(1023, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        rig.call(false, Duration::from_secs(5), |o| o.rig.set_conf("ptt_type", "None").map_err(|e| e.to_string())).unwrap();
        let mut p = HamlibPtt::new(rig, 0.0, 0.0);
        let e = p.set(true).unwrap_err().to_string();
        assert!(e.contains("PTT type for this rig is None"), "{e}");
    }

    #[test]
    fn release_trusted_when_the_ptt_read_is_wrong() {
        if !h::available() {
            return;
        }
        // the radio's PTT state reads keyed all the time: a release is the command's answer,
        // never re-read, retried or reported failed
        let fake = FakeRig::start(Kind::Yaesu5);
        fake.radio.lock().unwrap().ptt_stuck = true;
        let rig = RigHandle::open(settings(1023, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        let mut p = HamlibPtt::new(rig.clone(), 0.0, 0.0);
        for _ in 0..2 {
            p.set(true).unwrap();
            assert!(fake.ptt() && rig.state().keyed);
            fake.clear();
            p.set(false).unwrap();
            assert!(!fake.ptt());
            assert_eq!(fake.rx().iter().filter(|&&b| b == 0x88).count(), 1, "one release command: {:02x?}", fake.rx());
            let st = rig.state();
            assert!(!st.keyed && st.error.is_empty(), "{st:?}");
        }
    }

    #[test]
    fn rig_not_answering_fails_and_releases() {
        if !h::available() {
            return;
        }
        // nothing on the port answers: open fails with a message naming the rig
        let fake = FakeRig::start(Kind::Icom);
        fake.set_mute(true);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.conf = vec![("timeout".into(), "100".into()), ("retry".into(), "0".into())];
        match RigHandle::open(s.clone(), Duration::from_secs(30)) {
            Err(e) => assert!(e.contains("IC-9700"), "{e}"),
            // Hamlib may open an Icom that does not answer; keying it must then fail
            Ok(rig) => {
                let mut p = HamlibPtt { rig, lead: 0.0, tail: 0.0, latency: 0.0 };
                assert!(p.set(true).is_err());
            }
        }
        // a radio that stops answering while keyed (the cable pulled): the release is
        // reported failed and the rig marked not answering; closing the rig releases it once
        // the radio answers again
        let fake = FakeRig::start(Kind::Icom);
        let rig = RigHandle::open(settings(3081, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        rig.call(false, Duration::from_secs(5), |o| {
            o.rig.set_conf("timeout", "100").map_err(|e| e.to_string())?;
            o.rig.set_conf("retry", "0").map_err(|e| e.to_string())
        }).unwrap();
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        p.set(true).unwrap();
        assert!(fake.ptt());
        fake.set_mute(true);
        let t = Instant::now();
        assert!(p.set(false).is_err());
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        let st = rig.state();
        assert!(!st.ok && st.keyed && !st.error.is_empty(), "{st:?}");
        fake.set_mute(false);
        drop(p);
        drop(rig);
        assert!(!fake.ptt(), "released when the rig is closed");
    }

    /// The rig's port goes away under an open rig (a USB serial adapter unplugged: the
    /// terminal hangs up and its reads give end of file): reads fail instead of spinning in
    /// Hamlib, the release and the close end in bounded time.
    #[test]
    fn port_gone_reads_fail_and_close_is_bounded() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let mut s = settings(1023, &fake.path, PttBy::Cat);
        s.poll = 0.5;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        let t = Instant::now();
        while rig.state().freq_hz == 0.0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(rig.state().ok, "{:?}", rig.state());
        drop(fake);
        // the polls after it fail and the rig thread still takes jobs
        let t = Instant::now();
        while rig.state().ok && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!rig.state().ok, "a poll on a port gone did not fail: {:?}", rig.state());
        let t = Instant::now();
        let _ = p.set(false);
        assert!(t.elapsed() < Duration::from_secs(5), "release took {:?}", t.elapsed());
        let r = rig.call(false, Duration::from_secs(5), |o| o.rig.get_freq(h::VFO_CURR).map_err(|e| e.to_string()));
        assert!(r.is_err() && !r.as_ref().unwrap_err().contains("no answer within"), "{r:?}");
        let t = Instant::now();
        drop(p);
        drop(rig);
        assert!(t.elapsed() < Duration::from_secs(3), "close took {:?}", t.elapsed());
    }

    /// A rig thread that never comes back from a call (a driver or Hamlib call blocked): PTT
    /// commands time out, and dropping the last handle returns after `CLOSE_WAIT`, leaving
    /// the thread running.
    #[test]
    fn close_is_bounded_when_the_rig_thread_is_stuck() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let rig = RigHandle::open(settings(1023, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        let (tx, rx) = mpsc::channel::<()>();
        let rx = Mutex::new(rx);
        let stuck = rig.call(false, Duration::from_millis(200), move |_| {
            let _ = rx.lock().unwrap().recv();
            Ok(())
        });
        assert!(stuck.unwrap_err().contains("no answer within"));
        let t = Instant::now();
        drop(rig);
        let took = t.elapsed();
        assert!(took >= CLOSE_WAIT && took < CLOSE_WAIT + Duration::from_secs(2), "close took {took:?}");
        // the thread ends once the call returns
        drop(tx);
    }

    #[test]
    fn port_missing_is_a_clear_error() {
        if !h::available() {
            return;
        }
        let e = RigHandle::open(settings(1023, "/dev/verityrf-no-such-port", PttBy::Cat), Duration::from_secs(20))
            .err().unwrap();
        assert!(e.contains("FT-897") && e.contains("/dev/verityrf-no-such-port"), "{e}");
    }

    #[test]
    fn guarded_hamlib_released_on_drop_and_max() {
        if !h::available() {
            return;
        }
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let fake = FakeRig::start(Kind::Icom);
        let rig = RigHandle::open(settings(3081, &fake.path, PttBy::Cat), Duration::from_secs(20)).unwrap();
        let p = HamlibPtt::new(rig, 0.0, 0.0);
        let mut g = crate::ptt::Guarded::new(Box::new(p), 1.0, None);
        g.set(true).unwrap();
        assert!(fake.ptt());
        let t = Instant::now();
        while fake.ptt() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!fake.ptt(), "the max key-down watchdog released it");
        g.set(true).unwrap();
        assert!(fake.ptt());
        drop(g);
        assert!(!fake.ptt(), "dropping the guarded device released it");
    }

    #[test]
    fn rts_on_the_rigs_own_port() {
        let s = settings(1023, "/dev/ttyUSB0", PttBy::Rts);
        let c = conf_for(&s, "/dev/ttyUSB0", false);
        assert!(c.contains(&("ptt_type".into(), "RTS".into())));
        assert!(c.contains(&("ptt_pathname".into(), "/dev/ttyUSB0".into())));
        let c = conf_for(&s, "/dev/pts/7", true);
        assert!(c.contains(&("ptt_type".into(), "None".into())));
        assert!(c.contains(&("rig_pathname".into(), "/dev/pts/7".into())));
        let mut s = settings(3081, "COM3", PttBy::Cat);
        s.baud = 19200;
        s.civaddr = "0xA2".into();
        s.conf = vec![("filter_fm".into(), "2".into())];
        let cat = if h::model(3081).is_some_and(|m| m.ptt_type == h::PTT_TYPE_RIG_MICDATA) { "RIGMICDATA" } else { "RIG" };
        assert_eq!(conf_for(&s, "COM3", false), vec![("rig_pathname".into(), "COM3".into()),
            ("serial_speed".into(), "19200".into()), ("civaddr".into(), "0xA2".into()),
            ("ptt_type".into(), cat.into()), ("rts_state".into(), "OFF".into()), ("dtr_state".into(), "OFF".into()),
            ("filter_fm".into(), "2".into())]);
    }

    /// The conf items for the RTS and DTR lines.
    fn line_items(s: &RigSettings, path: &str, bridged: bool) -> Vec<(String, String)> {
        conf_for(s, path, bridged).into_iter().filter(|(k, _)| k == "rts_state" || k == "dtr_state").collect()
    }

    fn items(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn control_lines_at_open() {
        if !h::available() {
            return;
        }
        use LineState::*;
        // every combination of the two settings, keyed by CAT: both lines as set
        for rts in [Low, High, Leave] {
            for dtr in [Low, High, Leave] {
                let mut s = settings(1023, "/dev/ttyUSB0", PttBy::Cat);
                (s.rts, s.dtr) = (rts, dtr);
                let mut want = Vec::new();
                for (k, st) in [("rts_state", rts), ("dtr_state", dtr)] {
                    if let Some(l) = st.level() {
                        want.push((k, if l { "ON" } else { "OFF" }));
                    }
                }
                assert_eq!(line_items(&s, "/dev/ttyUSB0", false), items(&want), "rts {rts:?} dtr {dtr:?}");
                assert_eq!(line_levels(&s), (rts.level(), dtr.level()));
            }
        }
        // the PTT line is left to PTT (Hamlib refuses a state for it, and releases it at open);
        // the other line takes its setting
        for st in [Low, High, Leave] {
            let mut s = settings(1023, "/dev/ttyUSB0", PttBy::Rts);
            (s.rts, s.dtr) = (High, st);
            let want: Vec<(&str, &str)> = st.level().map(|l| ("dtr_state", if l { "ON" } else { "OFF" })).into_iter().collect();
            assert_eq!(line_items(&s, "/dev/ttyUSB0", false), items(&want));
            assert_eq!(line_levels(&s), (None, st.level()));
            let mut s = settings(1023, "/dev/ttyUSB0", PttBy::Dtr);
            (s.rts, s.dtr) = (st, High);
            let want: Vec<(&str, &str)> = st.level().map(|l| ("rts_state", if l { "ON" } else { "OFF" })).into_iter().collect();
            assert_eq!(line_items(&s, "/dev/ttyUSB0", false), items(&want));
            assert_eq!(line_levels(&s), (st.level(), None));
        }
        // an explicit rts_state / dtr_state in conf wins, given once, where the user put it
        let mut s = settings(1023, "/dev/ttyUSB0", PttBy::Cat);
        s.conf = items(&[("rts_state", "ON"), ("dtr_state", "Unset")]);
        assert_eq!(line_items(&s, "/dev/ttyUSB0", false), items(&[("rts_state", "ON"), ("dtr_state", "Unset")]));
        assert_eq!(line_levels(&s), (Some(true), None));
        // a network rig, a USB device bridged through a pseudo-terminal, a pseudo-terminal: none
        assert!(line_items(&settings(2, "localhost:4532", PttBy::Cat), "localhost:4532", false).is_empty());
        assert!(line_items(&settings(1023, "usb:0403:6001", PttBy::Cat), "/dev/pts/7", true).is_empty());
        let fake = FakeRig::start(Kind::Yaesu5);
        assert!(line_items(&settings(1023, &fake.path, PttBy::Cat), &fake.path, false).is_empty());
        // hardware handshake: no RTS state (Hamlib refuses it), DTR as set
        let mut s = settings(1023, "/dev/ttyUSB0", PttBy::Cat);
        s.conf = items(&[("serial_handshake", "Hardware")]);
        assert_eq!(line_items(&s, "/dev/ttyUSB0", false), items(&[("dtr_state", "OFF")]));
    }

    #[test]
    fn cat_ptt_refused_for_a_model_without_it() {
        if !h::available() {
            return;
        }
        // model 6 (Hamlib's "Armstrong" no-op is not there in every version): find one with no CAT PTT
        let m = h::models().into_iter().find(|m| m.ptt_type == h::PTT_TYPE_NONE && m.port_type == h::PORT_SERIAL)
            .expect("a serial model without CAT PTT");
        let e = RigHandle::open(settings(m.id, "/dev/null", PttBy::Cat), Duration::from_secs(20)).err().unwrap();
        assert!(e.contains("no CAT PTT"), "{e}");
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn ft897_mode_is_read_back_and_sent_again() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        fake.radio.lock().unwrap().mode = 0x0c; // PKT: Hamlib's PKTFM
        let mut s = settings(1023, &fake.path, PttBy::Cat);
        s.set_mode = true;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let mode_cmds = |rx: &[u8]| rx.chunks(5).filter(|c| c.len() == 5 && c[4] == 0x07).count();
        // the radio acknowledges the first command but does not take it: sent again, and taken
        fake.radio.lock().unwrap().ignore_modes = 1;
        fake.clear();
        rig.set_mode("PKTUSB", 0).unwrap();
        assert_eq!(fake.radio.lock().unwrap().mode, 0x0a, "DIG");
        assert_eq!(mode_cmds(&fake.rx()), 2, "{:02x?}", fake.rx());
        assert_eq!(rig.state().mode, "PKTUSB");
        assert_eq!(rig.state().mode_error, "");
        // the radio never takes it: an error naming both modes, and the state shows the
        // radio's; a read straight after asks the radio, not Hamlib's cache of the set
        {
            let mut r = fake.radio.lock().unwrap();
            r.mode = 0x0c;
            r.ignore_modes = u32::MAX;
        }
        let e = rig.set_mode("PKTUSB", 0).unwrap_err();
        assert!(e.contains("PKTUSB") && e.contains("still reads PKTFM"), "{e}");
        assert_eq!(rig.state().mode, "PKTFM");
        assert_eq!(rig.state().mode_error, "PKTUSB asked, the radio reads PKTFM");
        let (_, m, _) = rig.read().unwrap();
        assert_eq!(m, "PKTFM");
        // a mode it takes at once: one command, the error cleared
        fake.radio.lock().unwrap().ignore_modes = 0;
        fake.clear();
        rig.set_mode("PKTUSB", 0).unwrap();
        assert_eq!(mode_cmds(&fake.rx()), 1);
        assert_eq!(rig.state().mode_error, "");
        // DIG taken, but the radio's DIG MODE menu on RTTY-L: it reads RTTY, the error says why
        fake.radio.lock().unwrap().dig_mode = 0;
        let e = rig.set_mode("PKTUSB", 0).unwrap_err();
        assert!(e.contains("still reads RTTY") && e.contains("DIG MODE"), "{e}");
        assert_eq!(fake.radio.lock().unwrap().mode, 0x0a);
    }

    #[test]
    fn reads_ask_the_radio_right_after_a_set() {
        if !h::available() {
            return;
        }
        // Hamlib's own poll thread is off: its 1 s frontend cache would answer a read just after
        // a set with the value asked for
        let fake = FakeRig::start(Kind::Yaesu5);
        let mut s = settings(1023, &fake.path, PttBy::Cat);
        s.set_freq = true;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        rig.set_freq(14_105_000.0).unwrap();
        fake.radio.lock().unwrap().freq = 7_074_000;
        std::thread::sleep(Duration::from_millis(80));
        let (f, _, _) = rig.read().unwrap();
        assert_eq!(f, 7_074_000.0);
    }

    #[test]
    fn ic9700_freq_and_mode() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        // off by default: nothing set
        let rig = RigHandle::open(s.clone(), Duration::from_secs(20)).unwrap();
        assert!(rig.set_freq(14_105_000.0).unwrap_err().contains("rig.set_freq"));
        assert!(rig.set_mode("PKTUSB", 0).unwrap_err().contains("rig.set_mode"));
        drop(rig);
        s.set_freq = true;
        s.set_mode = true;
        let rig = RigHandle::open(s.clone(), Duration::from_secs(20)).unwrap();
        assert!(rig.state().can_set_freq && rig.state().can_set_mode);
        fake.clear();
        rig.set_freq(144_175_500.0).unwrap();
        assert_eq!(fake.radio.lock().unwrap().freq, 144_175_500);
        assert_eq!(rig.state().freq_hz, 144_175_500.0);
        rig.set_mode("PKTUSB", 0).unwrap();
        let r = fake.radio.lock().unwrap().clone();
        assert!(r.mode == 0x01 && r.data, "USB with the data flag: {r:?}");
        // USB-D1 through the targetable 26 command, or 06 then 1A 06
        let rx = fake.rx();
        assert!(contains(&rx, &[0x26, 0x00, 0x01, 0x01]) || contains(&rx, &[0x1a, 0x06, 0x01]), "{rx:02x?}");
        assert_eq!(rig.state().mode, "PKTUSB");
        assert!(rig.set_freq(5.0).unwrap_err().contains("not a radio frequency"));
        // never while keyed
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        p.set(true).unwrap();
        assert!(rig.set_freq(14_105_000.0).unwrap_err().contains("not while transmitting"));
        assert!(rig.set_mode("FM", 0).unwrap_err().contains("not while transmitting"));
        p.set(false).unwrap();
        // read-only: never set
        drop(p);
        drop(rig);
        s.read_only = true;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        assert!(rig.set_freq(14_105_000.0).unwrap_err().contains("read-only"));
    }

    #[test]
    fn ft897_freq_and_mode_bytes() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let mut s = settings(1023, &fake.path, PttBy::Cat);
        s.set_freq = true;
        s.set_mode = true;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        fake.clear();
        rig.set_freq(14_105_000.0).unwrap();
        // BCD 01 41 05 00, command 01
        assert!(contains(&fake.rx(), &[0x01, 0x41, 0x05, 0x00, 0x01]), "{:02x?}", fake.rx());
        fake.clear();
        rig.set_mode("PKTUSB", 0).unwrap();
        // DIG (0A), command 07
        assert!(contains(&fake.rx(), &[0x0a, 0x00, 0x00, 0x00, 0x07]), "{:02x?}", fake.rx());
        fake.clear();
        rig.set_mode("PKTFM", 0).unwrap();
        assert!(contains(&fake.rx(), &[0x0c, 0x00, 0x00, 0x00, 0x07]), "{:02x?}", fake.rx());
    }

    #[test]
    fn polling_gates_around_ptt_and_links() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.poll = 0.2;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        wait_for("a read", || rig.state().updated > 0.0);
        assert_eq!(rig.state().freq_hz, 144_174_000.0);
        // the dial moved on the radio: the next read shows it
        fake.radio.lock().unwrap().freq = 7_074_000;
        wait_for("the new frequency", || rig.state().freq_hz == 7_074_000.0);
        // VerityRF quiet: reads go on
        rig.set_quiet(true);
        fake.clear();
        wait_for("reads while busy", || !fake.rx().is_empty());
        assert_eq!(rig.state().poll_held, "");
        rig.set_quiet(false);
        // keyed (the client's PTT): no reads
        let silent = |what: &str| {
            std::thread::sleep(Duration::from_millis(400));
            fake.clear();
            std::thread::sleep(Duration::from_millis(700));
            assert!(fake.rx().is_empty(), "read {what}: {:02x?}", fake.rx());
        };
        // keyed (the client's PTT): reads go on, none from just before the release
        rig.set_poll_gates(true, false);
        fake.clear();
        wait_for("reads while keyed", || !fake.rx().is_empty());
        assert_eq!(rig.state().poll_held, "");
        rig.unkey_soon(unix_now() + 0.3);
        silent("with the release near");
        assert_eq!(rig.state().poll_held, "next to a PTT command");
        rig.set_poll_gates(false, false);
        *rig.inner.shared.unkey_due.lock().unwrap() = None;
        // a link: reads while the slowest read is under LINK_READ_MAX
        rig.set_poll_gates(false, true);
        assert!(rig.state().read_max_ms.is_some_and(|m| m < 50.0), "{:?}", rig.state().read_max_ms);
        fake.clear();
        wait_for("reads in a link", || !fake.rx().is_empty());
        // a slow radio in a link with no gap known: no reads
        fake.radio.lock().unwrap().delay_ms = 70;
        rig.set_poll_gates(false, false);
        wait_for("a slow read", || rig.state().read_max_ms.is_some_and(|m| m > 50.0));
        rig.set_poll_gates(false, true);
        silent("in a link with slow reads");
        assert_eq!(rig.state().poll_held, "waiting for a gap in the link");
        // keyed in a link, a slow radio: no reads until the release time is known, then reads
        // until it is near
        rig.set_poll_gates(true, true);
        silent("keyed in a link, release not known");
        assert_eq!(rig.state().poll_held, "while transmitting in a link (release time not known)");
        rig.unkey_soon(unix_now() + 3.0);
        fake.clear();
        wait_for("reads keyed with the release known", || !fake.rx().is_empty());
        rig.set_poll_gates(false, false);
        *rig.inner.shared.unkey_due.lock().unwrap() = None;
        // a key behind a read in flight waits at most that read
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        let read_max = rig.state().read_max_ms.unwrap();
        for k in 0..4u64 {
            std::thread::sleep(Duration::from_millis(1600 + 37 * k));
            let t = Instant::now();
            p.set(true).unwrap();
            let key = t.elapsed().as_secs_f64() * 1e3;
            p.set(false).unwrap();
            assert!(key < read_max + 2.0 * 70.0 + 40.0, "key took {key:.0} ms (slowest read {read_max:.0} ms)");
        }
        // a release announced (as the output does at a burst's start): it waits for no read,
        // taking as long as the release command alone (timed with every read held)
        let release = |p: &mut HamlibPtt| {
            let t = Instant::now();
            p.set(false).unwrap();
            t.elapsed().as_secs_f64() * 1e3
        };
        p.set(true).unwrap();
        rig.set_poll_gates(true, false);
        p.unkey_soon(unix_now());
        std::thread::sleep(Duration::from_millis(500));
        let alone = release(&mut p);
        rig.set_poll_gates(false, false);
        std::thread::sleep(Duration::from_millis(400));
        for k in 0..4u64 {
            p.set(true).unwrap();
            rig.set_poll_gates(true, false);
            let hold = 0.9 + 0.037 * k as f64;
            p.unkey_soon(unix_now() + hold);
            std::thread::sleep(Duration::from_secs_f64(hold));
            let unkey = release(&mut p);
            rig.set_poll_gates(false, false);
            assert!(unkey < alone + 30.0, "release took {unkey:.0} ms, the command alone {alone:.0} ms (a read in flight)");
            std::thread::sleep(Duration::from_millis(400));
        }
        fake.radio.lock().unwrap().delay_ms = 0;
        // after a PTT command: no reads for POLL_AFTER_PTT, then reads again
        p.set(true).unwrap();
        p.set(false).unwrap();
        fake.clear();
        std::thread::sleep(Duration::from_millis(150));
        assert!(fake.rx().is_empty(), "read right after PTT: {:02x?}", fake.rx());
        assert_eq!(rig.state().poll_held, "next to a PTT command");
        wait_for("reads after PTT", || !fake.rx().is_empty());
        // a key due: no read from POLL_BEFORE_KEY before it until it is made
        p.key_soon(unix_now() + 0.3);
        std::thread::sleep(Duration::from_millis(100));
        fake.clear();
        std::thread::sleep(Duration::from_millis(600));
        assert!(fake.rx().is_empty(), "read with a key due: {:02x?}", fake.rx());
        // a radio that stops answering is marked so
        drop(p);
        let fake2 = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake2.path, PttBy::Cat);
        s.poll = 0.2;
        s.conf = vec![];
        let rig2 = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        rig2.call(false, Duration::from_secs(5), |o| {
            o.rig.set_conf("timeout", "100").map_err(|e| e.to_string())?;
            o.rig.set_conf("retry", "0").map_err(|e| e.to_string())
        }).unwrap();
        fake2.set_mute(true);
        wait_for("not answering", || !rig2.state().ok);
        assert!(!rig2.state().error.is_empty());
    }

    /// A key made `ahead` s after it is announced (`key_soon`, as the output does), held
    /// `hold` s with the engine's gate set; returns how long the key command took, ms.
    fn key_burst(rig: &RigHandle, p: &mut HamlibPtt, ahead: f64, hold: f64) -> f64 {
        p.key_soon(unix_now() + ahead);
        std::thread::sleep(Duration::from_secs_f64(ahead));
        let t = Instant::now();
        p.set(true).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        rig.set_poll_gates(true, true);
        std::thread::sleep(Duration::from_secs_f64(hold));
        rig.set_poll_gates(false, true);
        p.set(false).unwrap();
        ms
    }

    /// Hold `secs`, noting the frequency's age every 50 ms; returns the reads made meanwhile
    /// (the read time moving on) and the largest age.
    fn watch_reads(rig: &RigHandle, secs: f64) -> (u32, f64) {
        let (mut reads, mut age) = (0, 0.0f64);
        let mut last = rig.state().updated;
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            let s = rig.state();
            if s.updated != last {
                reads += 1;
                last = s.updated;
            }
            age = age.max(s.age_s.unwrap_or(f64::MAX));
            std::thread::sleep(Duration::from_millis(50));
        }
        (reads, age)
    }

    /// A slow radio (90 ms a command) in a link: reads go out while the other station's frame
    /// leaves room before this station's next key, never hold up a key, and keep the frequency's
    /// age within a few poll intervals.
    #[test]
    fn slow_rig_reads_in_link_gaps() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.poll = 0.3;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        fake.radio.lock().unwrap().delay_ms = 90;
        wait_for("a slow read", || rig.state().read_max_ms.is_some_and(|m| m > 80.0));
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        rig.set_poll_gates(false, true);
        std::thread::sleep(Duration::from_millis(400));
        // the key command alone, nothing read around it
        let alone = (0..3).map(|_| key_burst(&rig, &mut p, 0.3, 0.2)).fold(0.0, f64::max);
        // no gap known: no reads
        let (reads, _) = watch_reads(&rig, 1.0);
        assert_eq!(reads, 0);
        assert_eq!(rig.state().poll_held, "waiting for a gap in the link");
        // the link: the other station's 2 s frame (the hearing knows from its start that this
        // station's reply keys no sooner than its end plus the turnaround, 2.1 s), then this
        // station's 0.8 s burst
        let mut keys = Vec::new();
        let mut worst_age = 0.0f64;
        for k in 0..4 {
            rig.set_gap(Some(2.1));
            let (reads, age) = watch_reads(&rig, 2.0);
            assert!(reads >= 2, "{reads} reads in a 2 s frame");
            if k > 0 {
                worst_age = worst_age.max(age);
            }
            keys.push(key_burst(&rig, &mut p, 0.1, 0.8));
        }
        let worst = keys.iter().copied().fold(0.0, f64::max);
        eprintln!("keys {keys:.0?} ms ({alone:.0} ms alone), frequency at most {worst_age:.2} s old");
        assert!(worst < alone + 30.0, "key took {worst:.0} ms, {alone:.0} ms alone ({keys:?})");
        assert!(worst_age < 2.5, "frequency {worst_age:.1} s old");
        // a gap too short for a read: none
        rig.set_gap(Some(0.2));
        let (reads, _) = watch_reads(&rig, 0.3);
        assert_eq!(reads, 0);
    }

    /// A fast radio in its own sending turn: read in each short gap between its own bursts
    /// (the other station's acknowledgement), the PTT commands never held up.
    #[test]
    fn fast_rig_reads_between_own_bursts() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.poll = 0.3;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        wait_for("a read", || rig.state().updated > 0.0);
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        rig.set_poll_gates(false, true);
        let mut keys = Vec::new();
        for _ in 0..5 {
            keys.push(key_burst(&rig, &mut p, 0.1, 1.0));
            let (reads, _) = watch_reads(&rig, 0.6);
            assert!(reads >= 1, "no read in the 0.6 s between our bursts");
        }
        let worst = keys.iter().copied().fold(0.0, f64::max);
        assert!(worst < 30.0, "key took {worst:.0} ms ({keys:?})");
    }

    /// Hamlib's own rigctl / rigctld for this machine, from the build's cache.
    pub(crate) fn hamlib_tool(name: &str) -> Option<std::path::PathBuf> {
        let cache = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/hamlib");
        for v in std::fs::read_dir(cache).ok()?.flatten() {
            for t in std::fs::read_dir(v.path()).ok()?.flatten() {
                let p = t.path().join("bin").join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }

    #[test]
    fn rigctld_reader_reads_and_never_keys() {
        if !h::available() {
            return;
        }
        let Some(rigctld) = hamlib_tool("rigctld") else { return };
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        /// The daemon, stopped when the test ends, a failed assertion included.
        struct Daemon(std::process::Child);
        impl Drop for Daemon {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let _d = Daemon(std::process::Command::new(rigctld).args(["-m", "1", "-T", "127.0.0.1", "-t", &port.to_string()])
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap());
        let addr = format!("127.0.0.1:{port}");
        wait_for("rigctld", || std::net::TcpStream::connect(&addr).is_ok());
        // the daemon opens its rig after it listens: tried until it answers
        let mut rig = rigctld_reader(&addr, 0.2);
        for _ in 0..20 {
            if rig.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
            rig = rigctld_reader(&addr, 0.2);
        }
        let rig = rig.unwrap();
        wait_for("a read", || rig.state().updated > 0.0);
        let st = rig.state();
        assert!(st.read_only && st.ok && st.freq_hz > 0.0, "{st:?}");
        assert!(rig.set_freq(14e6).is_err());
        assert!(rig.call(true, Duration::from_secs(5), |o| o.ptt(true)).is_err());
        drop(rig);
    }

    #[test]
    fn ic9700_rig_split() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.split = Split { kind: SplitKind::Rig, vfo: h::VFO_B, rx_hz: 145_000_000.0, tx_hz: 145_600_000.0 };
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        fake.clear();
        let t = rig.setup_split().unwrap();
        let r = fake.radio.lock().unwrap().clone();
        assert!(r.split, "split on: {t}");
        assert_eq!((r.freq, r.freq_b), (145_000_000, 145_600_000), "{t}");
        assert!(contains(&fake.rx(), &[0x0f, 0x01]), "{:02x?}", fake.rx());
        let st = rig.state();
        assert_eq!((st.split, st.freq_hz), (Some(true), 145_000_000.0), "{st:?}");
        let t = rig.call(false, Duration::from_secs(20), |o| o.split_test()).unwrap();
        assert!(t.contains("rig split on") && t.contains("145.600.000"), "{t}");
        // keying does not retune: the radio changes over itself
        let mut p = HamlibPtt { rig: rig.clone(), lead: 0.0, tail: 0.0, latency: 0.0 };
        fake.clear();
        p.set(true).unwrap();
        p.set(false).unwrap();
        assert!(!contains(&fake.rx(), &[0x25]) && !contains(&fake.rx(), &[0x05]), "{:02x?}", fake.rx());
    }

    #[test]
    fn ft897_rig_split_emulated() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Yaesu5);
        let mut s = settings(1023, &fake.path, PttBy::Cat);
        s.split = Split { kind: SplitKind::Rig, vfo: h::VFO_B, rx_hz: 0.0, tx_hz: 14_110_000.0 };
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        fake.clear();
        let t = rig.setup_split().unwrap();
        let r = fake.radio.lock().unwrap().clone();
        assert!(r.split, "split on (CAT 02): {t} {:02x?}", fake.rx());
        assert!(contains(&fake.rx(), &[0, 0, 0, 0, 0x02]), "{:02x?}", fake.rx());
    }

    #[test]
    fn vfo_split_retunes_around_each_key() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.split = Split { kind: SplitKind::Vfo, vfo: h::VFO_CURR, rx_hz: 145_000_000.0, tx_hz: 145_600_000.0 };
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        rig.setup_split().unwrap();
        assert_eq!(fake.radio.lock().unwrap().freq, 145_000_000);
        let t = rig.call(false, Duration::from_secs(20), |o| o.split_test()).unwrap();
        assert!(t.contains("retune RX → TX") && t.contains("ms"), "{t}");
        let mut p = HamlibPtt::new(rig.clone(), 0.0, 0.0);
        assert!(rig.state().retune_ms.is_some());
        p.set(true).unwrap();
        let r = fake.radio.lock().unwrap().clone();
        assert!(r.ptt && r.freq == 145_600_000, "keyed on TX: {r:?}");
        p.set(false).unwrap();
        let r = fake.radio.lock().unwrap().clone();
        assert!(!r.ptt && r.freq == 145_000_000, "back on RX: {r:?}");
        // a slow retune skips the transmission
        fake.radio.lock().unwrap().delay_ms = 200;
        let e = p.set(true).unwrap_err().to_string();
        assert!(e.contains("not keyed"), "{e}");
        fake.radio.lock().unwrap().delay_ms = 0;
        let r = fake.radio.lock().unwrap().clone();
        assert!(!r.ptt && r.freq == 145_000_000, "not keyed, still on RX: {r:?}");
        let t = rig.call(false, Duration::from_secs(20), |o| o.split_test()).unwrap();
        assert!(!t.contains("too slow"), "{t}");
        fake.radio.lock().unwrap().delay_ms = 40;
        let t = rig.call(false, Duration::from_secs(20), |o| o.split_test()).unwrap();
        assert!(t.contains("too slow for ARQ"), "{t}");
    }

    #[test]
    fn model_modes_and_ranges() {
        if !h::available() {
            return;
        }
        let ic = model_modes(3081);
        for m in ["PKTUSB", "USB", "PKTFM", "FM"] {
            assert!(ic.iter().any(|x| x == m), "IC-9700 {m}: {ic:?}");
        }
        assert_eq!(suggested_modes(&ic), ("PKTUSB".to_string(), "PKTFM".to_string()));
        let ft = model_modes(1023);
        assert!(ft.iter().any(|x| x == "USB") && ft.iter().any(|x| x == "FM"), "FT-897: {ft:?}");
        let (hf, fm) = suggested_modes(&ft);
        assert!(ft.contains(&hf) && ft.contains(&fm), "{hf} {fm} of {ft:?}");
        assert!(model_modes(999_999).is_empty());
        assert_eq!(suggested_modes(&[]), ("PKTUSB".to_string(), "PKTFM".to_string()));
        assert_eq!(suggested_modes(&["USB".to_string(), "FM".to_string()]), ("USB".to_string(), "FM".to_string()));
        let r = model_tx_ranges(1023);
        let covers = |hz: f64| r.iter().any(|&(a, b)| a <= hz && hz <= b);
        assert!(covers(14_105_000.0) && covers(145_000_000.0) && !covers(1_000_000_000.0), "{r:?}");
        assert!(r.windows(2).all(|w| w[0].1 < w[1].0), "merged and in order: {r:?}");
    }

    #[test]
    fn state_carries_poll_modes_and_age() {
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let mut s = settings(3081, &fake.path, PttBy::Cat);
        s.poll = 0.2;
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let st = rig.state();
        assert_eq!(st.poll, 0.2);
        assert_eq!((st.protocol.as_str(), st.preset_mode.as_str(), st.preset_freq_hz), ("HF", "PKTUSB", 14_105_000.0));
        assert!(st.modes.iter().any(|m| m == "PKTUSB"), "{:?}", st.modes);
        wait_for("a read", || rig.state().updated > 0.0);
        let a = rig.state().age_s.unwrap();
        assert!((0.0..5.0).contains(&a), "{a}");
    }

    #[test]
    fn freq_format() {
        assert_eq!(fmt_freq(14_105_000.0), "14.105.000 MHz");
        assert_eq!(fmt_freq(144_174_500.0), "144.174.500 MHz");
    }
}
