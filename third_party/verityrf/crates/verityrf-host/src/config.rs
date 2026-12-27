//! The TOML configuration file (`verityrf.toml`): station calls, ports, audio devices, PTT and
//! the defaults the host starts with. Every key is optional.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub station: Station,
    pub host: HostPorts,
    pub modem: Modem,
    pub audio: Audio,
    pub ptt: PttConfig,
    pub rig: RigConfig,
    pub log: Log,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Station {
    /// Calls set at start (as a client's MYCALL would; clients usually send their own).
    pub mycalls: Vec<String>,
    /// A CW ID at the end of every link (else only US-format calls).
    pub cw_id: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct HostPorts {
    /// The address the command, data and KISS ports bind to (no password on them).
    pub bind: String,
    /// Command port; the data port is the next one.
    pub cmd_port: u16,
    /// KISS port (0: off).
    pub kiss_port: u16,
    /// The status port (HTTP: the web interface, the apps' WebSocket, `/events`, `/api`; 0:
    /// off).
    pub status_port: u16,
    /// The address the status port binds to. A non-loopback address needs `status_token`;
    /// the engine generates one at start when it is empty (see [`Config::ensure_token`]).
    pub status_bind: String,
    /// The token every status-port request from another machine needs (the interface's files
    /// excepted; this machine's requests need none); "": none (generated at start when
    /// `status_bind` reaches beyond this machine).
    pub status_token: String,
    /// A new client on the command or data port while one is connected: "replace" (the old
    /// one is shut) or "reject" (the new connection is closed at once).
    pub new_client: String,
    /// The command client gone during a session (a call, an incoming connection being
    /// answered, or a link) for `client_gone_wait` s: "disconnect" (the link is ended as by
    /// DISCONNECT, a call or answer as by ABORT) or "keep" (the session goes on).
    pub on_client_gone: String,
    /// How long the command client may be gone during a session before `on_client_gone`
    /// acts, s (0-300); a client connecting within it keeps the session.
    pub client_gone_wait: f64,
}

/// The default address of the command, data and KISS ports: every interface, so a client on
/// another machine reaches the modem ("127.0.0.1": this machine only).
pub const DEFAULT_BIND: &str = "0.0.0.0";

/// The default address of the status port (the web interface): every interface, with a token
/// for requests from other machines.
pub const DEFAULT_STATUS_BIND: &str = "0.0.0.0";

impl Default for HostPorts {
    fn default() -> Self {
        Self { bind: DEFAULT_BIND.into(), cmd_port: 8300, kiss_port: 8100, status_port: 8320,
               status_bind: DEFAULT_STATUS_BIND.into(), status_token: String::new(), new_client: "replace".into(),
               on_client_gone: "disconnect".into(), client_gone_wait: 10.0 }
    }
}

impl HostPorts {
    /// Whether the status port listens beyond this machine without a token (one is then
    /// generated at start).
    pub fn needs_token(&self) -> bool {
        self.status_port != 0 && self.status_token.trim().is_empty()
            && crate::web::resolve(&self.status_bind, self.status_port).is_ok_and(|a| !a.ip().is_loopback())
    }
}

/// A new status-port token: 128 bits from the operating system's random source, as 32 hex
/// digits.
pub fn new_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// What [`Config::ensure_token`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenNote {
    /// A token was generated and written to this config file.
    Saved(std::path::PathBuf),
    /// A token was generated for this run only: the reason it was not saved.
    NotSaved(String),
}

/// Set `host.status_token = token` in the config file at `path` (a missing file is created
/// holding that key only). The other lines, comments included, are kept: an empty
/// `status_token` line in `[host]` is replaced, else the key is added at the start of `[host]`
/// (or a `[host]` table appended); when the result does not read back with the token, the file
/// is written whole from its parsed settings.
pub fn write_token(path: &std::path::Path, token: &str) -> Result<(), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let edited = token_edit(&text, token);
    let reads_back = |t: &str| Config::parse(t).is_ok_and(|c| c.host.status_token == token);
    let out = if reads_back(&edited) {
        edited
    } else {
        let mut c = Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        c.host.status_token = token.to_string();
        c.to_toml()
    };
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, &out).map_err(|e| format!("{}: {e}", path.display()))
}

