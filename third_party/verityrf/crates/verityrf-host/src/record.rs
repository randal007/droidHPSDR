//! Recording (`log.record`, `--record`): what the modem hears and sends, in one file per link
//! (`log.record_mode = "session"`) or per run (`"run"`), named
//! `verityrf-YYYYMMDD-HHMMSS[-CALLER-LISTENER].flac` (UTC, the file's first sample). Three
//! channels on the input stream's clock: 1 received audio, 2 transmitted audio (at the input
//! position it plays at), 3 PTT (full scale while keyed); 12 kHz or 48 kHz; FLAC or WAV. Beside
//! each file a `.json` sidecar: the host lines, activity lines, levels per second and the
//! configuration (no token).
//!
//! The audio paths hand their samples to a [`Tap`] (a bounded queue: an event that does not fit
//! is dropped and counted, never waited for); the recorder's own thread lines the streams up,
//! composes the frames, writes, rotates (`log.record_max_mb`: files of a quarter of it, the
//! oldest recordings removed to keep the folder under it; `log.record_max_days`), and stops
//! with an activity warning when the disk falls under `log.record_min_free_mb` or a write fails.
//!
//! [`Live`] is what the status port sees of a running recorder: the folder, the file being
//! written, the listing ([`list`]), a recording opened for download by plain file name
//! ([`open_recording`]) and "rotate now" ([`Live::rotate`]: the file closed and its sidecar
//! written, the next one opened).

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};
use verityrf_audio::output::OutputShared;
use verityrf_audio::record::{Composer, Event, Format, Out, Sink, Tap, CHANNELS, PTT_HIGH};
use verityrf_audio::{Input, RATE};

use crate::config::Config;
use crate::hub::{Hub, HubEvent};

/// Audio held back behind the newest received sample before it is written (transmitted audio
/// and PTT edges for it have arrived by then), input samples.
pub const HOLD: i64 = (0.3 * RATE as f64) as i64;
/// A contiguous run of transmitted audio stays where it started unless the clock maps it this
/// far elsewhere (the output stream broke), input samples.
pub const TX_RESYNC: i64 = (0.25 * RATE as f64) as i64;
/// Session mode: audio kept from before a link starts, s.
pub const PREROLL: f64 = 10.0;
/// Session mode: audio written after a link ends, s.
pub const POSTROLL: f64 = 2.0;
/// Free space is checked this often while writing, s of audio.
pub const FREE_EVERY: f64 = 5.0;
/// Events the tap holds (an RX read is 10 ms: ~20 s of audio and lines).
pub const QUEUE: usize = 4096;
/// Lines kept in one sidecar.
pub const MAX_LINES: usize = 200_000;
/// Lines kept from before a file opens (for its pre-roll).
const LINES_BEFORE: usize = 1000;
/// The smallest file before rotation.
const MIN_FILE: u64 = 1 << 20;
/// Input samples composed per step.
const STEP: i64 = 4800;
/// The longest gap in the received audio written as silence, input samples; a longer one is
/// left out of the file.
pub const MAX_GAP: i64 = 60 * RATE as i64;

/// One file per link or one per run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Session,
    Run,
}

/// What `log.record*` resolve to.
#[derive(Debug, Clone)]
pub struct Settings {
    pub dir: PathBuf,
    /// File names start `{prefix}-` (verityrf, or the stem of a file name given).
    pub prefix: String,
    pub format: Format,
    pub mode: Mode,
    /// 12000 or 48000.
    pub rate: u32,
    /// The folder's recordings are kept under this (0: no cap, no rotation), bytes.
    pub max_bytes: u64,
    /// Recordings older than this are removed (0: kept), days.
    pub max_days: u32,
    /// Recording stops when the disk has less free, bytes.
    pub min_free: u64,
    /// The configuration in the sidecar.
    pub config: Value,
}

static AUTO_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Where `log.record = "auto"` records when set (the app's storage on Android); else
/// `log.dir`/recordings, else the user's data folder's verityrf/recordings.
pub fn set_auto_dir(dir: PathBuf) {
    let _ = AUTO_DIR.set(dir);
}

/// The user's data folder: `$XDG_DATA_HOME` or ~/.local/share (Linux and other Unix),
/// `%LOCALAPPDATA%` (Windows), ~/Library/Application Support (macOS).
fn data_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var("LOCALAPPDATA").or_else(|| var("APPDATA"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    }
}

/// `log.record`'s folder, file-name prefix and the format a file name's extension names.
pub fn resolve(record: &str, log_dir: &str) -> Option<(PathBuf, String, Option<Format>)> {
    let r = record.trim();
    if r.is_empty() || r == "off" {
        return None;
    }
    if r == "auto" {
        let dir = AUTO_DIR.get().cloned()
            .or_else(|| (!log_dir.is_empty()).then(|| PathBuf::from(log_dir).join("recordings")))
            .or_else(|| data_dir().map(|d| d.join("verityrf").join("recordings")))
            .unwrap_or_else(|| PathBuf::from("recordings"));
        return Some((dir, "verityrf".into(), None));
    }
    let p = PathBuf::from(r);
    let ext = p.extension().and_then(|e| e.to_str()).and_then(Format::parse);
    match ext {
        Some(f) => {
            let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let prefix = p.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty())
                .unwrap_or("verityrf").to_string();
            Some((dir, prefix, Some(f)))
        }
        None => Some((p, "verityrf".into(), None)),
    }
}

/// The configuration for a sidecar: everything but the status port's token.
pub fn config_summary(c: &Config) -> Value {
    let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
    if let Some(h) = v.get_mut("host").and_then(Value::as_object_mut) {
        h.remove("status_token");
    }
    v
}

