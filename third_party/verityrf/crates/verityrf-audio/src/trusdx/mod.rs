//! The (tr)uSDX transceiver on its USB serial port: receive audio, transmit audio and PTT
//! over one 115200-baud line that also carries the radio's Kenwood-style CAT.
//!
//! Receive: `UA2;` (`UA1;`: with the radio's speaker on) starts a stream of 8-bit unsigned
//! samples at [`RX_RATE`], each run of samples opened by `US` and closed by `;` when the radio
//! answers a CAT command in between (`US<samples>;<reply>;US<samples>...`); `UA0;` stops it.
//! [`Parser`] splits the bytes into samples and replies. The samples are resampled to the
//! stream rate and fed to the [`Input`] as they arrive, each piece stamped with its arrival;
//! the radio's real sample rate (it differs from [`RX_RATE`] by up to a few thousand ppm, and
//! from run to run) is measured from the arrivals ([`rate::RateMeter`]) and the resampler
//! follows it, moving at most [`Options::rate_slew`] per second;
//! while the radio is not streaming (keying, transmitting, a stalled stream) the input is
//! filled with silence so that its sample clock keeps the wall clock's pace. A stream that
//! stays quiet for [`RESTART`] s is asked for again.
//!
//! Transmit: `;UA0;` stops the receive stream, `;TX0;` keys the radio, and every byte after it
//! is an 8-bit unsigned sample at [`TX_RATE`] (= the line's byte rate) until a `;`, which ends
//! the audio: `;RX;` unkeys. Samples never take the value of `;`. The writer renders the
//! output stream against the wall clock, `tlength` ahead of playback; while keyed it
//! resamples each chunk to the line's byte rate (nominally [`TX_RATE`]; measured from the
//! bytes leaving the serial queue against the wall clock, and taken at each keying) and
//! writes it. On keying, the serial queue is filled
//! with `tlength` of silence, so a sample written `tlength` before it is due leaves the line
//! when it is due; silent chunks keep the queue at that depth. On unkeying, the writer stops,
//! the bytes up to the last sound leave the queue, the rest (silence) is dropped, and the
//! radio is unkeyed and asked to stream again.
//!
//! The receive level is measured over [`LEVEL_WINDOW`] s of stream; below [`LOW_LEVEL_DB`] a
//! warning says how to raise it.

pub mod rate;
pub mod sim;

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::input::Input;
use crate::output::{spawn_clock_writer, OutputShared, CHUNK};
use crate::ptt::Ptt;
use crate::resample::Resampler;
use crate::{now, sleep_until, RATE};
use rate::{RateMeter, Slewed};

/// The radio's receive sample rate, S/s.
pub const RX_RATE: u32 = 7825;
/// The radio's transmit sample rate, S/s (the line's byte rate at 115200 baud, 8N1).
pub const TX_RATE: u32 = 11520;
/// The line's speed.
pub const BAUD: u32 = 115200;
/// The sample byte of silence.
pub const SILENCE: u8 = 0x80;
/// The receive resampler's pass band edge, Hz (flat to 3.2 kHz: VARA HF 2750's carriers end
/// at 2.95 kHz, VARA FM narrow's at 3.16 kHz).
pub const RX_CUTOFF: f64 = 3700.0;
/// A CAT piece longer than this is samples (a stream joined part way through).
const CAT_MAX: usize = 64;
/// The receive stream counts as stopped after this long without samples, s.
pub const STREAM_IDLE: f64 = 0.04;
/// Keying waits at most this long for the receive stream to stop, s.
pub const KEY_WAIT: f64 = 0.15;
/// After the last sound has left the serial queue, the unkey waits this long, s.
pub const SETTLE: f64 = 0.01;
/// The unkey waits at most this long for the last sound to leave the serial queue, s.
pub const UNKEY_WAIT: f64 = 0.3;
/// A receive stream quiet this long is asked for again, s.
pub const RESTART: f64 = 2.0;
/// Silence fills the input only while the radio was heard within this long (or is keyed), s;
/// after that the input stops and the engine reports MISSING SOUNDCARD.
pub const NO_RADIO: f64 = 10.0;
/// Silence fills the input once no samples came for this long, s ...
const FILL_AFTER: f64 = 0.1;
/// ... up to this long before now, s.
const FILL_LAG: f64 = 0.03;
/// Samples after a pause longer than this start a new run: silence is put in front of them
/// up to their own start, s.
const GAP: f64 = 0.03;
/// Silent chunks move the serial queue back to its depth when it is off by more than this, s.
const QUEUE_SLACK: f64 = 0.003;
/// Fill and restart checks, s.
const TICK: f64 = 0.01;
/// CAT replies kept for [`Trusdx::replies`].
const REPLIES_KEEP: usize = 64;
/// The receive resampler follows the measured rate at most this fraction per second.
pub const RATE_SLEW: f64 = 300e-6;
/// A read bringing more than this much stream at once was late (the reader starved of CPU):
/// its arrival time does not count for the rate, and a new run begins after it, s.
pub const LATE_READ: f64 = 0.05;
/// A measured rate is logged once the runs span RATE_LOG_SPAN s, then again when it moves
/// RATE_LOG_STEP (a fraction) from the one logged, at most every RATE_LOG_EVERY s.
const RATE_LOG_SPAN: f64 = 10.0;
const RATE_LOG_STEP: f64 = 300e-6;
const RATE_LOG_EVERY: f64 = 60.0;