/// `text` with `status_token = "token"` in its `[host]` table (see [`write_token`]).
fn token_edit(text: &str, token: &str) -> String {
    let line = format!("status_token = \"{token}\"");
    let mut out: Vec<String> = Vec::new();
    let mut in_host = false;
    let mut host_at = None;
    let mut done = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_host = t.split('#').next().unwrap_or("").trim() == "[host]";
            out.push(l.to_string());
            if in_host && host_at.is_none() {
                host_at = Some(out.len());
            }
            continue;
        }
        if in_host && !done && t.split('=').next().is_some_and(|k| k.trim() == "status_token") {
            out.push(line.clone());
            done = true;
            continue;
        }
        out.push(l.to_string());
    }
    if !done {
        match host_at {
            Some(i) => out.insert(i, line),
            None => {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push("[host]".into());
                out.push(line);
            }
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Modem {
    /// "hf" (VARA HF) or "fm" (VARA FM).
    pub mode: String,
    /// HF: 500, 2300 or 2750 until a client's BW command.
    pub bandwidth: u32,
    /// FM: "narrow" or "wide".
    pub fm_bandwidth: String,
    /// FM: the gap from the end of the other station's transmission to this station's reply, s.
    pub fm_turnaround: f64,
    /// FM: digipeat links that name this call as a via ("": no digipeating).
    pub fm_digipeater: String,
    /// FM: the drive level at the start, dB (-30 to 0), until a client's DRIVELEVEL.
    pub fm_drive: i64,
    /// FM: how readily heard sound makes the channel busy: "off", "low", "normal", "high".
    pub fm_busy: String,
    pub compression: String,
    pub listen: bool,
    /// Peak level into the sound device.
    pub amp: f64,
    /// The answer gap on the air, s.
    pub turnaround: f64,
    /// KISS p-persistence.
    pub persistence: f64,
    /// The signal side: `modem` (VerityRF's own) or `stub` (stand-ins that hear nothing).
    pub engine: String,
    /// The weak-link paths: answers and frames under the noise looked for with no energy
    /// onset, and connect requests also while a link is being set up (connect requests to this
    /// station are always looked for by their tones while it waits for calls).
    pub weak_links: bool,
    /// HF: connect attempts per CONNECT (1-255) until a client's RETRIES command; RETRIES 0
    /// returns to this value.
    pub retries: u32,
    /// FM: connect requests per CONNECT (1-255) until a client's RETRIES command; RETRIES 0
    /// returns to this value.
    pub fm_retries: u32,
}

impl Modem {
    /// The protocol's table set (HF and FM) in calendar year `year`:
    /// [`vara_dsp::table_set::TableChoice::Auto`] resolved by the year.
    pub fn table_set_in(&self, year: i32) -> vara_dsp::table_set::TableSet {
        vara_dsp::table_set::TableChoice::Auto.resolve(year)
    }

    /// [`Modem::table_set_in`] the local date's year now.
    pub fn table_set_now(&self) -> vara_dsp::table_set::TableSet {
        use chrono::Datelike;
        self.table_set_in(chrono::Local::now().year())
    }
}

impl Default for Modem {
    fn default() -> Self {
        Self { mode: "hf".into(), bandwidth: 2300, fm_bandwidth: "narrow".into(), fm_turnaround: 0.1, fm_digipeater: String::new(), fm_drive: -5, fm_busy: "normal".into(), compression: "TEXT".into(), listen: false, amp: 0.19,
               turnaround: 0.115, persistence: 0.4, engine: "modem".into(), weak_links: false,
               retries: 15, fm_retries: 2 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Audio {
    /// "pulse" (Linux, precise timing), "cpal" (Windows/macOS/ALSA), "trusdx" (a (tr)uSDX on
    /// its USB serial port: audio both ways and PTT by CAT; needs `ptt.method = "trusdx"`) or
    /// "null" (no device: silence in, output played against the clock; an input or output
    /// named is a file standing in for a device, missing while the file is absent).
    pub backend: String,
    /// Input device / source ("" or "default": the default; PulseAudio monitor: SINK.monitor;
    /// "-": standard input, raw f32 little-endian mono at 48 kHz in real time, with the
    /// backend's output for transmitting).
    pub input: String,
    pub output: String,
    /// The output's monitor, where this station's own audio is measured: "auto" (PulseAudio:
    /// the output sink's own monitor; other backends: not measured), a PulseAudio source
    /// (SINK.monitor), or "" / "off" (not measured).
    pub monitor: String,
    /// The device queue in front of playback, ms.
    pub tlength_ms: u32,
    /// SCHED_FIFO for the writer when permitted.
    pub realtime: bool,
    /// The (tr)uSDX's serial port (/dev/ttyUSB0, COM3, ...; a USB device driven directly:
    /// usb:VVVV:PPPP, the only kind on Android), for `backend = "trusdx"`.
    pub trusdx_port: String,
    /// The (tr)uSDX's own speaker on while it streams receive audio.
    pub trusdx_speaker: bool,
    /// A Digirig found at start: "" (off), "auto" (the only one), its number (1, 2, ...) or its
    /// serial port. Its sound card replaces backend/input/output; its serial port fills
    /// `ptt.serial_port` (ptt.method "serial") or its HID `ptt.cm108_device` ("cm108").
    pub digirig: String,
    /// A Digirig's sound card mixer set at start (the Digirig `digirig` names, or the one whose
    /// sound card is `input` / `output`): output ("Speaker") -20 dB, microphone capture +9 dB,
    /// Auto Gain Control off, microphone monitor muted (Linux: ALSA; Windows: the endpoints'
    /// volumes, no AGC or monitor there). false: the mixer is left as it is.
    pub digirig_levels: bool,
    /// Gain applied to the input in software before the receiver, dB (-20 to +20; 0: the
    /// samples are taken unchanged).
    pub input_gain_db: f64,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            backend: if PULSE_HERE { "pulse" } else { "cpal" }.into(),
            input: String::new(),
            output: String::new(),
            monitor: "auto".into(),
            tlength_ms: 40,
            realtime: true,
            trusdx_port: String::new(),
            trusdx_speaker: false,
            digirig: String::new(),
            digirig_levels: true,
            input_gain_db: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PttConfig {
    /// "host" (the PTT ON/OFF lines only: the client keys the radio), "vox" (nothing keys the
    /// radio: its VOX does; the PTT ON/OFF lines still go to the client), "rigctld", "serial",
    /// "cm108" (a CM108 / CM119 USB sound card's GPIO pin), "trusdx" (the (tr)uSDX's CAT, with
    /// `audio.backend = "trusdx"`), "hamlib" (the radio of `[rig]` through Hamlib, linked in).
    pub method: String,
    pub rigctld: String,
    pub serial_port: String,
    /// "rts" or "dtr".
    pub serial_line: String,
    pub invert: bool,
    /// The CM108 device: "" (the first CM108 / CM119 found), a device path (/dev/hidrawN), or
    /// a USB id "VID:PID" (4 hex digits each).
    pub cm108_device: String,
    /// The CM108 GPIO pin that keys the transmitter, 1-8.
    pub cm108_gpio: u8,
    /// Keyed this long before the audio, s.
    pub lead: f64,
    /// Released this long after it, s.
    pub tail: f64,
    /// The longest key-down, s: a hardware PTT (rigctld, serial, cm108, hamlib) keyed longer
    /// is released. 0: no limit; else 1-120.
    pub max: f64,
    /// method "hamlib": what keys the radio: "cat" (its PTT command), "rts" or "dtr" (that line
    /// of the rig's own port, `rig.port`).
    pub hamlib_ptt: String,
    /// method "hamlib", CAT PTT on rigs whose PTT command picks the audio input (Kenwood TX0 /
    /// TX1): "data" (the rear / data input) or "mic".
    pub hamlib_source: String,
}

/// The radio, controlled through Hamlib (`ptt.method = "hamlib"`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct RigConfig {
    /// Hamlib's model id (0: none): `verityrf --list-rigs` lists them (3081: Icom IC-9700,
    /// 1023: Yaesu FT-897).
    pub model: u32,
    /// The radio's CAT port: a serial port (/dev/serial/by-id/…, /dev/ttyUSB0, COM3), a USB
    /// serial device driven directly (`usb:VVVV:PPPP`, Android), or host:port for network rigs.
    pub port: String,
    /// Serial speed, baud; 0: the model's default (Hamlib's). It must match the radio's CAT
    /// rate menu.
    pub baud: u32,
    /// Icom CI-V address, hex ("0xA2") or decimal; "": the model's default.
    pub civaddr: String,
    /// Further Hamlib settings by name (advanced): "name=value" items separated by commas,
    /// e.g. "filter_fm=2, timeout=500".
    pub conf: String,
    /// The CAT port's DTR and RTS lines: "low" (cleared), "high" (set) or "leave" (as the
    /// operating system leaves them at open; Linux and macOS set both). Set at every open of the
    /// port, so an interface that keys the radio from either line is not keyed by the open.
    /// The line PTT keys by (`ptt.hamlib_ptt` "rts" / "dtr") is driven by PTT; with
    /// `ptt.method = "serial"` the other line of `ptt.serial_port` takes its setting here.
    /// `rts_state` / `dtr_state` in `conf` take their place.
    pub dtr: String,
    pub rts: String,
    /// "full" (frequency and mode may be set when set_freq / set_mode are on) or "read" (never
    /// set: read for display only).
    pub control: String,
    /// Read the frequency and mode this often, s (0: never; 0.2-60): also while keyed, until just
    /// before a known release; not next to a PTT command; in a link only when reads are fast
    /// (`hamlib::LINK_READ_MAX`) or a gap holds them.
    pub poll: f64,
    /// Set the radio's mode at start: `hf_mode` for VARA HF, `fm_mode` for VARA FM.
    pub set_mode: bool,
    /// Hamlib's mode names: PKTUSB (USB-D / DIG / DATA-U), USB, PKTLSB, LSB, PKTFM (FM-D / PKT),
    /// FM, PKTFMN, FMN.
    pub hf_mode: String,
    pub fm_mode: String,
    /// The passband with the mode, Hz; 0: the radio's normal filter for it.
    pub hf_width: i64,
    pub fm_width: i64,
    /// Set the radio's frequency at start: `hf_freq_hz` for VARA HF, `fm_freq_hz` for VARA FM
    /// (0: left as it is).
    pub set_freq: bool,
    pub hf_freq_hz: u64,
    pub fm_freq_hz: u64,
    /// "off", "rig" (the radio's own split, set up at start) or "vfo" (one VFO retuned to the
    /// transmit frequency around each transmission).
    pub split: String,
    /// "auto" (rig: B; vfo: the VFO in use), "A" or "B": the transmit VFO (rig) or the VFO
    /// retuned (vfo).
    pub split_vfo: String,
    /// Split's receive and transmit frequencies, Hz (rx 0: the radio's as it is, rig split only;
    /// tx 0: rx + tx_offset_hz).
    pub rx_freq_hz: u64,
    pub tx_freq_hz: u64,
    pub tx_offset_hz: i64,
    /// Hz added to every frequency set on the radio (VerityRF's own and its rigctld clients')
    /// and taken off every frequency read from it, so the frequencies shown and asked for are
    /// the true ones (-100000 to 100000; 0: none). A radio that is 60 Hz high takes -60.
    pub freq_offset_hz: i64,
    /// Share the radio with other programs: a rigctld-compatible server while VerityRF owns
    /// it (ptt.method "hamlib"); never with ptt.method "rigctld".
    pub serve: bool,
    /// Where that server listens: "0.0.0.0:4532" (every interface, rigctld's port; no
    /// password, as rigctld) or "127.0.0.1:4532" (this machine only).
    pub serve_bind: String,
}

impl Default for RigConfig {
    fn default() -> Self {
        Self { model: 0, port: String::new(), baud: 0, civaddr: String::new(), conf: String::new(),
               dtr: "low".into(), rts: "low".into(), control: "full".into(), poll: 1.0, set_mode: false, hf_mode: "PKTUSB".into(),
               fm_mode: "PKTFM".into(), hf_width: 0, fm_width: 0, set_freq: false, hf_freq_hz: 0,
               fm_freq_hz: 0, split: "off".into(), split_vfo: "auto".into(), rx_freq_hz: 0, tx_freq_hz: 0,
               tx_offset_hz: 0, freq_offset_hz: 0, serve: true, serve_bind: "0.0.0.0:4532".into() }
    }
}

impl Config {
    /// How `[rig]` and the Hamlib PTT settings reach and key the radio.
    pub fn rig_settings(&self) -> verityrf_audio::hamlib::RigSettings {
        use verityrf_audio::hamlib::{LineState, PttBy, RigSettings};
        RigSettings {
            model: self.rig.model,
            port: self.rig.port.trim().to_string(),
            baud: self.rig.baud,
            civaddr: self.rig.civaddr.trim().to_string(),
            conf: parse_rig_conf(&self.rig.conf).unwrap_or_default(),
            ptt: PttBy::parse(&self.ptt.hamlib_ptt).unwrap_or(PttBy::Cat),
            rts: LineState::parse(&self.rig.rts).unwrap_or_default(),
            dtr: LineState::parse(&self.rig.dtr).unwrap_or_default(),
            ptt_data: self.ptt.hamlib_source != "mic",
            poll: self.rig.poll,
            read_only: self.rig.control == "read",
            set_freq: self.rig.set_freq && self.rig.control == "full",
            set_mode: self.rig.set_mode && self.rig.control == "full",
            keys: true,
            presets: verityrf_audio::hamlib::Presets {
                hf_mode: self.rig.hf_mode.clone(),
                fm_mode: self.rig.fm_mode.clone(),
                hf_width: self.rig.hf_width,
                fm_width: self.rig.fm_width,
                hf_freq_hz: self.rig.hf_freq_hz as f64,
                fm_freq_hz: self.rig.fm_freq_hz as f64,
                fm: self.modem.mode == "fm",
            },
            split: self.rig_split(),
            freq_offset_hz: self.rig.freq_offset_hz as f64,
        }
    }

    /// `ptt.method = "serial"`: the level of the line of `ptt.serial_port` that does not key
    /// (`rig.dtr` when RTS keys, `rig.rts` when DTR keys; None: left as it is).
    pub fn serial_other_line(&self) -> Option<bool> {
        use verityrf_audio::hamlib::LineState;
        let other = if self.ptt.serial_line == "dtr" { &self.rig.rts } else { &self.rig.dtr };
        LineState::parse(other).unwrap_or_default().level()
    }

    /// Split as `[rig]` asks (kind Off when off or read-only).
    pub fn rig_split(&self) -> verityrf_audio::hamlib::Split {
        use verityrf_audio::hamlib::{Split, SplitKind};
        use verityrf_audio::hamlib_sys as h;
        let r = &self.rig;
        let kind = match (r.split.as_str(), r.control.as_str()) {
            ("rig", "full") => SplitKind::Rig,
            ("vfo", "full") => SplitKind::Vfo,
            _ => SplitKind::Off,
        };
        let vfo = match (r.split_vfo.as_str(), kind) {
            ("A", _) => h::VFO_A,
            ("B", _) => h::VFO_B,
            (_, SplitKind::Rig) => h::VFO_B,
            _ => h::VFO_CURR,
        };
        let tx = if r.tx_freq_hz > 0 { r.tx_freq_hz as f64 } else { r.rx_freq_hz as f64 + r.tx_offset_hz as f64 };
        Split { kind, vfo, rx_hz: r.rx_freq_hz as f64, tx_hz: tx }
    }

    /// What the engine sets on the radio at start (HF or FM by `modem.mode`): the mode and
    /// passband, and the frequency (Hz); None where it is off.
    pub fn rig_start(&self) -> (Option<(String, i64)>, Option<f64>) {
        let fm = self.modem.mode == "fm";
        let r = &self.rig;
        if r.control != "full" {
            return (None, None);
        }
        let mode = r.set_mode.then(|| if fm { (r.fm_mode.clone(), r.fm_width) } else { (r.hf_mode.clone(), r.hf_width) });
        let f = if fm { r.fm_freq_hz } else { r.hf_freq_hz };
        (mode, (r.set_freq && f > 0).then_some(f as f64))
    }
}

/// The largest `rig.freq_offset_hz` either way, Hz.
pub const FREQ_OFFSET_MAX: i64 = 100_000;

/// The serial speeds `rig.baud` takes (besides 0, the model's default).
pub const RIG_BAUDS: &[u32] = &[300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800];

/// `rig.conf`'s items: (name, value) pairs; an error names an item without a name or `=`.
pub fn parse_rig_conf(s: &str) -> Result<Vec<(String, String)>, String> {
    s.split([',', ';', '\n']).map(str::trim).filter(|i| !i.is_empty()).map(|i| match i.split_once('=') {
        Some((k, v)) if !k.trim().is_empty() && !k.trim().contains(char::is_whitespace) => {
            Ok((k.trim().to_string(), v.trim().to_string()))
        }
        _ => Err(format!("rig.conf: {i:?} is not name=value")),
    }).collect()
}

/// A CI-V address: hex with 0x, else decimal; 0x00-0xFF.
pub fn parse_civaddr(s: &str) -> Option<u8> {
    let s = s.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u8::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

impl Default for PttConfig {
    fn default() -> Self {
        Self { method: "host".into(), rigctld: "127.0.0.1:4532".into(), serial_port: String::new(),
               serial_line: "rts".into(), invert: false, cm108_device: String::new(),
               cm108_gpio: verityrf_audio::cm108::DEFAULT_GPIO, lead: 0.05, tail: 0.02, max: 30.0,
               hamlib_ptt: "cat".into(), hamlib_source: "data".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Log {
    /// The log files' folder by default: host.log and verityrf.log ("" : no host.log, the
    /// activity log beside the config file).
    pub dir: String,
    /// off, error, warn, info, debug, trace ("off": no log lines and no log files).
    pub level: String,
    /// The host log file: "auto" (host.log in `dir` when set, else none), "" / "off" (none),
    /// or a path.
    pub host_file: String,
    /// The activity log file: "auto" (verityrf.log in `dir` when set, else beside the config
    /// file in use), "" / "off" (none), or a path.
    pub activity_file: String,
    /// Each log file (and standard error when it is a file) is rotated at this many MB (0: no
    /// cap).
    pub max_mb: u64,
    /// Rotated log files kept (NAME.1 ... NAME.keep).
    pub keep: u32,
    /// Record received and transmitted audio and PTT: "" (off), "auto" (`dir`/recordings when
    /// `dir` is set, else the user's data folder's verityrf/recordings; Android: the app's
    /// storage), a folder, or a file name ending .flac / .wav (its folder, its stem as the
    /// file names' start, its format).
    pub record: String,
    /// "session" (one file per link, with 10 s before it and 2 s after) or "run" (one file
    /// for the whole run, rotated).
    pub record_mode: String,
    /// "flac" or "wav" (a `record` file name's extension wins).
    pub record_format: String,
    /// The recording's sample rate: 12000 or 48000 Hz.
    pub record_rate: u32,
    /// Recordings in the folder are kept under this many MB: a file is rotated at a quarter of
    /// it and the oldest recordings are removed (0: no limit).
    pub record_max_mb: u64,
    /// Recordings older than this many days are removed (0: kept).
    pub record_max_days: u32,
    /// Recording stops (with an activity warning) when the disk has less than this many MB
    /// free.
    pub record_min_free_mb: u64,
}

impl Default for Log {
    fn default() -> Self {
        Self { dir: String::new(), level: "info".into(), host_file: "auto".into(), activity_file: "auto".into(),
               max_mb: verityrf_log::file::MAX_MB, keep: verityrf_log::file::KEEP, record: String::new(),
               record_mode: "session".into(), record_format: "flac".into(), record_rate: 12000,
               record_max_mb: 1000, record_max_days: 0, record_min_free_mb: 500 }
    }
}

impl Log {
    /// The activity log's file for a run whose config file is `config` (None: none read).
    /// None with `level` "off".
    pub fn activity_path(&self, config: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        use std::path::PathBuf;
        if self.off() {
            return None;
        }
        match self.activity_file.as_str() {
            "" | "off" => None,
            "auto" if !self.dir.is_empty() => Some(PathBuf::from(&self.dir).join("verityrf.log")),
            "auto" => config.and_then(|c| c.parent()).map(|d| d.join("verityrf.log")),
            p => Some(PathBuf::from(p)),
        }
    }

    /// The host log's file (None: none; always with `level` "off").
    pub fn host_path(&self) -> Option<std::path::PathBuf> {
        use std::path::PathBuf;
        if self.off() {
            return None;
        }
        match self.host_file.as_str() {
            "" | "off" => None,
            "auto" if !self.dir.is_empty() => Some(PathBuf::from(&self.dir).join("host.log")),
            "auto" => None,
            p => Some(PathBuf::from(p)),
        }
    }

    /// `level` is "off": no log lines, no log files.
    pub fn off(&self) -> bool {
        self.level.trim().eq_ignore_ascii_case("off")
    }

    /// The log level (an unknown name: info).
    pub fn level_filter(&self) -> log::LevelFilter {
        verityrf_log::parse_level(&self.level).unwrap_or(log::LevelFilter::Info)
    }

    /// Each log file's size cap.
    pub fn cap(&self) -> verityrf_log::Cap {
        verityrf_log::Cap::mb(self.max_mb, self.keep)
    }
}

impl Default for Config {
    fn default() -> Self {
        Self { station: Station::default(), host: HostPorts::default(), modem: Modem::default(),
               audio: Audio::default(), ptt: PttConfig::default(), rig: RigConfig::default(),
               log: Log::default() }
    }
}

/// PulseAudio is a backend on this platform (Linux; not Android).
pub const PULSE_HERE: bool = cfg!(all(target_os = "linux", not(target_os = "android")));

/// Something found reading a config: a key this version does not know (a warning; the key is
/// ignored) or a known key whose value cannot be used (an error; the key takes its default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    /// The key, `section.key` (an unknown top-level key or section: its name).
    pub key: String,
    /// true: an error (the key is at its default); false: a warning (the key is ignored).
    pub error: bool,
    /// One line naming the key and, read from a file, the file.
    pub text: String,
}

impl Note {
    /// The note with `source` (a file) ahead of its text.
    pub fn from(mut self, source: &str) -> Note {
        if !source.is_empty() {
            self.text = format!("{source}: {}", self.text);
        }
        self
    }

    /// Logged as a warning or an error.
    pub fn log(&self) {
        if self.error {
            log::error!("{}", self.text);
        } else {
            log::warn!("{}", self.text);
        }
    }
}

/// A config read leniently (see [`Config::read`]).
#[derive(Debug, Clone, Default)]
pub struct Read {
    pub config: Config,
    pub notes: Vec<Note>,
    /// The known keys taken, `section.key`.
    pub keys: Vec<String>,
    /// The keys this version does not know, with their values, nested as given.
    pub unknown: toml::Table,
}

impl Read {
    /// The first error, if any.
    pub fn first_error(&self) -> Option<&Note> {
        self.notes.iter().find(|n| n.error)
    }
}

/// A TOML value in one line.
fn shown(v: &toml::Value) -> String {
    v.to_string()
}

fn unknown_note(key: String) -> Note {
    Note { text: format!("unknown key {key} ignored (not a setting of this version)"), key, error: false }
}

impl Config {
    /// TOML `text` parsed: a key this version does not know is ignored; a known key with a
    /// value of the wrong type, or one [`Config::check`] refuses, is an error.
    pub fn parse(text: &str) -> Result<Self, String> {
        let r = Self::read(text)?;
        if let Some(n) = r.first_error() {
            return Err(n.text.clone());
        }
        r.config.check()?;
        Ok(r.config)
    }

    /// The config file at `path`, as [`Config::parse`].
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&t).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// TOML `text` read leniently: a key or section this version does not know is left out
    /// with a warning; a known key whose value has the wrong type takes its default with an
    /// error. Values are not checked (see [`Config::check`], [`Config::repair`]). Err: the
    /// text is not TOML.
    pub fn read(text: &str) -> Result<Read, String> {
        let t: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self::read_table(t))
    }

    /// The config file at `path` read as [`Config::read`], every note naming the file.
    pub fn read_file(path: &std::path::Path) -> Result<Read, String> {
        let at = path.display().to_string();
        let t = std::fs::read_to_string(path).map_err(|e| format!("{at}: {e}"))?;
        let mut r = Self::read(&t).map_err(|e| format!("{at}: {e}"))?;
        r.notes = r.notes.into_iter().map(|n| n.from(&at)).collect();
        Ok(r)
    }

    /// A config given as JSON (the status API, the apps) read as [`Config::read`].
    pub fn read_json(v: &serde_json::Value) -> Result<Read, String> {
        let t = toml::Table::try_from(v).map_err(|e| e.to_string())?;
        Ok(Self::read_table(t))
    }

    /// [`Config::read`] of a parsed table.
    pub fn read_table(t: toml::Table) -> Read {
        let known = toml::Table::try_from(Config::default()).unwrap_or_default();
        let mut r = Read::default();
        let mut take = toml::Table::new();
        for (sec, v) in t {
            let Some(kv) = known.get(&sec).and_then(|v| v.as_table()) else {
                match v.as_table() {
                    Some(st) if !st.is_empty() => {
                        r.notes.extend(st.keys().map(|k| unknown_note(format!("{sec}.{k}"))))
                    }
                    _ => r.notes.push(unknown_note(sec.clone())),
                }
                r.unknown.insert(sec, v);
                continue;
            };
            let toml::Value::Table(st) = v else {
                r.notes.push(Note { key: sec.clone(), error: true,
                                    text: format!("{sec} = {}: not a section; [{sec}] takes its defaults", shown(&v)) });
                continue;
            };
            for (k, v) in st {
                let key = format!("{sec}.{k}");
                if !kv.contains_key(&k) {
                    r.notes.push(unknown_note(key));
                    if let Some(u) = r.unknown.entry(sec.clone())
                        .or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut() {
                        u.insert(k, v);
                    }
                    continue;
                }
                let one = toml::Table::from_iter([(k.clone(), v.clone())]);
                let one = toml::Table::from_iter([(sec.clone(), toml::Value::Table(one))]);
                if let Err(e) = Config::deserialize(toml::Value::Table(one)) {
                    let d = default_value(&key).map(|d| shown(&d)).unwrap_or_default();
                    r.notes.push(Note { text: format!("{key} = {}: {}; {key} is {d} (its default)", shown(&v), e.message().trim()),
                                        key, error: true });
                    continue;
                }
                if let Some(t) = take.entry(sec.clone())
                    .or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut() {
                    t.insert(k, v);
                }
                r.keys.push(key);
            }
        }
        match Config::deserialize(toml::Value::Table(take)) {
            Ok(mut c) => {
                if c.audio.backend == "pulse" && !PULSE_HERE {
                    c.audio.backend = "cpal".into();
                    r.notes.push(Note { key: "audio.backend".into(), error: false,
                                        text: "audio.backend = \"pulse\": PulseAudio is Linux only; cpal is used".into() });
                }
                r.config = c
            }
            Err(e) => {
                r.notes.push(Note { key: String::new(), error: true,
                                    text: format!("{}; every key at its default", e.message().trim()) });
                r.keys.clear();
            }
        }
        r
    }

    /// Set keys back to their defaults until [`Config::check`] passes, one note (an error) per
    /// key set back. Only `keys` (`section.key`) are set back: first one the check's error
    /// names whose default clears or changes that error, else any one whose default clears it.
    /// Err: the check's error when no key of `keys` clears it.
    pub fn repair(&mut self, keys: &[String]) -> Result<Vec<Note>, String> {
        let mut notes = Vec::new();
        let mut left: Vec<String> = keys.to_vec();
        left.sort();
        left.dedup();
        while let Err(e) = self.check() {
            let mut named: Vec<(usize, &String)> = left.iter().filter_map(|k| names(&e, k).map(|i| (i, k))).collect();
            named.sort();
            let pick = named.iter()
                .find_map(|(_, k)| with_default(self, k)
                    .filter(|c| c.check().err().as_deref() != Some(e.as_str()))
                    .map(|c| ((*k).clone(), c)))
                .or_else(|| left.iter().find_map(|k| with_default(self, k)
                    .filter(|c| c.check().is_ok()).map(|c| (k.clone(), c))));
            let Some((k, c)) = pick else { return Err(e) };
            let d = default_value(&k).map(|v| shown(&v)).unwrap_or_default();
            notes.push(Note { text: format!("{e}; {k} is {d} (its default)"), key: k.clone(), error: true });
            left.retain(|x| *x != k);
            *self = c;
        }
        Ok(notes)
    }

    /// The config file used when none is named: `verityrf/verityrf.toml` in
    /// `$XDG_CONFIG_HOME` (else `~/.config`) on Linux and other Unix, `%APPDATA%` on Windows,
    /// `~/Library/Application Support` on macOS.
    pub fn default_path() -> Option<std::path::PathBuf> {
        use std::path::PathBuf;
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = if cfg!(windows) {
            var("APPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|h| h.join("Library/Application Support"))
        } else {
            var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
        };
        dir.map(|d| d.join("verityrf").join("verityrf.toml"))
    }

    /// When the status port listens beyond this machine without a token: generate one, write
    /// it to the config file at `path` (None: kept for this run) and say which. None: nothing
    /// to do.
    pub fn ensure_token(&mut self, path: Option<&std::path::Path>) -> Option<TokenNote> {
        if !self.host.needs_token() {
            return None;
        }
        let t = new_token();
        let note = match path {
            Some(p) => match write_token(p, &t) {
                Ok(()) => TokenNote::Saved(p.to_path_buf()),
                Err(e) => TokenNote::NotSaved(e),
            },
            None => TokenNote::NotSaved("no config file".into()),
        };
        self.host.status_token = t;
        Some(note)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    pub fn check(&self) -> Result<(), String> {
        if crate::hub::NewClient::parse(&self.host.new_client).is_none() {
            return Err(format!("host.new_client {:?} (replace, reject)", self.host.new_client));
        }
        if crate::client_gone::OnClientGone::parse(&self.host.on_client_gone).is_none() {
            return Err(format!("host.on_client_gone {:?} (disconnect, keep)", self.host.on_client_gone));
        }
        if !(0.0..=crate::client_gone::MAX_WAIT).contains(&self.host.client_gone_wait) {
            return Err(format!("host.client_gone_wait {} (0-300 s)", self.host.client_gone_wait));
        }
        if self.host.status_port != 0 {
            crate::web::resolve(&self.host.status_bind, self.host.status_port)
                .map_err(|e| format!("host.status_bind: {e}"))?;
        }
        if ![500, 2300, 2750].contains(&self.modem.bandwidth) {
            return Err(format!("modem.bandwidth {} (500, 2300 or 2750)", self.modem.bandwidth));
        }
        if !["OFF", "TEXT", "FILES"].contains(&self.modem.compression.as_str()) {
            return Err(format!("modem.compression {:?} (OFF, TEXT, FILES)", self.modem.compression));
        }
        if !["modem", "stub"].contains(&self.modem.engine.as_str()) {
            return Err(format!("modem.engine {:?} (modem, stub)", self.modem.engine));
        }
        if !(1..=255).contains(&self.modem.retries) {
            return Err(format!("modem.retries {} (1-255)", self.modem.retries));
        }
        if !(1..=255).contains(&self.modem.fm_retries) {
            return Err(format!("modem.fm_retries {} (1-255)", self.modem.fm_retries));
        }
        if !["hf", "fm"].contains(&self.modem.mode.as_str()) {
            return Err(format!("modem.mode {:?} (hf, fm)", self.modem.mode));
        }
        if !["narrow", "wide"].contains(&self.modem.fm_bandwidth.as_str()) {
            return Err(format!("modem.fm_bandwidth {:?} (narrow, wide)", self.modem.fm_bandwidth));
        }
        if !self.modem.fm_digipeater.is_empty() && !crate::protocol::valid_call(&self.modem.fm_digipeater.to_uppercase()) {
            return Err(format!("modem.fm_digipeater: {:?} is not a valid call", self.modem.fm_digipeater));
        }
        if !(-30..=0).contains(&self.modem.fm_drive) {
            return Err(format!("modem.fm_drive {} (-30 to 0 dB)", self.modem.fm_drive));
        }
        if verityrf_fm::rx::sense::Sensitivity::parse(&self.modem.fm_busy).is_none() {
            return Err(format!("modem.fm_busy {:?} (off, low, normal, high)", self.modem.fm_busy));
        }
        if !(0.0..=2.0).contains(&self.modem.fm_turnaround) {
            return Err(format!("modem.fm_turnaround {} (0-2 s)", self.modem.fm_turnaround));
        }
        if !["pulse", "cpal", "trusdx", "null"].contains(&self.audio.backend.as_str()) {
            return Err(format!("audio.backend {:?} (pulse, cpal, trusdx, null)", self.audio.backend));
        }
        if !["host", "vox", "rigctld", "serial", "cm108", "trusdx", "hamlib"].contains(&self.ptt.method.as_str()) {
            return Err(format!("ptt.method {:?} (host, vox, rigctld, serial, cm108, trusdx, hamlib)", self.ptt.method));
        }
        self.check_rig()?;
        if !(verityrf_audio::input::GAIN_MIN_DB..=verityrf_audio::input::GAIN_MAX_DB).contains(&self.audio.input_gain_db) {
            return Err(format!("audio.input_gain_db {} (-20 to 20 dB)", self.audio.input_gain_db));
        }
        self.check_trusdx()?;
        verityrf_log::parse_level(&self.log.level).map_err(|e| format!("log.level: {e}"))?;
        if self.log.keep > 100 {
            return Err(format!("log.keep {} (0-100)", self.log.keep));
        }
        if !["session", "run"].contains(&self.log.record_mode.as_str()) {
            return Err(format!("log.record_mode {:?} (session, run)", self.log.record_mode));
        }
        if !["flac", "wav"].contains(&self.log.record_format.as_str()) {
            return Err(format!("log.record_format {:?} (flac, wav)", self.log.record_format));
        }
        if ![12000, 48000].contains(&self.log.record_rate) {
            return Err(format!("log.record_rate {} (12000, 48000)", self.log.record_rate));
        }
        verityrf_audio::cm108::DeviceSpec::parse(&self.ptt.cm108_device)
            .map_err(|e| format!("ptt.cm108_device {e}"))?;
        verityrf_audio::cm108::check_gpio(self.ptt.cm108_gpio).map_err(|e| format!("ptt.cm108_gpio: {e}"))?;
        for (k, v) in [("lead", self.ptt.lead), ("tail", self.ptt.tail)] {
            if !(0.0..=2.0).contains(&v) {
                return Err(format!("ptt.{k} {v} (0-2 s)"));
            }
        }
        if !(self.ptt.max == 0.0 || (1.0..=120.0).contains(&self.ptt.max)) {
            return Err(format!("ptt.max {} (0 = no limit, or 1-120 s)", self.ptt.max));
        }
        if !["rts", "dtr"].contains(&self.ptt.serial_line.as_str()) {
            return Err(format!("ptt.serial_line {:?} (rts, dtr)", self.ptt.serial_line));
        }
        for c in &self.station.mycalls {
            if !crate::protocol::valid_call(&c.to_uppercase()) {
                return Err(format!("station.mycalls: {c:?} is not a valid call"));
            }
        }
        Ok(())
    }

    /// `[rig]` and the Hamlib PTT settings; the rig itself only when `ptt.method = "hamlib"`.
    fn check_rig(&self) -> Result<(), String> {
        if !["cat", "rts", "dtr"].contains(&self.ptt.hamlib_ptt.as_str()) {
            return Err(format!("ptt.hamlib_ptt {:?} (cat, rts, dtr)", self.ptt.hamlib_ptt));
        }
        if !["data", "mic"].contains(&self.ptt.hamlib_source.as_str()) {
            return Err(format!("ptt.hamlib_source {:?} (data, mic)", self.ptt.hamlib_source));
        }
        let r = &self.rig;
        if r.baud != 0 && !RIG_BAUDS.contains(&r.baud) {
            return Err(format!("rig.baud {} (0 = the model's default, or one of {RIG_BAUDS:?})", r.baud));
        }
        if !r.civaddr.trim().is_empty() && parse_civaddr(&r.civaddr).is_none() {
            return Err(format!("rig.civaddr {:?}: a CI-V address, 0x00-0xFF (\"0xA2\") or 0-255", r.civaddr));
        }
        if r.freq_offset_hz.abs() > FREQ_OFFSET_MAX {
            return Err(format!("rig.freq_offset_hz {} (-{FREQ_OFFSET_MAX} to {FREQ_OFFSET_MAX} Hz)", r.freq_offset_hz));
        }
        let conf = parse_rig_conf(&r.conf)?;
        for (k, v) in [("rig.dtr", &r.dtr), ("rig.rts", &r.rts)] {
            if verityrf_audio::hamlib::LineState::parse(v).is_none() {
                return Err(format!("{k} {v:?} (low, high, leave)"));
            }
        }
        if self.ptt.method == "hamlib" {
            for (line, key) in [("rts", "rts_state"), ("dtr", "dtr_state")] {
                if self.ptt.hamlib_ptt == line && conf.iter().any(|(k, v)| k == key && v != "Unset") {
                    return Err(format!("rig.conf {key}: the {} line keys PTT (ptt.hamlib_ptt); take {key} out",
                                       line.to_uppercase()));
                }
            }
        }
        if !["full", "read"].contains(&r.control.as_str()) {
            return Err(format!("rig.control {:?} (full, read)", r.control));
        }
        if !(r.poll == 0.0 || (0.2..=60.0).contains(&r.poll)) {
            return Err(format!("rig.poll {} (0 = never, or 0.2-60 s)", r.poll));
        }
        for (k, m) in [("hf_mode", &r.hf_mode), ("fm_mode", &r.fm_mode)] {
            if !verityrf_audio::hamlib::MODES.contains(&m.as_str()) {
                return Err(format!("rig.{k} {m:?} ({})", verityrf_audio::hamlib::MODES.join(", ")));
            }
        }
        for (k, w) in [("hf_width", r.hf_width), ("fm_width", r.fm_width)] {
            if !(0..=50_000).contains(&w) {
                return Err(format!("rig.{k} {w} (0 = the radio's normal filter, or Hz up to 50000)"));
            }
        }
        for (k, f) in [("hf_freq_hz", r.hf_freq_hz), ("fm_freq_hz", r.fm_freq_hz)] {
            if f != 0 {
                verityrf_audio::hamlib::check_freq(f as f64).map_err(|e| format!("rig.{k}: {e}"))?;
            }
        }
        if r.control == "read" && (r.set_mode || r.set_freq || r.split != "off") {
            return Err("rig.control \"read\" never sets the radio: turn rig.set_mode, rig.set_freq and rig.split off".into());
        }
        if r.serve_bind.trim().rsplit_once(':').is_none_or(|(h, p)| h.is_empty() || p.parse::<u16>().is_err()) {
            return Err(format!("rig.serve_bind {:?}: ADDRESS:PORT (0.0.0.0:4532)", r.serve_bind));
        }
        if !["off", "rig", "vfo"].contains(&r.split.as_str()) {
            return Err(format!("rig.split {:?} (off, rig, vfo)", r.split));
        }
        if !["auto", "A", "B"].contains(&r.split_vfo.as_str()) {
            return Err(format!("rig.split_vfo {:?} (auto, A, B)", r.split_vfo));
        }
        if r.split != "off" {
            let sp = self.rig_split();
            if r.split == "vfo" && r.rx_freq_hz == 0 {
                return Err("rig.split \"vfo\" needs rig.rx_freq_hz (the frequency returned to after each transmission)".into());
            }
            if r.rx_freq_hz != 0 {
                verityrf_audio::hamlib::check_freq(r.rx_freq_hz as f64).map_err(|e| format!("rig.rx_freq_hz: {e}"))?;
            }
            if r.tx_freq_hz == 0 && r.tx_offset_hz == 0 {
                return Err("rig.split needs rig.tx_freq_hz (or rig.tx_offset_hz)".into());
            }
            if r.tx_freq_hz == 0 && r.rx_freq_hz == 0 {
                return Err("rig.tx_offset_hz needs rig.rx_freq_hz".into());
            }
            verityrf_audio::hamlib::check_freq(sp.tx_hz).map_err(|e| format!("rig split transmit frequency: {e}"))?;
        }
        if self.ptt.method != "hamlib" {
            return Ok(());
        }
        if r.model == 0 {
            return Err("ptt.method \"hamlib\" needs the radio's model: rig.model (verityrf --list-rigs)".into());
        }
        let h = verityrf_audio::hamlib_sys::model(r.model);
        if verityrf_audio::hamlib_sys::available() && h.is_none() {
            return Err(format!("rig.model {}: Hamlib has no such model (verityrf --list-rigs)", r.model));
        }
        let networked = h.as_ref().is_some_and(|m| {
            [verityrf_audio::hamlib_sys::PORT_NETWORK, verityrf_audio::hamlib_sys::PORT_UDP_NETWORK,
             verityrf_audio::hamlib_sys::PORT_NONE].contains(&m.port_type)
        });
        if r.port.trim().is_empty() && !networked {
            return Err("ptt.method \"hamlib\" needs the radio's CAT port: rig.port (e.g. /dev/ttyUSB0, COM3, usb:10c4:ea60)".into());
        }
        if self.audio.backend == "trusdx" {
            return Err("audio.backend \"trusdx\" keys the radio over its own CAT: ptt.method must be \"trusdx\"".into());
        }
        if self.ptt.hamlib_ptt == "cat" {
            if let Some(m) = &h {
                if m.cat_ptt() == Some(false) {
                    return Err(format!("rig.model {} ({} {}): Hamlib has no CAT PTT for it; ptt.hamlib_ptt \"rts\" or \"dtr\"",
                                       r.model, m.mfg, m.name));
                }
            }
        }
        Ok(())
    }

    /// The (tr)uSDX keys over the same port its audio streams on: `audio.backend = "trusdx"`
    /// and `ptt.method = "trusdx"` go together. It receives at 7825 S/s (audio to 3.9 kHz),
    /// too narrow for VARA FM wide (to 5.7 kHz).
    fn check_trusdx(&self) -> Result<(), String> {
        let (b, m) = (self.audio.backend == "trusdx", self.ptt.method == "trusdx");
        if b && !m {
            return Err(format!("audio.backend \"trusdx\" keys the radio over its CAT: ptt.method must be \"trusdx\" (not {:?})", self.ptt.method));
        }
        if m && !b {
            return Err(format!("ptt.method \"trusdx\" needs audio.backend = \"trusdx\" (not {:?})", self.audio.backend));
        }
        if b && self.audio.trusdx_port.trim().is_empty() {
            return Err("audio.trusdx_port: the (tr)uSDX's serial port is not set (e.g. /dev/ttyUSB0, COM3, or usb:1a86:7523 for its USB device)".into());
        }
        if b && self.modem.mode == "fm" && self.modem.fm_bandwidth == "wide" {
            return Err("modem.fm_bandwidth \"wide\" needs audio to 5.7 kHz; the (tr)uSDX receives at 7825 S/s (to 3.9 kHz): use \"narrow\"".into());
        }
        Ok(())
    }
}

/// Where `text` names `key` as a whole key (not part of a longer one).
fn names(text: &str, key: &str) -> Option<usize> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut from = 0;
    while let Some(i) = text[from..].find(key).map(|i| i + from) {
        let end = i + key.len();
        let before = text[..i].chars().next_back().is_none_or(|c| !word(c) && c != '.');
        let after = text[end..].chars().next().is_none_or(|c| !word(c));
        if before && after {
            return Some(i);
        }
        from = end;
    }
    None
}

/// The default value of `key` (`section.key`).
fn default_value(key: &str) -> Option<toml::Value> {
    let (sec, k) = key.split_once('.')?;
    let d = toml::Table::try_from(Config::default()).ok()?;
    d.get(sec)?.get(k).cloned()
}

/// `c` with `key` (`section.key`) at its default.
fn with_default(c: &Config, key: &str) -> Option<Config> {
    let (sec, k) = key.split_once('.')?;
    let mut t = toml::Table::try_from(c).ok()?;
    t.get_mut(sec)?.as_table_mut()?.insert(k.to_string(), default_value(key)?);
    Config::deserialize(toml::Value::Table(t)).ok()
}

/// `text` (a config as [`Config::to_toml`] writes it) with the keys of `unknown` added: a key
/// of a section `text` has at the end of that section, a top-level key ahead of every
/// section, any other section after the rest. A key `text` already has is not added.
pub fn with_unknown(text: &str, unknown: &toml::Table) -> String {
    if unknown.is_empty() {
        return text.to_string();
    }
    let have: toml::Table = toml::from_str(text).unwrap_or_default();
    let bare = |k: &str| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let key = |k: &str| if bare(k) { k.to_string() } else { toml::Value::String(k.into()).to_string() };
    let mut top = String::new();
    let mut inside: std::collections::BTreeMap<String, String> = Default::default();
    let mut sections = toml::Table::new();
    for (sec, v) in unknown {
        match (have.get(sec), v) {
            (Some(toml::Value::Table(h)), toml::Value::Table(u)) => {
                for (k, v) in u.iter().filter(|(k, _)| !h.contains_key(*k)) {
                    inside.entry(sec.clone()).or_default().push_str(&format!("{} = {}\n", key(k), shown(v)));
                }
            }
            (Some(_), _) => {}
            (None, toml::Value::Table(_)) => {
                sections.insert(sec.clone(), v.clone());
            }
            (None, v) => top.push_str(&format!("{} = {}\n", key(sec), shown(v))),
        }
    }
    let mut out = top;
    if !out.is_empty() {
        out.push('\n');
    }
    let flush = |out: &mut String, sec: &Option<String>, inside: &mut std::collections::BTreeMap<String, String>| {
        if let Some(lines) = sec.as_ref().and_then(|s| inside.remove(s)) {
            let blank = out.ends_with("\n\n");
            if blank {
                out.pop();
            }
            out.push_str(&lines);
            if blank {
                out.push('\n');
            }
        }
    };
    let mut current: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') && !t.starts_with("[[") {
            flush(&mut out, &current, &mut inside);
            current = Some(t.trim_matches(|c| c == '[' || c == ']').trim().to_string());
        }
        out.push_str(line);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    flush(&mut out, &current, &mut inside);
    if !sections.is_empty() {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&toml::to_string_pretty(&sections).unwrap_or_default());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let c = Config::parse("[station]\nmycalls = [\"N0CALL\"]\n[ptt]\nmethod = \"rigctld\"\n").unwrap();
        assert_eq!(c.station.mycalls, vec!["N0CALL"]);
        assert_eq!(c.host.cmd_port, 8300);
        assert_eq!(c.modem.turnaround, 0.115);
        assert_eq!(c.host.kiss_port, 8100);
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
        assert!(c.audio.digirig_levels);
        let mut d = Config::parse("[audio]\ndigirig = \"auto\"\ndigirig_levels = false\ninput_gain_db = -16\n").unwrap();
        assert_eq!((d.audio.digirig.as_str(), d.audio.digirig_levels, d.audio.input_gain_db), ("auto", false, -16.0));
        assert_eq!(Config::parse(&d.to_toml()).unwrap(), d);
        d.audio.digirig_levels = true;
        assert!(d.to_toml().contains("digirig_levels = true\n"));
        assert_eq!(Config::parse(&d.to_toml()).unwrap(), d);
        assert!(Config::parse("[audio]\ndigirig_levels = \"yes\"\n").is_err());
        assert!(Config::parse("[modem]\nbandwidth = 1000\n").is_err());
        // a key of another version: ignored
        assert_eq!(Config::parse("[modem]\nbogus = 1\n").unwrap(), Config::default());
        assert_eq!(Config::default().modem.fm_busy, "normal");
        {
            use vara_dsp::table_set::{TableChoice, TableSet};
            // a table_set key from an earlier config: ignored
            let c = Config::parse("[modem]\ntable_set = \"2027\"\n").unwrap();
            assert_eq!(c, Config::default());
            for y in [2026, 2027, 2030] {
                assert_eq!(c.modem.table_set_in(y), TableChoice::Auto.resolve(y));
            }
            assert_eq!(c.modem.table_set_in(2026), TableSet::Pre2027);
        }
        assert!(Config::parse("[modem]\nfm_busy = \"high\"\n").is_ok());
        assert!(Config::parse("[modem]\nfm_busy = \"loud\"\n").unwrap_err().contains("modem.fm_busy"));
        assert!(Config::parse("[modem]\nretries = 0\n").is_err());
        assert_eq!(Config::parse("[modem]\nretries = 30\n").unwrap().modem.retries, 30);
        assert_eq!(Config::default().modem.fm_retries, 2);
        assert!(Config::parse("[modem]\nfm_retries = 0\n").is_err());
        assert!(Config::parse("[ptt]\nmethod = \"vox\"\n").is_ok());
        assert!(Config::parse("[ptt]\nmethod = \"cat\"\n").is_err());
        assert_eq!(c.modem.mode, "hf");
        assert!(Config::parse("[modem]\nmode = \"fm\"\nfm_bandwidth = \"wide\"\n").is_ok());
        assert!(Config::parse("[modem]\nmode = \"vhf\"\n").is_err());
        assert!(Config::parse("[modem]\nfm_bandwidth = \"medium\"\n").is_err());
    }

    #[test]
    fn rig_settings() {
        let d = Config::default();
        assert_eq!((d.ptt.hamlib_ptt.as_str(), d.ptt.hamlib_source.as_str(), d.rig.model), ("cat", "data", 0));
        // [rig] is only checked in full when Hamlib keys the radio
        assert!(Config::parse("[rig]\nmodel = 3081\n").is_ok());
        let e = Config::parse("[ptt]\nmethod = \"hamlib\"\n").unwrap_err();
        assert!(e.contains("rig.model"), "{e}");
        let ok = "[ptt]\nmethod = \"hamlib\"\n[rig]\nmodel = 3081\nport = \"/dev/ttyUSB0\"\nbaud = 19200\ncivaddr = \"0xA2\"\nconf = \"filter_fm=2, timeout = 500\"\n";
        let c = Config::parse(ok).unwrap();
        assert_eq!(c.rig_settings().conf, vec![("filter_fm".to_string(), "2".to_string()), ("timeout".into(), "500".into())]);
        assert!(Config::parse(&ok.replace("filter_fm=2", "filter_fm")).unwrap_err().contains("rig.conf"));
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
        assert!(Config::parse(&ok.replace("port = \"/dev/ttyUSB0\"\n", "")).unwrap_err().contains("rig.port"));
        assert!(Config::parse(&ok.replace("19200", "12345")).unwrap_err().contains("rig.baud"));
        assert!(Config::parse(&ok.replace("0xA2", "0x1A2")).unwrap_err().contains("rig.civaddr"));
        assert!(Config::parse(&ok.replace("method = \"hamlib\"", "method = \"hamlib\"\nhamlib_ptt = \"vox\""))
            .unwrap_err().contains("ptt.hamlib_ptt"));
        assert_eq!((parse_civaddr("0xA2"), parse_civaddr("162"), parse_civaddr("0x100")), (Some(0xa2), Some(162), None));
        // the CAT port's control lines: low by default, each of low / high / leave
        use verityrf_audio::hamlib::{LineState, PttBy};
        assert_eq!((d.rig.dtr.as_str(), d.rig.rts.as_str()), ("low", "low"));
        assert_eq!((c.rig_settings().rts, c.rig_settings().dtr), (LineState::Low, LineState::Low));
        for (rts, dtr) in [("high", "leave"), ("leave", "low"), ("low", "high")] {
            let t = Config::parse(&format!("{ok}rts = \"{rts}\"\ndtr = \"{dtr}\"\n")).unwrap();
            let s = t.rig_settings();
            assert_eq!((s.rts, s.dtr), (LineState::parse(rts).unwrap(), LineState::parse(dtr).unwrap()));
            assert_eq!(Config::parse(&t.to_toml()).unwrap(), t);
        }
        assert!(Config::parse(&format!("{ok}dtr = \"off\"\n")).unwrap_err().contains("rig.dtr"));
        assert!(Config::parse("[rig]\nrts = \"on\"\n").unwrap_err().contains("rig.rts"));
        // the PTT line: an explicit Hamlib state for it is refused, the setting itself is left to PTT
        let rts = ok.replace("method = \"hamlib\"", "method = \"hamlib\"\nhamlib_ptt = \"rts\"");
        let t = Config::parse(&format!("{rts}rts = \"high\"\n")).unwrap();
        assert_eq!(t.rig_settings().ptt, PttBy::Rts);
        assert_eq!(verityrf_audio::hamlib::line_levels(&t.rig_settings()), (None, Some(false)));
        assert!(Config::parse(&rts.replace("filter_fm=2", "rts_state=OFF")).unwrap_err().contains("rts_state"));
        assert!(Config::parse(&rts.replace("filter_fm=2", "dtr_state=ON")).is_ok());
        assert!(Config::parse(&rts.replace("filter_fm=2", "rts_state=Unset")).is_ok());
        // rig.conf's states win over the settings
        let t = Config::parse(&format!("{}dtr = \"high\"\n", ok.replace("filter_fm=2", "dtr_state=OFF, rts_state=ON"))).unwrap();
        assert_eq!(verityrf_audio::hamlib::line_levels(&t.rig_settings()), (Some(true), Some(false)));
        // serial PTT: the other line of its port takes its setting
        let ser = |line: &str, dtr: &str, rts: &str| Config::parse(&format!(
            "[ptt]\nmethod = \"serial\"\nserial_port = \"/dev/ttyUSB0\"\nserial_line = \"{line}\"\n[rig]\ndtr = \"{dtr}\"\nrts = \"{rts}\"\n"))
            .unwrap().serial_other_line();
        assert_eq!(ser("rts", "low", "high"), Some(false));
        assert_eq!(ser("rts", "high", "low"), Some(true));
        assert_eq!(ser("rts", "leave", "low"), None);
        assert_eq!(ser("dtr", "high", "low"), Some(false));
        assert_eq!(ser("dtr", "low", "leave"), None);
        // frequency and mode: off by default, set at start by HF / FM when on
        assert_eq!(c.rig_start(), (None, None));
        let fm = format!("{ok}set_mode = true\nset_freq = true\nhf_freq_hz = 14105000\nfm_freq_hz = 145175000\n");
        let c = Config::parse(&fm).unwrap();
        assert_eq!(c.rig_start(), (Some(("PKTUSB".to_string(), 0)), Some(14_105_000.0)));
        let c = Config::parse(&fm.replace("[ptt]", "[modem]\nmode = \"fm\"\n[ptt]")).unwrap();
        assert_eq!(c.rig_start(), (Some(("PKTFM".to_string(), 0)), Some(145_175_000.0)));
        assert!(Config::parse(&format!("{fm}control = \"read\"\n")).unwrap_err().contains("read"));
        assert!(Config::parse(&format!("{ok}hf_mode = \"CW\"\n")).unwrap_err().contains("rig.hf_mode"));
        assert!(Config::parse(&format!("{ok}hf_freq_hz = 5\n")).unwrap_err().contains("rig.hf_freq_hz"));
        assert!(Config::parse(&format!("{ok}poll = 0.05\n")).unwrap_err().contains("rig.poll"));
        assert!(Config::parse(&format!("{ok}control = \"read\"\npoll = 0\n")).unwrap().rig_settings().read_only);
        // split: off by default; rig (TX VFO B), vfo (the VFO in use), offsets
        use verityrf_audio::hamlib::SplitKind;
        assert_eq!(c.rig_split().kind, SplitKind::Off);
        let sp = Config::parse(&format!("{ok}split = \"rig\"\ntx_freq_hz = 145600000\n")).unwrap().rig_split();
        assert_eq!((sp.kind, sp.vfo, sp.rx_hz, sp.tx_hz), (SplitKind::Rig, verityrf_audio::hamlib_sys::VFO_B, 0.0, 145_600_000.0));
        let sp = Config::parse(&format!("{ok}split = \"vfo\"\nrx_freq_hz = 145000000\ntx_offset_hz = -600000\n")).unwrap().rig_split();
        assert_eq!((sp.kind, sp.vfo, sp.tx_hz), (SplitKind::Vfo, verityrf_audio::hamlib_sys::VFO_CURR, 144_400_000.0));
        assert!(Config::parse(&format!("{ok}split = \"vfo\"\ntx_freq_hz = 145600000\n")).unwrap_err().contains("rx_freq_hz"));
        assert!(Config::parse(&format!("{ok}split = \"rig\"\n")).unwrap_err().contains("tx_freq_hz"));
        assert!(Config::parse(&format!("{ok}split = \"both\"\n")).unwrap_err().contains("rig.split"));
        assert_eq!(c.rig_settings().freq_offset_hz, 0.0);
        assert_eq!(Config::parse(&format!("{ok}freq_offset_hz = -66\n")).unwrap().rig_settings().freq_offset_hz, -66.0);
        assert!(Config::parse(&format!("{ok}freq_offset_hz = 100001\n")).unwrap_err().contains("rig.freq_offset_hz"));
        assert!(c.rig.serve && c.rig.serve_bind == "0.0.0.0:4532");
        assert!(Config::parse(&format!("{ok}serve_bind = \"4532\"\n")).unwrap_err().contains("serve_bind"));
        assert!(Config::parse(&format!("{ok}serve_bind = \"127.0.0.1:4533\"\n")).is_ok());
        assert!(Config::parse(&format!("{ok}split = \"rig\"\ntx_freq_hz = 145600000\ncontrol = \"read\"\n")).unwrap_err().contains("read"));
        if verityrf_audio::hamlib_sys::available() {
            assert!(Config::parse(&ok.replace("3081", "999999")).unwrap_err().contains("no such model"));
            // a model without CAT PTT is keyed by a line
            let m = verityrf_audio::hamlib_sys::models().into_iter()
                .find(|m| m.ptt_type == verityrf_audio::hamlib_sys::PTT_TYPE_NONE
                          && m.port_type == verityrf_audio::hamlib_sys::PORT_SERIAL).unwrap();
            let t = ok.replace("3081", &m.id.to_string());
            assert!(Config::parse(&t).unwrap_err().contains("no CAT PTT"));
            assert!(Config::parse(&t.replace("method = \"hamlib\"", "method = \"hamlib\"\nhamlib_ptt = \"rts\"")).is_ok());
        }
    }

    #[test]
    fn network_defaults() {
        let h = HostPorts::default();
        assert_eq!((h.bind.as_str(), h.status_bind.as_str(), h.status_token.as_str()), ("0.0.0.0", "0.0.0.0", ""));
        assert!(h.needs_token());
        // explicit settings stay as written
        let c = Config::parse("[host]\nbind = \"127.0.0.1\"\nstatus_bind = \"127.0.0.1\"\n").unwrap();
        assert_eq!((c.host.bind.as_str(), c.host.status_bind.as_str()), ("127.0.0.1", "127.0.0.1"));
        assert!(!c.host.needs_token());
        let c = Config::parse("[host]\nstatus_token = \"t0k\"\n").unwrap();
        assert!(!c.host.needs_token());
    }

    #[test]
    fn tokens() {
        let (a, b) = (new_token(), new_token());
        assert!(a.len() == 32 && a.chars().all(|c| c.is_ascii_hexdigit()), "{a}");
        assert_ne!(a, b);
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("verityrf-token-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("verityrf.toml")
    }

    #[test]
    fn token_written_to_the_file() {
        // the [host] table's empty status_token line replaced, comments and other keys kept
        let text = "# mine\n[station]\nmycalls = [\"N0CALL\"]\n\n[host]\n# the port\ncmd_port = 8400\nstatus_token = \"\"\n[modem]\nmode = \"fm\"\n";
        let t = token_edit(text, "abc");
        assert_eq!(t, text.replace("status_token = \"\"", "status_token = \"abc\""));
        // added at the start of [host]
        let t = token_edit("[host] # ports\ncmd_port = 8400\n", "abc");
        assert_eq!(t, "[host] # ports\nstatus_token = \"abc\"\ncmd_port = 8400\n");
        // a [host] table appended
        assert_eq!(token_edit("[station]\ncw_id = true\n", "abc"),
                   "[station]\ncw_id = true\n\n[host]\nstatus_token = \"abc\"\n");
        assert_eq!(token_edit("", "abc"), "[host]\nstatus_token = \"abc\"\n");
        // a status_token in another table is left alone
        assert!(token_edit("[x]\nstatus_token = 1\n", "abc").contains("[x]\nstatus_token = 1\n"));

        let p = temp("write");
        write_token(&p, "abc").unwrap();
        assert_eq!(Config::load(&p).unwrap().host.status_token, "abc");
        std::fs::write(&p, "# keep\n[host]\ncmd_port = 8400\n").unwrap();
        write_token(&p, "def").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!((c.host.status_token.as_str(), c.host.cmd_port), ("def", 8400));
        assert!(std::fs::read_to_string(&p).unwrap().starts_with("# keep\n"));
        // a file that does not load is not written
        std::fs::write(&p, "[host]\ncmd_port = \"x\"\n").unwrap();
        assert!(write_token(&p, "ghi").is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "[host]\ncmd_port = \"x\"\n");
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn ensure_token() {
        let p = temp("ensure");
        let mut c = Config::default();
        assert_eq!(c.ensure_token(Some(&p)), Some(TokenNote::Saved(p.clone())));
        assert_eq!(c.host.status_token.len(), 32);
        assert_eq!(Config::load(&p).unwrap().host.status_token, c.host.status_token);
        // a token set: nothing to do
        assert_eq!(c.ensure_token(Some(&p)), None);
        let mut c = Config::default();
        assert!(matches!(c.ensure_token(None), Some(TokenNote::NotSaved(_))));
        assert_eq!(c.host.status_token.len(), 32);
        let mut c = Config::default();
        c.host.status_bind = "127.0.0.1".into();
        assert_eq!(c.ensure_token(Some(&p)), None);
        assert!(c.host.status_token.is_empty());
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn amp_writes_as_given() {
        let mut c = Config::default();
        c.modem.amp = 0.42;
        let t = c.to_toml();
        assert!(t.contains("amp = 0.42\n"), "{t}");
        assert_eq!(Config::parse(&t).unwrap(), c);
        let c = Config::parse("[modem]\namp = 0.31\n").unwrap();
        assert!(c.to_toml().contains("amp = 0.31\n"));
        assert!(Config::parse("[host]\nkiss_port = 0\n").unwrap().to_toml().contains("kiss_port = 0\n"));
    }

    #[test]
    fn new_client_policy() {
        assert_eq!(Config::default().host.new_client, "replace");
        assert_eq!(Config::parse("[host]\nnew_client = \"reject\"\n").unwrap().host.new_client, "reject");
        assert!(Config::parse("[host]\nnew_client = \"replace\"\n").is_ok());
        assert!(Config::parse("[host]\nnew_client = \"keep\"\n").unwrap_err().contains("host.new_client"));
    }

    #[test]
    fn client_gone_policy() {
        let d = Config::default();
        assert_eq!((d.host.on_client_gone.as_str(), d.host.client_gone_wait), ("disconnect", 10.0));
        let c = Config::parse("[host]\non_client_gone = \"keep\"\nclient_gone_wait = 30\n").unwrap();
        assert_eq!((c.host.on_client_gone.as_str(), c.host.client_gone_wait), ("keep", 30.0));
        assert_eq!(Config::parse("[host]\nclient_gone_wait = 2.5\n").unwrap().host.client_gone_wait, 2.5);
        assert!(Config::parse("[host]\nclient_gone_wait = 0\n").is_ok());
        assert!(Config::parse("[host]\nclient_gone_wait = 300\n").is_ok());
        assert!(Config::parse("[host]\nclient_gone_wait = 301\n").unwrap_err().contains("host.client_gone_wait"));
        assert!(Config::parse("[host]\nclient_gone_wait = -1\n").unwrap_err().contains("host.client_gone_wait"));
        assert!(Config::parse("[host]\non_client_gone = \"abort\"\n").unwrap_err().contains("host.on_client_gone"));
    }

    #[test]
    fn cm108_and_max() {
        let d = Config::default();
        assert_eq!((d.ptt.cm108_device.as_str(), d.ptt.cm108_gpio, d.ptt.max), ("", 3, 30.0));
        let ok = |t: &str| Config::parse(&format!("[ptt]\nmethod = \"cm108\"\n{t}\n"));
        assert!(ok("").is_ok());
        assert!(ok("cm108_device = \"/dev/hidraw2\"\ncm108_gpio = 1").is_ok());
        assert!(ok("cm108_device = \"0d8c:0012\"\ncm108_gpio = 8").is_ok());
        assert!(ok("cm108_device = \"0d8c:12\"").unwrap_err().contains("ptt.cm108_device"));
        assert!(ok("cm108_gpio = 0").unwrap_err().contains("ptt.cm108_gpio"));
        assert!(ok("cm108_gpio = 9").is_err());
        assert!(ok("max = 0").is_ok());
        assert!(ok("max = 120").is_ok());
        assert!(ok("max = 0.5").unwrap_err().contains("ptt.max"));
        assert!(ok("max = 121").is_err());
        assert!(ok("max = -1").is_err());
        assert!(ok("lead = 3").unwrap_err().contains("ptt.lead"));
        assert_eq!(d.audio.input_gain_db, 0.0);
        assert!(Config::parse("[audio]\ninput_gain_db = -6.5\n").is_ok());
        assert!(Config::parse("[audio]\ninput_gain_db = 21\n").unwrap_err().contains("audio.input_gain_db"));
        assert!(ok("tail = -0.1").is_err());
    }

    #[test]
    fn trusdx_goes_with_its_ptt() {
        let p = |t: &str| Config::parse(t);
        let ok = "[audio]\nbackend = \"trusdx\"\ntrusdx_port = \"/dev/ttyUSB0\"\n[ptt]\nmethod = \"trusdx\"\n";
        let c = p(ok).unwrap();
        assert_eq!((c.audio.trusdx_port.as_str(), c.audio.trusdx_speaker), ("/dev/ttyUSB0", false));
        assert!(p("[audio]\nbackend = \"trusdx\"\ntrusdx_port = \"COM3\"\n").unwrap_err().contains("ptt.method must be"));
        assert!(p("[ptt]\nmethod = \"trusdx\"\n").unwrap_err().contains("needs audio.backend"));
        assert!(p("[audio]\nbackend = \"trusdx\"\n[ptt]\nmethod = \"trusdx\"\n").unwrap_err().contains("audio.trusdx_port"));
        assert!(p(&format!("{ok}[modem]\nmode = \"fm\"\nfm_bandwidth = \"wide\"\n")).unwrap_err().contains("narrow"));
        assert!(p(&format!("{ok}[modem]\nmode = \"fm\"\nfm_bandwidth = \"narrow\"\n")).is_ok());
        assert!(p(&format!("{ok}[modem]\nbandwidth = 2750\n")).is_ok());
    }

    #[test]
    fn activity_path() {
        use std::path::{Path, PathBuf};
        let mut l = Log::default();
        assert_eq!(l.activity_path(None), None);
        assert_eq!(l.activity_path(Some(Path::new("/c/verityrf.toml"))), Some(PathBuf::from("/c/verityrf.log")));
        l.dir = "/logs".into();
        assert_eq!(l.activity_path(Some(Path::new("/c/verityrf.toml"))), Some(PathBuf::from("/logs/verityrf.log")));
        l.activity_file = "off".into();
        assert_eq!(l.activity_path(None), None);
        l.activity_file = "/x/a.log".into();
        assert_eq!(l.activity_path(None), Some(PathBuf::from("/x/a.log")));
        l.level = "off".into();
        assert_eq!(l.activity_path(None), None);
    }

    #[test]
    fn host_path_and_level() {
        use std::path::PathBuf;
        let mut l = Log::default();
        assert_eq!(l.host_path(), None);
        l.dir = "/logs".into();
        assert_eq!(l.host_path(), Some(PathBuf::from("/logs/host.log")));
        l.host_file = "/y/h.log".into();
        assert_eq!(l.host_path(), Some(PathBuf::from("/y/h.log")));
        l.host_file = "off".into();
        assert_eq!(l.host_path(), None);
        l.host_file = "auto".into();
        l.level = "OFF".into();
        assert!(l.off());
        assert_eq!(l.host_path(), None);
        assert_eq!(l.level_filter(), log::LevelFilter::Off);
        let p = |t: &str| Config::parse(t);
        assert!(p("[log]\nlevel = \"loud\"\n").unwrap_err().contains("log.level"));
        assert!(p("[log]\nlevel = \"off\"\n").is_ok());
        assert!(p("[log]\nkeep = 101\n").unwrap_err().contains("log.keep"));
        assert_eq!(Log::default().cap(), verityrf_log::Cap::mb(5, 2));
    }

    #[test]
    fn example_file_parses_and_names_every_key() {
        let text = include_str!("../../../verityrf.example.toml");
        let c = Config::parse(text).unwrap();
        assert_eq!(c.audio.backend, Config::default().audio.backend);
        let ex: toml::Table = toml::from_str(&text.replace("# backend = ", "backend = ")).unwrap();
        let all: toml::Table = toml::from_str(&Config::default().to_toml()).unwrap();
        for (sec, keys) in &all {
            for k in keys.as_table().unwrap().keys() {
                assert!(ex.get(sec).and_then(|s| s.get(k)).is_some(), "{sec}.{k} missing from the example");
            }
        }
    }

    #[test]
    fn unknown_key_in_a_section_is_ignored_with_a_warning() {
        let text = "[modem]\nbandwidth = 500\nfuture_key = \"x\"\n[station]\ncw_id = true\n";
        let c = Config::parse(text).unwrap();
        assert_eq!((c.modem.bandwidth, c.station.cw_id), (500, true));
        let r = Config::read(text).unwrap();
        assert_eq!(r.notes.len(), 1);
        assert_eq!(r.notes[0].key, "modem.future_key");
        assert!(!r.notes[0].error);
        assert!(r.notes[0].text.contains("unknown key modem.future_key ignored"), "{}", r.notes[0].text);
        assert_eq!(r.keys, vec!["modem.bandwidth", "station.cw_id"]);
        assert_eq!(r.unknown.to_string(), "[modem]\nfuture_key = \"x\"\n");
    }

    #[test]
    fn unknown_section_is_ignored_with_a_warning_per_key() {
        let text = "top = 1\n[future]\na = 1\nb = [2, 3]\n[log]\nkeep = 3\n";
        let c = Config::parse(text).unwrap();
        assert_eq!(c.log.keep, 3);
        let r = Config::read(text).unwrap();
        let keys: Vec<&str> = r.notes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, vec!["future.a", "future.b", "top"]);
        assert!(r.notes.iter().all(|n| !n.error));
        assert_eq!(r.config, Config { log: Log { keep: 3, ..Log::default() }, ..Config::default() });
    }

    #[test]
    fn known_key_of_the_wrong_type_is_an_error() {
        let text = "[modem]\nbandwidth = \"wide\"\nretries = 7\n";
        let e = Config::parse(text).unwrap_err();
        assert!(e.contains("modem.bandwidth"), "{e}");
        // read leniently: that key at its default, the rest taken
        let r = Config::read(text).unwrap();
        assert_eq!((r.config.modem.bandwidth, r.config.modem.retries), (2300, 7));
        assert_eq!(r.notes.len(), 1);
        assert!(r.notes[0].error);
        assert_eq!(r.notes[0].key, "modem.bandwidth");
        assert!(r.notes[0].text.contains("modem.bandwidth is 2300 (its default)"), "{}", r.notes[0].text);
        // a known section that is not a table
        let r = Config::read("modem = 3\n").unwrap();
        assert!(r.notes[0].error && r.notes[0].key == "modem");
        assert_eq!(r.config, Config::default());
    }

    #[test]
    fn notes_of_a_file_name_it() {
        let p = temp("notes");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "[modem]\nfuture_key = 1\nbandwidth = []\n").unwrap();
        let r = Config::read_file(&p).unwrap();
        assert_eq!(r.notes.len(), 2);
        for n in &r.notes {
            assert!(n.text.starts_with(&format!("{}: ", p.display())), "{}", n.text);
        }
        std::fs::remove_dir_all(p.parent().unwrap()).ok();
    }

    #[test]
    fn repair_sets_back_the_keys_the_check_refuses() {
        let text = "[modem]\nbandwidth = 600\nretries = 7\n[audio]\nbackend = \"trusdx\"\ntrusdx_port = \"/dev/ttyUSB0\"\n";
        assert!(Config::parse(text).unwrap_err().contains("modem.bandwidth 600"));
        let r = Config::read(text).unwrap();
        assert!(r.notes.is_empty());
        let mut c = r.config;
        let notes = c.repair(&r.keys).unwrap();
        let keys: Vec<&str> = notes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, vec!["modem.bandwidth", "audio.backend"]);
        assert!(notes.iter().all(|n| n.error));
        assert!(notes[0].text.contains("modem.bandwidth 600") && notes[0].text.contains("modem.bandwidth is 2300"), "{}", notes[0].text);
        assert_eq!((c.modem.bandwidth, c.modem.retries, c.audio.backend.as_str()), (2300, 7, Audio::default().backend.as_str()));
        assert_eq!(c.audio.trusdx_port, "/dev/ttyUSB0");
        c.check().unwrap();
        // a key not in the list is not set back
        let mut c = Config::default();
        c.modem.bandwidth = 600;
        assert!(c.repair(&["modem.retries".into()]).unwrap_err().contains("modem.bandwidth"));
        // a key of the list that the check does not name stays
        let mut c = Config::default();
        c.log.keep = 101;
        assert_eq!(c.repair(&["log.keep".into(), "log.activity_file".into()]).unwrap().len(), 1);
        assert_eq!(c.log.keep, Log::default().keep);
    }

    #[test]
    fn names_a_whole_key() {
        assert_eq!(names("rig.split_vfo \"C\" (auto, A, B)", "rig.split"), None);
        assert_eq!(names("rig.split \"x\"", "rig.split"), Some(0));
        assert_eq!(names("modem.fm_bandwidth \"x\"", "modem.bandwidth"), None);
        assert_eq!(names("x: ptt.method must be", "ptt.method"), Some(3));
        assert_eq!(names("needs rig.port.", "rig.port"), Some(6));
    }

    #[test]
    fn unknown_keys_written_back() {
        let mut unknown = toml::Table::new();
        unknown.insert("top".into(), toml::Value::Integer(1));
        let mut m = toml::Table::new();
        m.insert("future_key".into(), toml::Value::String("x".into()));
        m.insert("bandwidth".into(), toml::Value::Integer(9));
        unknown.insert("modem".into(), toml::Value::Table(m));
        let mut f = toml::Table::new();
        f.insert("a b".into(), toml::Value::Array(vec![toml::Value::Integer(2)]));
        unknown.insert("future".into(), toml::Value::Table(f));
        let mut c = Config::default();
        c.modem.bandwidth = 500;
        let text = with_unknown(&c.to_toml(), &unknown);
        let r = Config::read(&text).unwrap();
        assert_eq!(r.config, c);
        assert_eq!(r.unknown.get("top"), Some(&toml::Value::Integer(1)));
        assert_eq!(r.unknown["modem"].as_table().unwrap().keys().collect::<Vec<_>>(), vec!["future_key"]);
        assert_eq!(r.unknown["future"]["a b"], toml::Value::Array(vec![toml::Value::Integer(2)]));
        assert_eq!(r.notes.len(), 3);
        // the key sits in its own section
        let at = text.find("future_key").unwrap();
        assert!(text[..at].rsplit("\n[").next().unwrap().starts_with("modem]"), "{text}");
        assert_eq!(with_unknown(&text, &unknown), text);
        assert_eq!(with_unknown(&c.to_toml(), &toml::Table::new()), c.to_toml());
    }

    #[test]
    fn pulse_is_a_backend_only_on_linux() {
        let r = Config::read("[audio]\nbackend = \"pulse\"\n").unwrap();
        if PULSE_HERE {
            assert_eq!(r.config.audio.backend, "pulse");
            assert!(r.notes.is_empty(), "{:?}", r.notes);
        } else {
            assert_eq!(r.config.audio.backend, "cpal");
            assert!(r.notes.iter().any(|n| n.key == "audio.backend" && !n.error), "{:?}", r.notes);
        }
        assert_eq!(Config::default().audio.backend, if PULSE_HERE { "pulse" } else { "cpal" });
    }
}