impl Settings {
    /// The recording `c` asks for (None: off).
    pub fn from_config(c: &Config) -> Option<Settings> {
        let (dir, prefix, ext) = resolve(&c.log.record, &c.log.dir)?;
        let format = ext.or_else(|| Format::parse(&c.log.record_format)).unwrap_or(Format::Flac);
        Some(Settings {
            dir,
            prefix,
            format,
            mode: if c.log.record_mode == "run" { Mode::Run } else { Mode::Session },
            rate: c.log.record_rate,
            max_bytes: c.log.record_max_mb.saturating_mul(1 << 20),
            max_days: c.log.record_max_days,
            min_free: c.log.record_min_free_mb.saturating_mul(1 << 20),
            config: config_summary(c),
        })
    }
}

/// The file being written, as [`Live`] shows it.
#[derive(Debug, Clone)]
struct Writing {
    name: String,
    start_t: f64,
    samples: u64,
}

/// What a sidecar tells the listing.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
struct SideInfo {
    start_utc: Option<String>,
    duration_s: Option<f64>,
    caller: Option<String>,
    listener: Option<String>,
}

/// A running recorder as others see it: its folder and settings, the file being written, the
/// "rotate now" requests.
pub struct Live {
    pub dir: PathBuf,
    pub prefix: String,
    pub format: Format,
    pub mode: Mode,
    pub rate: u32,
    writing: Mutex<Option<Writing>>,
    stopped: AtomicBool,
    /// Rotations asked for; the recorder's thread answers each in `done`.
    asked: AtomicU64,
    done: Mutex<(u64, Result<String, String>)>,
    done_cv: Condvar,
    /// Sidecars read for the listing: name -> (size, modified, what it says).
    sides: Mutex<std::collections::HashMap<String, (u64, std::time::SystemTime, SideInfo)>>,
}

/// How long [`Live::rotate`] waits for the recorder's thread.
pub const ROTATE_WAIT: Duration = Duration::from_secs(5);

impl Live {
    pub fn new(s: &Settings) -> Live {
        Live { dir: s.dir.clone(), prefix: s.prefix.clone(), format: s.format, mode: s.mode, rate: s.rate,
               writing: Mutex::new(None), stopped: AtomicBool::new(false), asked: AtomicU64::new(0),
               done: Mutex::new((0, Ok(String::new()))), done_cv: Condvar::new(), sides: Mutex::default() }
    }

    /// The name of the file being written (None: none).
    pub fn writing(&self) -> Option<String> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.name.clone())
    }

    /// Recording ended for this run (the disk or a write failed).
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn set_writing(&self, w: Option<Writing>) {
        *self.writing.lock().unwrap_or_else(|e| e.into_inner()) = w;
    }

    fn set_samples(&self, n: u64) {
        if let Some(w) = self.writing.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            w.samples = n;
        }
    }

    /// Close the file being written (its sidecar written) and open the next one now; Ok: the
    /// closed file's name. Waits up to [`ROTATE_WAIT`] for the recorder's thread.
    pub fn rotate(&self) -> Result<String, String> {
        if self.stopped() {
            return Err("recording has stopped for this run (see the activity log)".into());
        }
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let g = self.done.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = self.done_cv.wait_timeout_while(g, ROTATE_WAIT, |d| d.0 < n)
            .unwrap_or_else(|e| e.into_inner());
        if g.0 < n {
            return Err("the recorder did not answer (is the engine's audio running?)".into());
        }
        g.1.clone()
    }

    /// The rotation asked for last, when it is not answered yet.
    fn pending(&self) -> Option<u64> {
        let n = self.asked.load(Ordering::SeqCst);
        (self.done.lock().unwrap_or_else(|e| e.into_inner()).0 < n).then_some(n)
    }

    fn answer(&self, n: u64, r: Result<String, String>) {
        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = (n, r);
        self.done_cv.notify_all();
    }

    /// What the sidecar `name` says (cached while its size and time stay).
    fn side(&self, name: &str, len: u64, mtime: std::time::SystemTime) -> Option<SideInfo> {
        let mut c = self.sides.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((l, m, i)) = c.get(name) {
            if *l == len && *m == mtime {
                return Some(i.clone());
            }
        }
        let bytes = std::fs::read(self.dir.join(name)).ok()?;
        let info: SideInfo = serde_json::from_slice(&bytes).ok()?;
        if c.len() > 4096 {
            c.clear();
        }
        c.insert(name.to_string(), (len, mtime, info.clone()));
        Some(info)
    }
}

/// `{prefix}-YYYYMMDD-HHMMSS…` as RFC 3339 UTC (the file's first sample, to the second).
pub fn name_time(name: &str, prefix: &str) -> Option<String> {
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    let b = rest.get(..15)?;
    Some(format!("{}-{}-{}T{}:{}:{}Z", &b[0..4], &b[4..6], &b[6..8], &b[9..11], &b[11..13], &b[13..15]))
}

/// The content type of a recording or sidecar by its name.
pub fn content_type(name: &str) -> &'static str {
    if name.ends_with(".flac") {
        "audio/flac"
    } else if name.ends_with(".wav") {
        "audio/wav"
    } else if name.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    }
}

/// What a download of a file still being written gets, in words.
pub const WRITING_NOTE: &str = "still being written: the file as written so far (up to the last few seconds; \
FLAC: its header gives no length yet and the last frame may be cut; WAV: the sizes in its header lag); \
rotate (recording_rotate) to close it first";