/// Whether a measured rate `r` is worth a log line at `t`, after `last` (rate, time) logged.
fn log_rate(r: f64, span: f64, t: f64, last: Option<(f64, f64)>) -> bool {
    span >= RATE_LOG_SPAN && last.is_none_or(|(l, lt)| (r / l - 1.0).abs() > RATE_LOG_STEP && t - lt >= RATE_LOG_EVERY)
}
/// The receive level is measured over this much stream, s.
pub const LEVEL_WINDOW: f64 = 10.0;
/// A receive level (RMS, dB full scale) below this is low: the fastest levels need the band
/// noise near -45 dBFS at 8 bits.
pub const LOW_LEVEL_DB: f64 = -48.0;
/// A low receive level is warned of again after this long, s.
const LEVEL_WARN_EVERY: f64 = 600.0;
/// The CAT query of a check: identity, VFO A, mode, and the Kenwood IF status (the IF reply
/// ends it; some firmware gives no reply to `ID;`).
pub const QUERY: &str = "ID;FA;MD;IF;";
/// A check waits this long for the replies, s.
pub const QUERY_WAIT: f64 = 1.0;

/// The resampler from the radio's receive rate to the stream rate.
pub fn rx_resampler() -> Resampler {
    Resampler::with_cutoff(RX_RATE, RATE, RX_CUTOFF)
}

/// The receive resampler for a radio sampling at `rate` S/s.
fn rx_resampler_at(rate: f64) -> Resampler {
    let mut r = rx_resampler();
    if rate != RX_RATE as f64 {
        r.set_rates(rate, RATE as f64);
    }
    r
}

/// The transmit resampler for a line taking `rate` bytes a second.
fn tx_resampler_at(rate: f64) -> Resampler {
    let mut r = Resampler::new(RATE, TX_RATE);
    if rate != TX_RATE as f64 {
        r.set_rates(RATE as f64, rate);
    }
    r
}

/// A received sample byte as a level in [-1, 1).
pub fn level(b: u8) -> f32 {
    (b as f32 - SILENCE as f32) / 128.0
}

/// A level as a transmit sample byte (clipped; never `;`).
pub fn byte(v: f32) -> u8 {
    let b = ((v * 128.0).round().clamp(-128.0, 127.0) as i32 + SILENCE as i32) as u8;
    if b == b';' { b':' } else { b }
}

/// The radio's bytes split into samples and CAT replies.
#[derive(Debug, Default)]
pub struct Parser {
    piece: Vec<u8>,
    audio: bool,
    /// `E;` replies (the radio did not take a command).
    pub errors: u32,
}

impl Parser {
    pub fn new() -> Parser {
        Parser::default()
    }

    /// Whether the last byte fed was inside a run of samples.
    pub fn in_audio(&self) -> bool {
        self.audio
    }

    /// Split `bytes`: sample bytes onto `audio`, complete replies (without their `;`) onto
    /// `replies`.
    pub fn feed(&mut self, bytes: &[u8], audio: &mut Vec<u8>, replies: &mut Vec<String>) {
        for &b in bytes {
            if b == b';' {
                if !self.audio {
                    let r = String::from_utf8_lossy(self.piece.trim_ascii()).into_owned();
                    if r == "E" {
                        self.errors += 1;
                    }
                    if !r.is_empty() {
                        replies.push(r);
                    }
                }
                self.audio = false;
                self.piece.clear();
            } else if self.audio {
                audio.push(b);
            } else {
                self.piece.push(b);
                if self.piece.trim_ascii_start() == b"US" {
                    self.audio = true;
                    self.piece.clear();
                } else if self.piece.len() > CAT_MAX {
                    self.audio = true;
                    audio.append(&mut self.piece);
                }
            }
        }
    }
}

/// The serial port's receive side.
pub trait WireRead: Send {
    /// Bytes that came in, waiting a short while (tens of ms) for some; Ok(0) when none came.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// The serial port's transmit side.
pub trait Wire: Send {
    fn write_all(&mut self, b: &[u8]) -> io::Result<()>;
    /// Bytes written that have not left the port yet.
    fn queued(&mut self) -> io::Result<usize>;
    /// Drop the bytes that have not left the port yet.
    fn clear(&mut self) -> io::Result<()>;
}

#[cfg(feature = "serial")]
mod port {
    use super::*;
    use std::io::{Read, Write};

    pub struct SerialRead(pub Box<dyn serialport::SerialPort>);
    pub struct SerialWrite(pub Box<dyn serialport::SerialPort>);

    impl WireRead for SerialRead {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.read(buf) {
                Ok(0) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "serial port closed")),
                Ok(n) => Ok(n),
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                                   | io::ErrorKind::Interrupted) => Ok(0),
                Err(e) => Err(e),
            }
        }
    }

    impl Wire for SerialWrite {
        fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
            self.0.write_all(b)?;
            Ok(())
        }
        fn queued(&mut self) -> io::Result<usize> {
            self.0.bytes_to_write().map(|n| n as usize).map_err(io::Error::other)
        }
        fn clear(&mut self) -> io::Result<()> {
            self.0.clear(serialport::ClearBuffer::Output).map_err(io::Error::other)
        }
    }

    /// Open `path` at 115200 8N1, no flow control, DTR set and RTS clear.
    pub fn open(path: &str) -> io::Result<(Box<dyn WireRead>, Box<dyn Wire>)> {
        let mut p = serialport::new(path, BAUD)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_millis(20))
            .open()
            .map_err(|e| io::Error::other(format!("{path}: {e}")))?;
        let _ = p.write_data_terminal_ready(true);
        let _ = p.write_request_to_send(false);
        let r = p.try_clone().map_err(|e| io::Error::other(format!("{path}: {e}")))?;
        Ok((Box::new(SerialRead(r)), Box::new(SerialWrite(p))))
    }
}