/// The folder's recordings, newest first: each audio file with its sidecar (`json`: the name,
/// null while it is written or when missing), and sidecars whose audio is gone.
pub fn list(live: &Live) -> Value {
    let writing = live.writing.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut files: Vec<(String, u64, std::time::SystemTime)> = match std::fs::read_dir(&live.dir) {
        Ok(rd) => rd.flatten().filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            if !is_recording(&name, &live.prefix) {
                return None;
            }
            let m = e.metadata().ok()?;
            m.is_file().then(|| (name, m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
        }).collect(),
        Err(_) => Vec::new(),
    };
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let stem = |n: &str| n.rsplit_once('.').map_or(n, |(a, _)| a).to_string();
    let audio: std::collections::HashSet<String> = files.iter().filter(|f| !f.0.ends_with(".json"))
        .map(|f| stem(&f.0)).collect();
    let jsons: std::collections::HashMap<String, (u64, std::time::SystemTime)> = files.iter()
        .filter(|f| f.0.ends_with(".json")).map(|f| (stem(&f.0), (f.1, f.2))).collect();
    let mut out = Vec::new();
    let mut total = 0u64;
    for (name, len, mtime) in &files {
        total += len;
        let st = stem(name);
        let is_json = name.ends_with(".json");
        if is_json && audio.contains(&st) {
            continue;
        }
        let w = writing.as_ref().filter(|w| w.name == *name);
        let side = if is_json {
            live.side(name, *len, *mtime)
        } else {
            jsons.get(&st).and_then(|(l, m)| live.side(&format!("{st}.json"), *l, *m))
        };
        let side_name = (!is_json && jsons.contains_key(&st)).then(|| format!("{st}.json"));
        let side_size = jsons.get(&st).map(|j| j.0);
        let duration = match (w, &side) {
            (Some(w), _) => Some((w.samples as f64 / live.rate as f64 * 10.0).round() / 10.0),
            (None, Some(s)) => s.duration_s,
            _ => None,
        };
        let start = side.as_ref().and_then(|s| s.start_utc.clone())
            .or_else(|| w.map(|w| iso(w.start_t)))
            .or_else(|| name_time(name, &live.prefix));
        let modified = mtime.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        out.push(json!({
            "name": name,
            "kind": if is_json { "sidecar" } else { "audio" },
            "type": content_type(name),
            "size": len,
            "modified": (modified * 1000.0).round() / 1000.0,
            "start_utc": start,
            "duration_s": duration,
            "caller": side.as_ref().and_then(|s| s.caller.clone()),
            "listener": side.as_ref().and_then(|s| s.listener.clone()),
            "writing": w.is_some(),
            "json": if is_json { None } else { side_name },
            "json_size": if is_json { None } else { side_size },
        }));
    }
    json!({
        "enabled": true,
        "dir": live.dir.display().to_string(),
        "prefix": live.prefix,
        "format": live.format.ext(),
        "mode": if live.mode == Mode::Session { "session" } else { "run" },
        "rate": live.rate,
        "writing": writing.map(|w| w.name),
        "stopped": live.stopped(),
        "total_bytes": total,
        "files": out,
        "writing_note": WRITING_NOTE,
    })
}

/// A recording or sidecar opened for download.
pub struct Opened {
    pub file: std::fs::File,
    /// Its length when opened (a file being written: what is written so far), bytes.
    pub len: u64,
    pub ctype: &'static str,
    /// Still being written.
    pub writing: bool,
}

/// Whether `name` is a plain file name (no folder, no `..`, nothing a file system reads as a
/// path or device).
pub fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.contains(['/', '\\', ':', '\0']) && !name.contains("..")
        && !name.starts_with('.')
}

/// Open recording `name` (a plain file name of this recorder's in its folder); Err: the HTTP
/// status and why.
pub fn open_recording(live: &Live, name: &str) -> Result<Opened, (u16, String)> {
    if !plain_name(name) {
        return Err((400, format!("{name:?}: a plain file name from the list is needed (no '/', '\\' or '..')")));
    }
    if !is_recording(name, &live.prefix) {
        return Err((404, format!("{name}: not a recording of this engine ({}-YYYYMMDD-HHMMSS….flac/.wav/.json)",
                                 live.prefix)));
    }
    let path = live.dir.join(name);
    let file = std::fs::File::open(&path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => (404, format!("{name}: no such recording")),
        _ => (500, format!("{name}: {e}")),
    })?;
    let m = file.metadata().map_err(|e| (500, format!("{name}: {e}")))?;
    if !m.is_file() {
        return Err((404, format!("{name}: no such recording")));
    }
    let writing = live.writing().as_deref() == Some(name);
    Ok(Opened { file, len: m.len(), ctype: content_type(name), writing })
}

/// The stream clocks the recorder lines things up on.
pub trait Clock: Send {
    /// The input position output sample `w` plays at (None: not known yet).
    fn out_to_in(&self, w: i64) -> Option<i64>;
    /// The input position at wall time `t`.
    fn pos_at(&self, t: f64) -> i64;
    /// The wall time of input position `pos`.
    fn time_at(&self, pos: i64) -> f64;
}

/// The engine's streams.
pub struct LiveClock {
    pub input: Arc<Input>,
    pub output: Arc<OutputShared>,
}

impl Clock for LiveClock {
    fn out_to_in(&self, w: i64) -> Option<i64> {
        self.output.input_pos(w, &self.input)
    }
    fn pos_at(&self, t: f64) -> i64 {
        self.input.sample_at(t)
    }
    fn time_at(&self, pos: i64) -> f64 {
        self.input.time_of(pos)
    }
}

/// The file system as the recorder uses it.
pub trait Store: Send {
    fn create(&self, path: &Path) -> io::Result<Box<dyn Out>>;
    /// Free space where `dir` is, bytes (None: unknown: not checked).
    fn free(&self, dir: &Path) -> Option<u64>;
}

pub struct Disk;

impl Store for Disk {
    fn create(&self, path: &Path) -> io::Result<Box<dyn Out>> {
        Ok(Box::new(io::BufWriter::with_capacity(256 * 1024, std::fs::File::create(path)?)))
    }
    fn free(&self, dir: &Path) -> Option<u64> {
        verityrf_audio::record::free_space(dir)
    }
}