/// Open serial port `path` at 115200 8N1, no flow control, DTR set and RTS clear: a USB
/// device driven directly for a `usb:` name (see [`crate::usb`]), else the system's port.
pub fn open_port(path: &str) -> io::Result<(Box<dyn WireRead>, Box<dyn Wire>)> {
    if crate::usb::is_usb_name(path) {
        let p = std::sync::Arc::new(crate::usb::serial::Port::open(path, BAUD)?);
        p.set_dtr(true)?;
        return crate::usb::serial::wires(p);
    }
    #[cfg(feature = "serial")]
    {
        port::open(path)
    }
    #[cfg(not(feature = "serial"))]
    Err(io::Error::new(io::ErrorKind::Unsupported, format!("{path}: name the radio's USB device (usb:VVVV:PPPP)")))
}

/// The serial ports present: (name, description). With a registered USB host (Android) the
/// USB serial devices it sees (`usb:` names) come first.
pub fn list_ports() -> Vec<(String, String)> {
    let mut v = usb_ports();
    v.extend(system_ports());
    v
}

/// The USB serial devices of a registered host (none without one).
pub fn usb_ports() -> Vec<(String, String)> {
    if !crate::usb::host_registered() {
        return Vec::new();
    }
    crate::usb::list().into_iter().filter(|d| d.is_serial()).map(|d| (d.name(), d.describe())).collect()
}

#[cfg(not(feature = "serial"))]
fn system_ports() -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(feature = "serial")]
fn system_ports() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let d = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => {
                    let what = u.product.or(u.manufacturer).unwrap_or_default();
                    format!("USB {:04x}:{:04x}{}{}", u.vid, u.pid, if what.is_empty() { "" } else { " " }, what)
                }
                serialport::SerialPortType::PciPort => "PCI".into(),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                serialport::SerialPortType::Unknown => String::new(),
            };
            (p.port_name, d)
        })
        .collect();
    v.sort();
    v
}

/// What a CAT query found: the radio's answers to `ID;`, `FA;`, `MD;` and `IF;` (its
/// frequency from `IF` when `FA` gave none); a radio that answers without `ID` says so.
pub fn describe_replies(replies: &[String]) -> Option<String> {
    let mut parts = Vec::new();
    let (mut id, mut fa, mut if_seen, mut ifr) = (false, false, false, None);
    for r in replies {
        if let Some(i) = r.strip_prefix("ID") {
            parts.push(format!("ID {i}"));
            id = true;
        } else if let Some(f) = r.strip_prefix("FA") {
            if let Ok(hz) = f.trim().parse::<u64>() {
                parts.push(format!("VFO A {:.6} MHz", hz as f64 / 1e6));
                fa = true;
            }
        } else if let Some(m) = r.strip_prefix("MD") {
            let name = match m.trim() {
                "1" => "LSB",
                "2" => "USB",
                "3" => "CW",
                "4" => "FM",
                "5" => "AM",
                o => o,
            };
            parts.push(format!("mode {name}"));
        } else if let Some(i) = r.strip_prefix("IF") {
            if_seen = true;
            ifr = i.get(..11).and_then(|f| f.parse::<u64>().ok());
        }
    }
    if !fa {
        match ifr {
            Some(hz) => parts.push(format!("frequency {:.6} MHz (IF)", hz as f64 / 1e6)),
            None if if_seen => parts.push("IF status".into()),
            None => {}
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut d = parts.join(", ");
    if !id {
        d += " (no reply to ID;)";
    }
    Some(d)
}

/// Whether the replies end a query (the `IF` status is its last).
fn query_done(replies: &[String]) -> bool {
    replies.iter().any(|r| r.starts_with("IF"))
}

/// Ask the radio on `rd` / `wr` for its ID, frequency, mode and status (the receive stream
/// stopped first); its replies within `wait` s.
pub fn query_wires(rd: &mut dyn WireRead, wr: &mut dyn Wire, wait: f64) -> io::Result<Vec<String>> {
    wr.write_all(b";UA0;")?;
    let mut p = Parser::new();
    let (mut audio, mut replies) = (Vec::new(), Vec::new());
    let mut buf = [0u8; 1024];
    let quiet_until = now() + 0.1;
    while now() < quiet_until {
        let n = rd.read(&mut buf)?;
        p.feed(&buf[..n], &mut audio, &mut Vec::new());
    }
    wr.write_all(format!(";{QUERY}").as_bytes())?;
    let end = now() + wait;
    while now() < end {
        let n = rd.read(&mut buf)?;
        p.feed(&buf[..n], &mut audio, &mut replies);
        if query_done(&replies) {
            break;
        }
    }
    Ok(replies)
}

/// A line saying what the radio on `name` answered to [`QUERY`].
pub fn describe_query(name: &str, r: &[String]) -> io::Result<String> {
    match describe_replies(r) {
        Some(d) => Ok(format!("{name}: the (tr)uSDX answered: {d}")),
        None if r.is_empty() => Err(io::Error::other(format!("{name}: no answer to {QUERY}"))),
        None => Err(io::Error::other(format!("{name}: unexpected answer {r:?}"))),
    }
}

/// Open `path`, ask the radio for its ID, frequency, mode and status; a line saying what it
/// answered.
pub fn query(path: &str) -> io::Result<String> {
    let (mut rd, mut wr) = open_port(path)?;
    let r = query_wires(rd.as_mut(), wr.as_mut(), QUERY_WAIT)?;
    describe_query(path, &r)
}

/// Key the radio on `wr` for `secs` s with silence, then unkey it.
pub fn key_wires(wr: &mut dyn Wire, secs: f64) -> io::Result<()> {
    wr.write_all(b";UA0;;TX0;")?;
    let n = (secs * TX_RATE as f64) as usize;
    let block = vec![SILENCE; TX_RATE as usize / 50];
    let mut sent = 0;
    let t0 = now();
    while sent < n {
        let k = block.len().min(n - sent);
        wr.write_all(&block[..k])?;
        sent += k;
        sleep_until(t0 + sent as f64 / TX_RATE as f64 - 0.04);
    }
    let end = now() + UNKEY_WAIT + 0.1;
    while wr.queued()? > 0 && now() < end {
        thread::sleep(Duration::from_millis(2));
    }
    wr.write_all(b";RX;")
}

/// Open `path` and key the radio for `secs` s with silence (no RF in SSB).
pub fn key_test(path: &str, secs: f64) -> io::Result<String> {
    let (_rd, mut wr) = open_port(path)?;
    key_wires(wr.as_mut(), secs)?;
    Ok(format!("{path}: keyed by CAT (TX0) for {secs} s with silence, then RX"))
}

#[derive(Debug, Clone)]
pub struct Options {
    /// The radio's speaker on while streaming (`UA1`; else `UA2`).
    pub speaker: bool,
    /// The serial queue in front of the line, s (the output's device queue).
    pub tlength: f64,
    /// The receive resampler moves toward the measured rate at most this fraction per second.
    pub rate_slew: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { speaker: false, tlength: 0.04, rate_slew: RATE_SLEW }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    /// Not keyed; the writer sends nothing.
    Idle,
    /// Keyed: the writer streams samples.
    Keyed,
    /// Being unkeyed: the writer sends nothing, the queue drains.
    Draining,
}

struct Tx {
    wire: Box<dyn Wire>,
    state: TxState,
    res: Resampler,
    /// Bytes written since keying (the silence in front included).
    sent: u64,
    /// `sent` once the last sound so far is written.
    last_sound: u64,
    filled: bool,
    failed: bool,
    /// Bytes written since keying, the keying command included (what has left the port is
    /// this less the queue).
    line: u64,
    /// The line's byte rate measured, and the one this transmission is resampled to.
    meter: RateMeter,
    rate: f64,
    logged_rate: Option<(f64, f64)>,
}

struct Rx {
    parser: Parser,
    res: Resampler,
    /// Wall time of the last sample byte.
    last_audio: Option<f64>,
    /// Wall time up to which the input holds samples (None: before the first).
    covered: Option<f64>,
    /// The last stamp handed to the input.
    stamp: f64,
    /// When the stream was last asked for.
    asked: f64,
    replies: VecDeque<String>,
    restarts: u32,
    /// Sample bytes received (the rate meter's count).
    stream_bytes: u64,
    /// The radio's sample rate measured, the rate the resampler takes now, the one last logged.
    meter: RateMeter,
    applied: Slewed,
    logged_rate: Option<(f64, f64)>,
    /// The receive level: squares summed over the window begun at `lvl_t0`, its last value
    /// (dB full scale) and when it was last warned of.
    lvl_sum: f64,
    lvl_n: u64,
    lvl_t0: Option<f64>,
    level_db: Option<f64>,
    level_warned: Option<f64>,
}

struct Inner {
    tx: Mutex<Tx>,
    rx: Mutex<Rx>,
    replied: Condvar,
    input: Arc<Input>,
    opts: Options,
    running: AtomicBool,
    keyed: AtomicBool,
    keying: AtomicBool,
    name: String,
    /// Recent key times (set(true) durations), s.
    key_times: Mutex<VecDeque<f64>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The (tr)uSDX as audio input, audio output and PTT.
pub struct Trusdx {
    inner: Arc<Inner>,
    pub shared: Arc<OutputShared>,
}

impl Trusdx {
    /// Open the radio on serial port `path`, feeding `input`.
        pub fn open(path: &str, opts: Options, input: Arc<Input>) -> io::Result<Trusdx> {
        let (rd, wr) = open_port(path)?;
        Trusdx::with_wires(path, rd, wr, opts, input)
    }

    /// The radio on a given serial port's two sides (a real port or [`sim::Radio`]).
    pub fn with_wires(name: &str, rd: Box<dyn WireRead>, wr: Box<dyn Wire>, opts: Options,
                      input: Arc<Input>) -> io::Result<Trusdx> {
        let inner = Arc::new(Inner {
            tx: Mutex::new(Tx { wire: wr, state: TxState::Idle, res: Resampler::new(RATE, TX_RATE),
                                sent: 0, last_sound: 0, filled: false, failed: false, line: 0,
                                meter: RateMeter::new(TX_RATE as f64), rate: TX_RATE as f64,
                                logged_rate: None }),
            rx: Mutex::new(Rx { parser: Parser::new(), res: rx_resampler(),
                                last_audio: None, covered: None, stamp: 0.0, asked: now(),
                                replies: VecDeque::new(), restarts: 0, stream_bytes: 0,
                                meter: RateMeter::new(RX_RATE as f64),
                                applied: Slewed::new(RX_RATE as f64, opts.rate_slew),
                                logged_rate: None, lvl_sum: 0.0, lvl_n: 0, lvl_t0: None,
                                level_db: None, level_warned: None }),
            replied: Condvar::new(),
            input,
            opts: opts.clone(),
            running: AtomicBool::new(true),
            keyed: AtomicBool::new(false),
            keying: AtomicBool::new(false),
            name: name.to_string(),
            key_times: Mutex::new(VecDeque::new()),
        });
        inner.listen(true)?;
        {
            let i = inner.clone();
            let mut rd = rd;
            thread::Builder::new().name("verityrf-trusdx-rx".into()).spawn(move || i.reader(rd.as_mut()))?;
        }
        {
            let w = Arc::downgrade(&inner);
            thread::Builder::new().name("verityrf-trusdx-tick".into()).spawn(move || {
                let t0 = now();
                for k in 1u64.. {
                    sleep_until(t0 + k as f64 * TICK);
                    let Some(i) = w.upgrade() else { return };
                    if !i.running.load(Ordering::SeqCst) {
                        return;
                    }
                    i.tick();
                }
            })?;
        }
        let shared = OutputShared::new(opts.tlength, CHUNK, None);
        let i = inner.clone();
        spawn_clock_writer(shared.clone(), Some(Box::new(move |x: &[f32]| i.write_chunk(x))));
        if !shared.wait_started(2.0) {
            return Err(io::Error::other("(tr)uSDX writer did not start"));
        }
        log::info!("(tr)uSDX on {name}: receive {RX_RATE} S/s, transmit {TX_RATE} S/s, queue {:.0} ms{}",
                   opts.tlength * 1e3, if opts.speaker { ", speaker on" } else { "" });
        Ok(Trusdx { inner, shared })
    }

    /// The PTT that keys the radio by CAT: keyed `lead` s (plus the serial queue and a chunk)
    /// before the audio, released `tail` s after it.
    pub fn ptt(&self, lead: f64, tail: f64) -> TrusdxPtt {
        TrusdxPtt { inner: self.inner.clone(), lead, tail }
    }

    /// The CAT replies received since the last call.
    pub fn replies(&self) -> Vec<String> {
        lock(&self.inner.rx).replies.drain(..).collect()
    }

    /// Send CAT command `cmd` (with its `;`) while unkeyed; the replies within `wait` s.
    pub fn command(&self, cmd: &str, wait: f64) -> io::Result<Vec<String>> {
        self.inner.command(cmd, wait, |_| false)
    }

    /// Ask the radio for its ID, frequency, mode and status ([`QUERY`]) while it streams; a
    /// line saying what it answered.
    pub fn query(&self) -> io::Result<String> {
        self.inner.query()
    }

    /// Stream restarts so far (a stream quiet for RESTART s asked for again).
    pub fn restarts(&self) -> u32 {
        lock(&self.inner.rx).restarts
    }

    /// The radio's receive sample rate measured, S/s (None until [`rate::MIN_SPAN`] s of
    /// stream).
    pub fn measured_rate(&self) -> Option<f64> {
        lock(&self.inner.rx).meter.rate()
    }

    /// The receive sample rate the resampler takes now, S/s.
    pub fn applied_rate(&self) -> f64 {
        lock(&self.inner.rx).applied.now
    }

    /// The line's transmit byte rate measured, B/s (None until [`rate::MIN_SPAN`] s keyed).
    pub fn measured_tx_rate(&self) -> Option<f64> {
        lock(&self.inner.tx).meter.rate()
    }

    /// The receive level over the last [`LEVEL_WINDOW`] s of stream, RMS dB full scale.
    pub fn receive_level_db(&self) -> Option<f64> {
        lock(&self.inner.rx).level_db
    }

    /// Unkey, stop the receive stream and the threads.
    pub fn close(&self) {
        let i = &self.inner;
        let _ = i.unkey();
        i.running.store(false, Ordering::SeqCst);
        self.shared.stop();
        if let Err(e) = i.send(b";RX;UA0;") {
            log::warn!("(tr)uSDX: could not stop the stream: {e}");
        }
    }
}

impl Drop for Trusdx {
    fn drop(&mut self) {
        if self.inner.running.load(Ordering::SeqCst) {
            self.close();
        }
    }
}

impl Inner {
    fn send(&self, b: &[u8]) -> io::Result<()> {
        let mut tx = lock(&self.tx);
        let r = tx.wire.write_all(b);
        if let Err(e) = &r {
            log::error!("(tr)uSDX {}: write failed: {e}", self.name);
            tx.failed = true;
        }
        r
    }

    /// Send CAT command `cmd` while unkeyed; the replies within `wait` s, or once `done`
    /// says they are all in.
    fn command(&self, cmd: &str, wait: f64, done: impl Fn(&[String]) -> bool) -> io::Result<Vec<String>> {
        if self.keyed.load(Ordering::SeqCst) || self.keying.load(Ordering::SeqCst) {
            return Err(io::Error::other("the radio is keyed"));
        }
        lock(&self.rx).replies.clear();
        self.send(cmd.as_bytes())?;
        let end = now() + wait;
        let mut rx = lock(&self.rx);
        while now() < end && !done(rx.replies.make_contiguous()) {
            rx = self.replied.wait_timeout(rx, Duration::from_secs_f64((end - now()).max(0.001)))
                .unwrap_or_else(|e| e.into_inner()).0;
        }
        Ok(rx.replies.drain(..).collect())
    }

    /// [`QUERY`] while streaming, described.
    fn query(&self) -> io::Result<String> {
        let r = self.command(QUERY, QUERY_WAIT, query_done)?;
        describe_query(&self.name, &r)
    }

    /// Ask for the receive stream (`;RX;` first with `unkey`).
    fn listen(&self, unkey: bool) -> io::Result<()> {
        {
            let mut rx = lock(&self.rx);
            rx.parser = Parser::new();
            rx.res = rx_resampler_at(rx.applied.now);
            rx.asked = now();
            rx.meter.end();
        }
        let ua: &[u8] = if self.opts.speaker { b"UA1;" } else { b"UA2;" };
        let mut cmd = if unkey { b";RX;".to_vec() } else { b";".to_vec() };
        cmd.extend_from_slice(ua);
        self.send(&cmd)
    }

    fn reader(&self, rd: &mut dyn WireRead) {
        let mut buf = vec![0u8; 4096];
        let (mut audio, mut replies) = (Vec::new(), Vec::new());
        while self.running.load(Ordering::SeqCst) {
            let n = match rd.read(&mut buf) {
                Ok(n) => n,
                Err(e) => {
                    log::error!("(tr)uSDX {}: read failed: {e}", self.name);
                    self.input.set_alive(false);
                    return;
                }
            };
            if n == 0 {
                continue;
            }
            let t = now();
            audio.clear();
            replies.clear();
            let mut rx = lock(&self.rx);
            rx.parser.feed(&buf[..n], &mut audio, &mut replies);
            if !replies.is_empty() {
                for r in replies.drain(..) {
                    log::debug!("(tr)uSDX: {r};");
                    rx.replies.push_back(r);
                }
                while rx.replies.len() > REPLIES_KEEP {
                    rx.replies.pop_front();
                }
                self.replied.notify_all();
            }
            if audio.is_empty() || self.keyed.load(Ordering::SeqCst) {
                continue;
            }
            let gap = rx.last_audio.is_none_or(|la| t - la > GAP);
            self.measure(&mut rx, &audio, t, gap);
            let x: Vec<f64> = audio.iter().map(|&b| level(b) as f64).collect();
            let lag = rx.res.delay();
            let y: Vec<f32> = rx.res.process(&x).into_iter().map(|v| v as f32).collect();
            rx.last_audio = Some(t);
            self.data(&mut rx, &y, t - lag, gap);
        }
    }

    /// Sample bytes `audio` that arrived at `t` (after a pause with `gap`): the rate measured
    /// and the resampler moved toward it, the level measured.
    fn measure(&self, rx: &mut Rx, audio: &[u8], t: f64, gap: bool) {
        let late = audio.len() as f64 > LATE_READ * RX_RATE as f64;
        if gap || late {
            rx.meter.end();
        }
        rx.stream_bytes += audio.len() as u64;
        let n = rx.stream_bytes;
        if !late {
            rx.meter.add(n, t);
        }
        let measured = rx.meter.rate();
        if let Some(r) = measured {
            if log_rate(r, rx.meter.span(), t, rx.logged_rate) {
                log::info!("(tr)uSDX {}: receive stream at {r:.1} S/s ({:+.0} ppm)", self.name,
                           (r / RX_RATE as f64 - 1.0) * 1e6);
                rx.logged_rate = Some((r, t));
            }
        }
        let before = rx.applied.now;
        let now_rate = rx.applied.toward(measured.unwrap_or(RX_RATE as f64), t);
        if now_rate != before {
            rx.res.set_rates(now_rate, RATE as f64);
        }
        rx.lvl_sum += audio.iter().map(|&b| (level(b) as f64).powi(2)).sum::<f64>();
        rx.lvl_n += audio.len() as u64;
        let t0 = *rx.lvl_t0.get_or_insert(t);
        if t - t0 >= LEVEL_WINDOW {
            let db = 10.0 * (rx.lvl_sum / rx.lvl_n.max(1) as f64).max(1e-12).log10();
            rx.level_db = Some(db);
            (rx.lvl_sum, rx.lvl_n, rx.lvl_t0) = (0.0, 0, None);
            if db < LOW_LEVEL_DB && rx.level_warned.is_none_or(|w| t - w >= LEVEL_WARN_EVERY) {
                rx.level_warned = Some(t);
                log::warn!("(tr)uSDX {}: {}", self.name, low_level_hint(db));
            }
        }
    }

    /// Samples `y` whose last one arrived at `t`; after a pause (`gap`), silence first up to
    /// their start.
    fn data(&self, rx: &mut Rx, y: &[f32], t: f64, gap: bool) {
        let dur = y.len() as f64 / RATE as f64;
        let start = t - dur;
        if gap {
            if let Some(c) = rx.covered {
                let n = ((start - c) * RATE as f64).round() as i64;
                if n > 0 {
                    self.feed(rx, &vec![0.0; n as usize], t);
                }
            }
        }
        if rx.covered.is_none() {
            rx.covered = Some(start);
        }
        if !y.is_empty() {
            self.feed(rx, y, t);
        }
    }

    fn feed(&self, rx: &mut Rx, x: &[f32], stamp: f64) {
        let s = stamp.max(rx.stamp);
        rx.stamp = s;
        self.input.feed_at(x, s);
        if let Some(c) = rx.covered.as_mut() {
            *c += x.len() as f64 / RATE as f64;
        }
    }

    /// Every TICK: silence into the input while the radio sends no samples; the stream asked
    /// for again when it stalled.
    fn tick(&self) {
        let t = now();
        let keyed = self.keyed.load(Ordering::SeqCst) || self.keying.load(Ordering::SeqCst);
        let mut rx = lock(&self.rx);
        let quiet = rx.last_audio.is_none_or(|la| t - la > FILL_AFTER);
        let alive = keyed || rx.last_audio.is_some_and(|la| t - la < NO_RADIO);
        if quiet && alive {
            if let Some(c) = rx.covered {
                let n = ((t - FILL_LAG - c) * RATE as f64) as i64;
                if n > 0 {
                    self.feed(&mut rx, &vec![0.0; n as usize], t);
                }
            } else if keyed {
                rx.covered = Some(t - FILL_LAG);
            }
        }
        let stalled = !keyed && rx.last_audio.is_none_or(|la| t - la > RESTART) && t - rx.asked > RESTART;
        let failed = lock(&self.tx).failed;
        drop(rx);
        if stalled && !failed && self.running.load(Ordering::SeqCst) {
            let mut rx = lock(&self.rx);
            rx.restarts += 1;
            let n = rx.restarts;
            drop(rx);
            if n.is_power_of_two() {
                log::info!("(tr)uSDX {}: no receive audio for {RESTART} s, asking for the stream again ({n} times)", self.name);
            }
            let _ = self.listen(true);
        }
    }

    /// The writer's chunk at the stream rate: while keyed, resampled and written.
    fn write_chunk(&self, x: &[f32]) {
        let mut tx = lock(&self.tx);
        if tx.state != TxState::Keyed || tx.failed {
            return;
        }
        // the queue right after a write: the last byte written (the input `delay` before the
        // chunk's end) leaves the line `tlength - delay` later
        let target = ((self.opts.tlength - tx.res.delay()) * tx.rate) as i64;
        let slack = (QUEUE_SLACK * tx.rate) as i64;
        let xs: Vec<f64> = x.iter().map(|&v| v as f64).collect();
        let y = tx.res.process(&xs);
        let loud = x.iter().any(|&v| v != 0.0);
        let mut bytes: Vec<u8> = y.iter().map(|&v| byte(v as f32)).collect();
        let mut out = Vec::with_capacity(bytes.len() + 512);
        if !tx.filled {
            let q = tx.wire.queued().unwrap_or(0) as i64;
            out.resize((target - q - bytes.len() as i64).max(0) as usize, SILENCE);
            tx.filled = true;
        } else if !loud {
            // a silent chunk moves the queue back to its depth
            let after = tx.wire.queued().unwrap_or(0) as i64 + bytes.len() as i64;
            if after < target - slack {
                bytes.resize(bytes.len() + (target - after) as usize, SILENCE);
            } else if after > target + slack {
                let cut = ((after - target) as usize).min(bytes.len());
                bytes.truncate(bytes.len() - cut);
            }
        }
        out.extend_from_slice(&bytes);
        if let Err(e) = tx.wire.write_all(&out) {
            log::error!("(tr)uSDX {}: write failed: {e}", self.name);
            tx.failed = true;
            return;
        }
        tx.sent += out.len() as u64;
        tx.line += out.len() as u64;
        if loud {
            // the resampler's tail of the sound comes with the next chunk
            let lag = (tx.res.delay() * tx.rate).ceil() as u64 + 1;
            tx.last_sound = tx.sent + lag;
        }
        self.measure_line(&mut tx);
    }

    /// The bytes that have left the port so far, against the wall clock (only while some
    /// are queued: an empty queue is not the line's pace).
    fn measure_line(&self, tx: &mut Tx) {
        let Ok(q) = tx.wire.queued() else { return };
        if q == 0 {
            tx.meter.end();
            return;
        }
        let gone = tx.line.saturating_sub(q as u64);
        tx.meter.add(gone, now());
    }

    fn key(&self) -> io::Result<()> {
        if self.keyed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let t0 = now();
        self.keying.store(true, Ordering::SeqCst);
        let r = (|| {
            self.send(b";UA0;")?;
            let mut again = false;
            loop {
                thread::sleep(Duration::from_millis(3));
                let t = now();
                let la = lock(&self.rx).last_audio.unwrap_or(f64::NEG_INFINITY);
                if t - la >= STREAM_IDLE || t - t0 >= KEY_WAIT {
                    break;
                }
                if !again && t - t0 >= KEY_WAIT / 2.0 {
                    again = true;
                    self.send(b";UA0;")?;
                }
            }
            let mut tx = lock(&self.tx);
            const KEY: &[u8] = b";TX0;";
            tx.wire.write_all(KEY)?;
            tx.state = TxState::Keyed;
            tx.meter.end();
            if let Some(r) = tx.meter.rate() {
                let t = now();
                if log_rate(r, RATE_LOG_SPAN, t, tx.logged_rate) {
                    log::info!("(tr)uSDX {}: transmit line at {r:.1} B/s ({:+.0} ppm)", self.name,
                               (r / TX_RATE as f64 - 1.0) * 1e6);
                    tx.logged_rate = Some((r, t));
                }
            }
            tx.rate = tx.meter.rate().unwrap_or(TX_RATE as f64);
            tx.res = tx_resampler_at(tx.rate);
            tx.sent = 0;
            tx.line = KEY.len() as u64;
            tx.last_sound = 0;
            tx.filled = false;
            self.keyed.store(true, Ordering::SeqCst);
            Ok(())
        })();
        self.keying.store(false, Ordering::SeqCst);
        if r.is_ok() {
            let mut k = lock(&self.key_times);
            k.push_back(now() - t0);
            if k.len() > 9 {
                k.pop_front();
            }
        } else {
            lock(&self.tx).failed = true;
        }
        r
    }

    fn unkey(&self) -> io::Result<()> {
        let last = {
            let mut tx = lock(&self.tx);
            if tx.state != TxState::Keyed {
                return Ok(());
            }
            tx.state = TxState::Draining;
            tx.last_sound
        };
        let end = now() + UNKEY_WAIT;
        loop {
            let mut tx = lock(&self.tx);
            let q = tx.wire.queued().unwrap_or(0) as u64;
            let out = tx.sent.saturating_sub(q);
            if q > 0 {
                let gone = tx.line - q.min(tx.line);
                tx.meter.add(gone, now());
            }
            if out >= last || now() >= end {
                if out < last {
                    log::warn!("(tr)uSDX {}: unkeyed with {} sample bytes of sound still queued", self.name, last - out);
                }
                let _ = tx.wire.clear();
                tx.meter.end();
                break;
            }
            drop(tx);
            thread::sleep(Duration::from_millis(1));
        }
        thread::sleep(Duration::from_secs_f64(SETTLE));
        lock(&self.tx).state = TxState::Idle;
        self.keyed.store(false, Ordering::SeqCst);
        self.listen(true)
    }

    /// The median time keying took, s (KEY_WAIT / 2 before the first).
    fn key_time(&self) -> f64 {
        let k = lock(&self.key_times);
        if k.is_empty() {
            return KEY_WAIT / 2.0;
        }
        let mut v: Vec<f64> = k.iter().copied().collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v[v.len() / 2]
    }
}

/// Keys the (tr)uSDX by CAT (`;TX0;` / `;RX;`).
pub struct TrusdxPtt {
    inner: Arc<Inner>,
    lead: f64,
    tail: f64,
}

impl Ptt for TrusdxPtt {
    fn set(&mut self, on: bool) -> io::Result<()> {
        if on { self.inner.key() } else { self.inner.unkey() }
    }
    /// `lead` plus the serial queue and one writer chunk: the writer renders that far ahead,
    /// so the radio is keyed before the chunk holding the first sample is written.
    fn lead(&self) -> f64 {
        self.lead + self.inner.opts.tlength + CHUNK as f64 / RATE as f64
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    /// Keying waits for the receive stream to stop: the median time it took.
    fn latency(&self) -> f64 {
        self.inner.key_time()
    }
    fn describe(&self) -> String {
        format!("(tr)uSDX CAT on {} (lead {:.3} s, keying {:.3} s, tail {:.3} s)", self.inner.name,
                self.lead(), self.latency(), self.tail)
    }
    /// The radio asked for its ID, frequency, mode and status over the open port, with the
    /// receive rate and level measured so far.
    fn check(&mut self) -> io::Result<String> {
        let mut msg = self.inner.query()?;
        let (rate, level) = {
            let rx = lock(&self.inner.rx);
            (rx.meter.rate(), rx.level_db)
        };
        if let Some(r) = rate {
            msg += &format!("; receive {r:.1} S/s");
        }
        if let Some(r) = lock(&self.inner.tx).meter.rate() {
            msg += &format!(", transmit line {r:.1} B/s");
        }
        match level {
            Some(db) if db < LOW_LEVEL_DB => msg += &format!("; {}", low_level_hint(db)),
            Some(db) => msg += &format!("; receive level {db:.1} dBFS RMS"),
            None => {}
        }
        Ok(msg)
    }
}

/// The transmit level at or above which the radio is driven fully enough not to be told.
pub const AMP_LOW: f64 = 0.5;
/// The transmit peak that drives the radio to its full power.
pub const AMP_FULL: f64 = 0.9;

/// What to say about a transmit peak `amp` (HF `modem.amp`) below [`AMP_LOW`]: the radio's
/// output follows the audio's amplitude, so its power goes with the square of it.
pub fn amp_hint(amp: f64) -> Option<String> {
    (amp < AMP_LOW).then(|| format!(
        "modem.amp {amp:.2}: the radio's output follows the audio's amplitude, so this is about {:.0}% \
         of its full power; about {AMP_FULL} drives it fully", 100.0 * (amp / AMP_FULL).powi(2).min(1.0)))
}

/// What to do about a receive level `db` (dB full scale RMS) below [`LOW_LEVEL_DB`].
pub fn low_level_hint(db: f64) -> String {
    format!("receive level {db:.1} dBFS RMS is low: the fastest levels need the band noise near -45 dBFS \
             at 8 bits; raise the radio's receive audio (its volume, RF gain / attenuator and AGC \
             settings) until it is there (audio.input_gain_db does not recover the radio's 8 bits)")
}

#[cfg(test)]
mod tests;