/// UTC wall time as `YYYYMMDD-HHMMSS`.
pub fn stamp(t: f64) -> String {
    chrono::DateTime::from_timestamp(t.floor() as i64, 0)
        .map(|d| d.format("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_else(|| "00000000-000000".into())
}

/// UTC wall time as RFC 3339 with milliseconds.
fn iso(t: f64) -> String {
    let ms = (t * 1000.0).round() as i64;
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_default()
}

/// A call as part of a file name.
fn file_call(c: &str) -> String {
    c.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' { ch.to_ascii_uppercase() } else { '_' }).collect()
}

/// Whether `name` is one of this prefix's recordings or sidecars.
pub fn is_recording(name: &str, prefix: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix).and_then(|r| r.strip_prefix('-')) else { return false };
    let b = rest.as_bytes();
    let stamp_ok = b.len() > 15 && b[..8].iter().all(u8::is_ascii_digit) && b[8] == b'-'
        && b[9..15].iter().all(u8::is_ascii_digit);
    stamp_ok && [".flac", ".wav", ".json"].iter().any(|e| rest.ends_with(e))
}

/// A line kept for a sidecar.
#[derive(Debug, Clone)]
struct Line {
    pos: i64,
    t: f64,
    source: &'static str,
    kind: String,
    text: String,
}

/// Levels of one second of a file.
#[derive(Debug, Default, Clone)]
struct Acc {
    n: u64,
    rx2: f64,
    rxp: f32,
    tx2: f64,
    txp: f32,
    ptt: u64,
}

fn dbfs(a: f64) -> f64 {
    if a > 1e-10 { (20.0 * a.log10() * 10.0).round() / 10.0 } else { -200.0 }
}

/// The file being written.
struct File {
    path: PathBuf,
    sink: Sink,
    /// Composer output index of its first frame.
    first: u64,
    /// Input position of its first sample.
    start_pos: i64,
    start_t: f64,
    calls: Option<(String, String)>,
    lines: Vec<Line>,
    lines_dropped: u64,
    levels: Vec<[f64; 6]>,
    acc: Acc,
    dropped_at_open: u64,
    late_tx: u64,
    /// Composer output index at which free space is checked next.
    check_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// Session mode between links (frames go to the pre-roll).
    Idle,
    /// Writing.
    Open,
    /// Writing until input position `until` (a link's post-roll).
    Closing(i64),
    /// Recording ended for this run (the disk or a write failed).
    Stopped,
}

/// The recorder's state, fed the tap's events in order (its thread's work; tests drive it
/// directly).
pub struct Core {
    s: Settings,
    clock: Box<dyn Clock>,
    store: Box<dyn Store>,
    comp: Composer,
    /// Input position of composer output 0.
    origin: Option<i64>,
    /// The next input position to compose.
    frontier: i64,
    rx: VecDeque<f32>,
    /// Transmitted audio by input position.
    tx: BTreeMap<i64, Vec<f32>>,
    /// The latest run of contiguous transmitted chunks: (its first output position, the output
    /// position of the next chunk, input position minus output position for the run).
    run: Option<(i64, i64, i64)>,
    /// PTT edges by input position, and the state at the frontier.
    edges: BTreeMap<i64, bool>,
    ptt: bool,
    /// Composer output frames made so far.
    made: u64,
    /// Session mode, idle: the latest frames (interleaved) and the output index of the first.
    pre: VecDeque<i16>,
    pre_first: u64,
    before: VecDeque<Line>,
    state: State,
    file: Option<File>,
    /// Events the tap dropped (as last told).
    pub dropped: u64,
    late_tx: u64,
    /// Warnings for the activity log, taken by [`Core::take_warnings`].
    warnings: Vec<String>,
    /// Files closed (final paths), for tests and the log.
    pub closed: Vec<PathBuf>,
    live: Arc<Live>,
}

impl Core {
    pub fn new(s: Settings, clock: Box<dyn Clock>, store: Box<dyn Store>) -> Core {
        let comp = Composer::new(s.rate);
        let state = if s.mode == Mode::Session { State::Idle } else { State::Open };
        let live = Arc::new(Live::new(&s));
        Core { s, clock, store, comp, origin: None, frontier: 0, rx: VecDeque::new(), tx: BTreeMap::new(), run: None,
               edges: BTreeMap::new(), ptt: false, made: 0, pre: VecDeque::new(), pre_first: 0,
               before: VecDeque::new(), state, file: None, dropped: 0, late_tx: 0, warnings: Vec::new(),
               closed: Vec::new(), live }
    }

    /// What the status port sees of this recorder.
    pub fn live(&self) -> Arc<Live> {
        self.live.clone()
    }

    /// Close the open file (its sidecar written) and open the next at the next frame; Ok: the
    /// closed file's name.
    pub fn rotate(&mut self) -> Result<String, String> {
        if self.state == State::Stopped {
            return Err("recording has stopped for this run (see the activity log)".into());
        }
        let Some(f) = self.file.as_ref() else {
            return Err(match self.s.mode {
                Mode::Session => "no file is being written: between links nothing is (each link's file is closed when it ends)",
                Mode::Run => "no file is being written yet (no audio has arrived)",
            }.into());
        };
        let calls = f.calls.clone();
        let next = self.made;
        let n = self.closed.len();
        self.close();
        let closed = self.closed.get(n).and_then(|p| p.file_name()).and_then(|s| s.to_str())
            .unwrap_or_default().to_string();
        if self.state == State::Stopped {
            return Err(format!("{closed}: closed, but recording has stopped (see the activity log)"));
        }
        if self.open(next) {
            if let Some(nf) = self.file.as_mut() {
                nf.calls = calls;
            }
        }
        Ok(closed)
    }

    pub fn settings(&self) -> &Settings {
        &self.s
    }

    pub fn stopped(&self) -> bool {
        self.state == State::Stopped
    }

    /// The open file's path.
    pub fn current(&self) -> Option<&Path> {
        self.file.as_ref().map(|f| f.path.as_path())
    }

    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    fn step(&self) -> i64 {
        self.comp.step() as i64
    }

    /// Input position of composer output `k`.
    fn pos_of(&self, k: u64) -> i64 {
        self.origin.unwrap_or(0) + k as i64 * self.step()
    }

    fn rx_end(&self) -> i64 {
        self.frontier + self.rx.len() as i64
    }

    pub fn handle(&mut self, e: Event) {
        match e {
            Event::Rx { pos, x } => {
                if self.origin.is_none() {
                    self.origin = Some(pos);
                    self.frontier = pos;
                }
                let end = self.rx_end();
                if pos > end {
                    // events dropped, or the input dead meanwhile (it is not tapped then):
                    // silence in their place, up to MAX_GAP; past it the stretch is left out,
                    // the composer's input positions moved on by it
                    let gap = pos - end;
                    let fill = gap.min(MAX_GAP);
                    self.rx.extend(std::iter::repeat_n(0f32, fill as usize));
                    let skip = (gap - fill) / self.step() * self.step();
                    if skip > 0 {
                        let to = self.rx_end();
                        self.advance(to);
                        self.frontier += skip;
                        self.origin = self.origin.map(|o| o + skip);
                        let end = self.rx_end();
                        if pos > end {
                            self.rx.extend(std::iter::repeat_n(0f32, (pos - end) as usize));
                        }
                    }
                }
                let end = self.rx_end();
                let skip = (end - pos).clamp(0, x.len() as i64) as usize;
                self.rx.extend(&x[skip..]);
                let to = self.rx_end() - HOLD;
                self.advance(to);
            }
            Event::Tx { pos, x } => {
                // a chunk continuing the run plays right after it on the device: it keeps the
                // run's offset (the clock's estimate moves by its jitter between chunks)
                let mapped = self.clock.out_to_in(pos);
                let off = match (self.run, mapped) {
                    (Some((_, next, off)), m) if next == pos
                        && m.is_none_or(|m| (m - (pos + off)).abs() <= TX_RESYNC) => off,
                    (_, Some(m)) => m - pos,
                    (_, None) => {
                        self.late_tx += x.len() as u64;
                        return;
                    }
                };
                let first = match self.run {
                    Some((first, next, o)) if next == pos && o == off => first,
                    _ => pos,
                };
                self.run = Some((first, pos + x.len() as i64, off));
                let p = pos + off;
                if self.origin.is_some() && p + x.len() as i64 <= self.frontier {
                    self.late_tx += x.len() as u64;
                    return;
                }
                if self.origin.is_some() && p < self.frontier {
                    self.late_tx += (self.frontier - p) as u64;
                }
                self.tx.insert(p, x);
            }
            Event::Ptt { pos, on } => {
                // an edge of the latest run's burst goes by that run's offset
                let mapped = self.clock.out_to_in(pos).map(|m| match self.run {
                    Some((first, _, off)) if pos >= first - RATE as i64 / 2
                        && (m - (pos + off)).abs() <= TX_RESYNC => pos + off,
                    _ => m,
                });
                if let Some(p) = mapped {
                    let p = if self.origin.is_some() { p.max(self.frontier) } else { p };
                    self.edges.insert(p, on);
                }
            }
            Event::Line { t, source, kind, text } => self.line(t, source, kind, text),
            Event::Flush => {
                let to = self.rx_end();
                self.advance(to);
            }
        }
    }

    fn line(&mut self, t: f64, source: &'static str, kind: String, text: String) {
        let pos = self.clock.pos_at(t);
        if source == "host" && self.s.mode == Mode::Session {
            let starts = (kind == ">" && text.starts_with("CONNECT "))
                || (kind == "<" && (text == "PENDING" || text.starts_with("CONNECTED ")));
            let ends = kind == "<" && (text == "DISCONNECTED" || text == "CANCELPENDING");
            if starts {
                self.session_start(pos);
            } else if ends && matches!(self.state, State::Open) {
                self.state = State::Closing(pos + (POSTROLL * RATE as f64) as i64);
            }
        }
        if source == "host" && kind == "<" {
            if let (Some(f), Some(rest)) = (self.file.as_mut(), text.strip_prefix("CONNECTED ")) {
                let w: Vec<&str> = rest.split_whitespace().collect();
                if f.calls.is_none() && w.len() >= 2 {
                    f.calls = Some((w[0].to_string(), w[1].to_string()));
                }
            }
        }
        let l = Line { pos, t, source, kind, text };
        match self.file.as_mut() {
            Some(f) if f.lines.len() < MAX_LINES => f.lines.push(l),
            Some(f) => f.lines_dropped += 1,
            None => {
                self.before.push_back(l);
                if self.before.len() > LINES_BEFORE {
                    self.before.pop_front();
                }
            }
        }
    }

    /// A link starts at input position `pos`.
    fn session_start(&mut self, pos: i64) {
        match self.state {
            State::Idle => {
                // the file starts with the pre-roll: what was composed from PREROLL before `pos`
                let from = pos - (PREROLL * RATE as f64) as i64;
                while self.pre.len() >= CHANNELS && self.pos_of(self.pre_first) < from {
                    self.pre.drain(..CHANNELS);
                    self.pre_first += 1;
                }
                let first = self.pre_first;
                let frames: Vec<i16> = self.pre.drain(..).collect();
                self.state = State::Open;
                if self.open(first) {
                    self.write(&frames);
                }
            }
            State::Closing(_) => self.state = State::Open,
            _ => {}
        }
    }

    /// Compose everything up to input position `to`.
    fn advance(&mut self, to: i64) {
        let mut out = Vec::new();
        while self.frontier < to {
            let n = (to - self.frontier).min(STEP) as usize;
            let a = self.frontier;
            let b = a + n as i64;
            let rx: Vec<f32> = self.rx.drain(..n).collect();
            let mut tx = vec![0f32; n];
            let keys: Vec<i64> = self.tx.range(..b).map(|(&k, _)| k).collect();
            for k in keys {
                let seg = &self.tx[&k];
                let e = k + seg.len() as i64;
                for p in k.max(a)..e.min(b) {
                    tx[(p - a) as usize] += seg[(p - k) as usize];
                }
                if e <= b {
                    self.tx.remove(&k);
                }
            }
            let mut ptt = vec![false; n];
            for (i, v) in ptt.iter_mut().enumerate() {
                let p = a + i as i64;
                while let Some((&k, &on)) = self.edges.first_key_value() {
                    if k > p {
                        break;
                    }
                    self.ptt = on;
                    self.edges.remove(&k);
                }
                *v = self.ptt;
            }
            out.clear();
            self.comp.feed(&rx, &tx, &ptt, &mut out);
            self.frontier = b;
            self.emit(&out);
        }
    }

    /// Levels of frames written to `f`, one row per second of the file.
    fn levels(f: &mut File, frames: &[i16], rate: u32) {
        for fr in frames.chunks_exact(CHANNELS) {
            let (r, t) = (fr[0] as f64 / 32767.0, fr[1] as f64 / 32767.0);
            f.acc.rx2 += r * r;
            f.acc.rxp = f.acc.rxp.max(r.abs() as f32);
            f.acc.tx2 += t * t;
            f.acc.txp = f.acc.txp.max(t.abs() as f32);
            f.acc.ptt += (fr[2] != 0) as u64;
            f.acc.n += 1;
            if f.acc.n == rate as u64 {
                let acc = std::mem::take(&mut f.acc);
                let s = f.levels.len() as f64;
                f.levels.push(Self::level_row(s, &acc));
            }
        }
    }

    fn level_row(s: f64, a: &Acc) -> [f64; 6] {
        let n = a.n.max(1) as f64;
        [s, dbfs((a.rx2 / n).sqrt()), dbfs(a.rxp as f64), dbfs((a.tx2 / n).sqrt()), dbfs(a.txp as f64),
         (a.ptt as f64 / n * 1000.0).round() / 1000.0]
    }

    /// Frames just composed (interleaved; the first is output `self.made`).
    fn emit(&mut self, frames: &[i16]) {
        if frames.is_empty() {
            return;
        }
        let n = (frames.len() / CHANNELS) as u64;
        let first = self.made;
        self.made += n;
        match self.state {
            State::Stopped => {}
            State::Idle => {
                self.pre.extend(frames);
                let keep = ((PREROLL + 1.0) * self.s.rate as f64) as usize * CHANNELS;
                let over = self.pre.len().saturating_sub(keep);
                self.pre.drain(..over);
                self.pre_first = self.made - (self.pre.len() / CHANNELS) as u64;
            }
            State::Open | State::Closing(_) => {
                if self.file.is_none() && !self.open(first) {
                    return;
                }
                if let State::Closing(until) = self.state {
                    // the frames up to the post-roll's end, then the file closes
                    let step = self.step();
                    let origin = self.origin.unwrap_or(0);
                    let last = ((until - origin) as f64 / step as f64).ceil().max(0.0) as u64;
                    if last < self.made {
                        let keep = last.saturating_sub(first) as usize * CHANNELS;
                        self.write(&frames[..keep.min(frames.len())]);
                        self.close();
                        if self.state != State::Stopped {
                            self.state = State::Idle;
                            self.pre.clear();
                            let rest = &frames[keep.min(frames.len())..];
                            self.pre.extend(rest);
                            self.pre_first = self.made - (self.pre.len() / CHANNELS) as u64;
                        }
                        return;
                    }
                }
                self.write(frames);
            }
        }
    }

    fn write(&mut self, frames: &[i16]) {
        let rate = self.s.rate;
        let Some(f) = self.file.as_mut() else { return };
        Self::levels(f, frames, rate);
        if let Err(e) = f.sink.write(frames) {
            let p = f.path.display().to_string();
            self.stop(&format!("Recording stopped: writing {p} failed: {e}"));
            return;
        }
        self.live.set_samples(f.sink.samples());
        let written = f.first + f.sink.samples();
        if written >= f.check_at {
            f.check_at = written + (FREE_EVERY * self.s.rate as f64) as u64;
            if let Err(e) = f.sink.checkpoint() {
                let p = f.path.display().to_string();
                self.stop(&format!("Recording stopped: writing {p} failed: {e}"));
                return;
            }
            let free = self.store.free(&self.s.dir);
            if let Some(free) = free {
                if free < self.s.min_free {
                    let msg = format!("Recording stopped: {} MB free on {} (log.record_min_free_mb = {})",
                                      free >> 20, self.s.dir.display(), self.s.min_free >> 20);
                    self.stop(&msg);
                    return;
                }
            }
        }
        let f = self.file.as_ref().unwrap();
        let cap = self.file_cap();
        if f.sink.bytes() >= cap {
            // rotate: the next frame starts a new file (same link)
            let calls = f.calls.clone();
            let next = self.made;
            self.close();
            if self.state != State::Stopped && self.open(next) {
                if let Some(nf) = self.file.as_mut() {
                    nf.calls = calls;
                }
            }
        }
    }

    /// A file's size before it is rotated.
    fn file_cap(&self) -> u64 {
        let wav = if self.s.format == Format::Wav { verityrf_audio::record::wav::MAX_DATA } else { u64::MAX };
        if self.s.max_bytes == 0 { wav } else { (self.s.max_bytes / 4).max(MIN_FILE).min(wav) }
    }

    /// Open a file whose first frame is composer output `first`; false when recording stopped.
    fn open(&mut self, first: u64) -> bool {
        if let Err(e) = std::fs::create_dir_all(&self.s.dir) {
            self.stop(&format!("Recording stopped: {}: {e}", self.s.dir.display()));
            return false;
        }
        self.prune();
        if let Some(free) = self.store.free(&self.s.dir) {
            if free < self.s.min_free {
                let msg = format!("Recording not started: {} MB free on {} (log.record_min_free_mb = {})",
                                  free >> 20, self.s.dir.display(), self.s.min_free >> 20);
                self.stop(&msg);
                return false;
            }
        }
        let start_pos = self.pos_of(first);
        let start_t = self.clock.time_at(start_pos);
        let base = format!("{}-{}", self.s.prefix, stamp(start_t));
        let ext = self.s.format.ext();
        let mut path = self.s.dir.join(format!("{base}.{ext}"));
        let mut k = 2;
        while path.exists() || self.closed.contains(&path) {
            path = self.s.dir.join(format!("{base}_{k}.{ext}"));
            k += 1;
        }
        let sink = self.store.create(&path).and_then(|o| Sink::on(o, self.s.format, self.s.rate));
        let sink = match sink {
            Ok(s) => s,
            Err(e) => {
                self.stop(&format!("Recording stopped: {}: {e}", path.display()));
                return false;
            }
        };
        log::info!("recording to {}", path.display());
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        self.live.set_writing(Some(Writing { name, start_t, samples: 0 }));
        let lines: Vec<Line> = self.before.drain(..).filter(|l| l.pos >= start_pos).collect();
        self.file = Some(File { path, sink, first, start_pos, start_t, calls: None, lines, lines_dropped: 0,
                                levels: Vec::new(), acc: Acc::default(), dropped_at_open: self.dropped,
                                late_tx: self.late_tx, check_at: first });
        true
    }

    /// Finish the open file and write its sidecar.
    fn close(&mut self) {
        let Some(mut f) = self.file.take() else { return };
        self.live.set_writing(None);
        if f.acc.n > 0 {
            let s = f.levels.len() as f64;
            f.levels.push(Self::level_row(s, &f.acc));
        }
        let samples = f.sink.samples();
        let bytes = f.sink.bytes();
        let r = f.sink.finish();
        let mut path = f.path.clone();
        if let (Mode::Session, Some((a, b))) = (self.s.mode, &f.calls) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
            let named = path.with_file_name(format!("{stem}-{}-{}.{}", file_call(a), file_call(b), self.s.format.ext()));
            if !named.exists() && std::fs::rename(&path, &named).is_ok() {
                path = named;
            }
        }
        let secs = samples as f64 / self.s.rate as f64;
        let rel = |l: &Line| ((l.pos - f.start_pos) as f64 / RATE as f64 * 1000.0).round() / 1000.0;
        let host: Vec<Value> = f.lines.iter().filter(|l| l.source == "host")
            .map(|l| json!({"s": rel(l), "utc": iso(l.t), "dir": l.kind, "text": l.text})).collect();
        let activity: Vec<Value> = f.lines.iter().filter(|l| l.source == "activity")
            .map(|l| json!({"s": rel(l), "utc": iso(l.t), "kind": l.kind, "text": l.text})).collect();
        let mut side = json!({
            "file": path.file_name().and_then(|s| s.to_str()).unwrap_or_default(),
            "format": self.s.format.ext(),
            "rate": self.s.rate,
            "channels": ["rx", "tx", "ptt"],
            "ptt_high": PTT_HIGH,
            "start_utc": iso(f.start_t),
            "end_utc": iso(f.start_t + secs),
            "duration_s": (secs * 1000.0).round() / 1000.0,
            "samples": samples,
            "bytes": bytes,
            "stream_position": f.start_pos,
            "stream_rate": RATE,
            "mode": if self.s.mode == Mode::Session { "session" } else { "run" },
            "caller": f.calls.as_ref().map(|c| c.0.clone()),
            "listener": f.calls.as_ref().map(|c| c.1.clone()),
            "dropped_events": self.dropped - f.dropped_at_open,
            "late_tx_samples": self.late_tx - f.late_tx,
            "lines_dropped": f.lines_dropped,
            "config": self.s.config,
            "host": host,
            "activity": activity,
            "levels_columns": ["s", "rx_rms_dbfs", "rx_peak_dbfs", "tx_rms_dbfs", "tx_peak_dbfs", "ptt_fraction"],
            "levels": f.levels,
        });
        crate::build_info::add_to(&mut side);
        let sp = path.with_extension("json");
        let text = serde_json::to_string_pretty(&side).unwrap_or_default();
        let wrote = std::fs::write(&sp, text);
        log::info!("recording {} closed ({secs:.1} s)", path.display());
        self.closed.push(path.clone());
        if let Err(e) = r.and(wrote) {
            self.stop(&format!("Recording stopped: writing {} failed: {e}", path.display()));
            return;
        }
        self.prune();
    }

    /// Remove the oldest recordings until the folder's are under `max_bytes`, and those older
    /// than `max_days`.
    fn prune(&mut self) {
        if self.s.max_bytes == 0 && self.s.max_days == 0 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(&self.s.dir) else { return };
        let open = self.file.as_ref().map(|f| f.path.clone());
        let mut files: Vec<(String, PathBuf, u64, std::time::SystemTime)> = rd.flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                if !is_recording(&name, &self.s.prefix) {
                    return None;
                }
                let m = e.metadata().ok()?;
                Some((name, e.path(), m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
            })
            .collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let open_stem = open.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_os_string());
        let is_open = |p: &Path| open_stem.is_some() && p.file_stem().map(|s| s.to_os_string()) == open_stem;
        let mut total: u64 = files.iter().map(|f| f.2).sum::<u64>()
            + self.file.as_ref().map(|f| f.sink.bytes()).unwrap_or(0)
            - files.iter().filter(|f| is_open(&f.1)).map(|f| f.2).sum::<u64>();
        let max_age = (self.s.max_days > 0).then(|| Duration::from_secs(self.s.max_days as u64 * 86400));
        let now = std::time::SystemTime::now();
        for (_, p, len, mtime) in &files {
            if is_open(p) {
                continue;
            }
            let old = max_age.is_some_and(|a| now.duration_since(*mtime).is_ok_and(|d| d > a));
            let over = self.s.max_bytes > 0 && total > self.s.max_bytes;
            if !(old || over) {
                continue;
            }
            if std::fs::remove_file(p).is_ok() {
                total = total.saturating_sub(*len);
                log::info!("recording removed ({}): {}", if old { "log.record_max_days" } else { "log.record_max_mb" },
                           p.display());
            }
        }
    }

    /// End recording for this run with a warning.
    fn stop(&mut self, why: &str) {
        log::warn!("{why}");
        self.warnings.push(why.to_string());
        self.state = State::Stopped;
        self.live.stopped.store(true, Ordering::SeqCst);
        self.live.set_writing(None);
        if let Some(f) = self.file.take() {
            // keep what was written readable
            let _ = f.sink.finish();
            self.closed.push(f.path);
        }
        self.pre.clear();
        self.rx.clear();
        self.tx.clear();
    }

    /// The end of the run: everything received written, the file closed.
    pub fn finish(&mut self) {
        let to = self.rx_end();
        self.advance(to);
        let mut out = Vec::new();
        self.comp.flush(&mut out);
        self.emit(&out);
        if self.state != State::Stopped {
            self.close();
        }
    }
}

/// The recorder's thread and its tap, for one engine run.
pub struct Recorder {
    tap: Arc<Tap>,
    live: Arc<Live>,
    stop: Arc<AtomicBool>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl Recorder {
    /// Record `input` and `output` (attached to their taps) and `hub`'s lines and activity,
    /// as `s` says, until [`Recorder::stop`].
    pub fn start(s: Settings, input: Arc<Input>, output: Arc<OutputShared>, hub: &Arc<Hub>) -> Recorder {
        let clock = LiveClock { input: input.clone(), output: output.clone() };
        let core = Core::new(s, Box::new(clock), Box::new(Disk));
        let (tap, rx) = Tap::new(QUEUE);
        input.set_tap(tap.clone());
        output.set_tap(tap.clone());
        let t = tap.clone();
        hub.subscribe(move |l| {
            if !t.is_open() || l.dir == "D<" || l.dir == "D>" {
                return;
            }
            t.send(Event::Line { t: l.t, source: "host", kind: l.dir.clone(), text: l.text.clone() });
        });
        let t = tap.clone();
        hub.subscribe_events(move |e| {
            if let HubEvent::Activity(a) = e {
                t.send(Event::Line { t: a.t, source: "activity", kind: a.kind.to_string(), text: a.text.clone() });
            }
        });
        Self::spawn(core, tap, rx, Arc::downgrade(hub))
    }

    /// Run `core` on its own thread over `rx`.
    pub fn spawn(mut core: Core, tap: Arc<Tap>, rx: Receiver<Event>, hub: std::sync::Weak<Hub>) -> Recorder {
        let stop = Arc::new(AtomicBool::new(false));
        let (st, t2) = (stop.clone(), tap.clone());
        let live = core.live();
        let h = std::thread::Builder::new().name("verityrf-record".into()).spawn(move || {
            let mut warned_drops = 0u64;
            let mut last_drop_warn = 0f64;
            let deliver = |ws: Vec<String>| {
                if let Some(h) = hub.upgrade() {
                    for w in ws {
                        h.record_warning(&w);
                    }
                }
            };
            loop {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(e) => core.handle(e),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if st.load(Ordering::SeqCst) {
                    while let Ok(e) = rx.try_recv() {
                        core.handle(e);
                    }
                    break;
                }
                if let Some(n) = core.live.pending() {
                    let r = core.rotate();
                    core.live.answer(n, r);
                }
                core.dropped = t2.dropped();
                let now = verityrf_audio::now();
                if core.dropped > warned_drops && now - last_drop_warn > 60.0 && !core.stopped() {
                    deliver(vec![format!("Recording: {} audio events dropped so far (the recorder fell behind; the gaps are silence)",
                                         core.dropped)]);
                    warned_drops = core.dropped;
                    last_drop_warn = now;
                }
                let ws = core.take_warnings();
                if !ws.is_empty() {
                    deliver(ws);
                }
                if core.stopped() {
                    t2.close();
                }
            }
            core.dropped = t2.dropped();
            core.finish();
            core.live.stopped.store(true, Ordering::SeqCst);
            if let Some(n) = core.live.pending() {
                core.live.answer(n, Err("the engine is stopping".into()));
            }
            deliver(core.take_warnings());
            t2.close();
        }).expect("record thread");
        Recorder { tap, live, stop, handle: Mutex::new(Some(h)) }
    }

    /// What the status port sees of this recorder.
    pub fn live(&self) -> Arc<Live> {
        self.live.clone()
    }

    /// Events dropped so far.
    pub fn dropped(&self) -> u64 {
        self.tap.dropped()
    }

    /// Write out what was received and close the file (waits for the thread).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.tap.close();
        if let Some(h) = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = h.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(stamp(0.0), "19700101-000000");
        assert_eq!(stamp(1_782_000_000.7), "20260621-000000");
        assert!(is_recording("verityrf-20260621-120000.flac", "verityrf"));
        assert!(is_recording("verityrf-20260621-120000-N0CALL-N1CALL.json", "verityrf"));
        assert!(is_recording("verityrf-20260621-120000_2.wav", "verityrf"));
        assert!(!is_recording("verityrf-2026110-120000.flac", "verityrf"));
        assert!(!is_recording("verityrf-20260621-120000.txt", "verityrf"));
        assert!(!is_recording("notes-20260621-120000.flac", "verityrf"));
        assert_eq!(file_call("n0call-1"), "N0CALL-1");
        assert_eq!(file_call("A/B"), "A_B");
    }

    #[test]
    fn resolve_paths() {
        assert!(resolve("", "").is_none());
        assert!(resolve("off", "").is_none());
        let (d, p, f) = resolve("/x/rec", "").unwrap();
        assert_eq!((d, p.as_str(), f), (PathBuf::from("/x/rec"), "verityrf", None));
        let (d, p, f) = resolve("/x/station.WAV", "").unwrap();
        assert_eq!((d, p.as_str(), f), (PathBuf::from("/x"), "station", Some(Format::Wav)));
        let (d, _, f) = resolve("a.flac", "").unwrap();
        assert_eq!((d, f), (PathBuf::from("."), Some(Format::Flac)));
        let (d, _, _) = resolve("auto", "/logs").unwrap();
        assert!(d == PathBuf::from("/logs/recordings") || AUTO_DIR.get().is_some());
    }

    #[test]
    fn summary_has_no_token() {
        let mut c = Config::default();
        c.host.status_token = "s3cret-token".into();
        let v = config_summary(&c);
        assert!(!v.to_string().contains("s3cret-token"));
        assert!(v["host"].get("status_token").is_none());
        assert_eq!(v["host"]["cmd_port"], 8300);
    }
}
