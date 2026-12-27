//! The status port (8320 by default; `host.status_port = 0` turns it off): HTTP with the web
//! interface, a WebSocket (`/ws`) and an event stream (`/events`) of the engine's live feed, and
//! the `/api/…` endpoints (`crate::web`, `crate::webapi`).
//!
//! Server -> client, one JSON object per WebSocket text message (or SSE event / NDJSON line):
//! * `{"type":"hello","version":"VERSION VerityRF HF v4.9.1","config_path":"...","cmd_port":8300,
//!    "status_hz":4,"spectrum_hz":20,"top_hz":4000,"mode":"hf|fm","features":["tune","history","activity","constellation","lights","tune_ptt","ptt_test","amp","input_gain","out_level","web","device_check","tests","fm_busy","drive","recordings","system","rx_audio","rig_panel","logs"],
//!    "activity_path":"..."|null,"new_client":"replace|reject","ui_build":"..",
//!    "app_version":"1.2.3","app_commit":"abc1234"|"","app_target":"x86_64-unknown-linux-gnu"}`
//!    (`version`: the host protocol's `VERSION` answer; `activity_path`: the activity log file;
//!    `new_client`: `host.new_client`; `ui_build`: the build id of the web interface this engine
//!    serves; `app_version` / `app_commit` / `app_target`: this engine's build, its short git
//!    commit (empty: not known) and target triple)
//! * `{"type":"history","t":..,"snr":[[t,dB],..],"link_t0":t|null}` once after `hello`: the S/N
//!   once a second while linked (the last hour), then the last `LOG_KEEP` log messages as
//!   ordinary `log` lines
//! * `{"type":"status","t":..,"state":"idle|connecting|linked","peer":..,"ptt":..,"busy":..,
//!    "bitrate_tx":"(L)  N bps TX"|null,"bitrate_rx":..,"snr":..,"buffer":..,"audio_ok":..,
//!    "cmd_client":..,"data_client":..,"kiss_clients":..,"cmd_peer":"ADDR:PORT"|null,
//!    "data_peer":"ADDR:PORT"|null,"kiss_peers":["ADDR:PORT",..],"mycalls":[..],"listen":..,"bw":..,
//!    "compression":"..","table_set":"pre2027|2027","level_db":..,"floor_db":..,"peak_db":..,"drive":..,
//!    "chat":..,"tx_bytes":..,"rx_bytes":..,"link_t0":t|null,"tuning":..,"mode":"hf|fm","fm_bw":"narrow|wide",
//!    "out_rms_db":..,"out_peak_db":..,"amp":..|null,"input_gain_db":..,"ptt_method":"..",
//!    "fm_busy":"off|low|normal|high"|null,"sense":{"level_db":..|null,"floor_db":..|null,
//!    "busy":..,"vara":..,"energy":..}|null,"offset_hz":..|null,"offset_spread_hz":..|null,
//!    "offset_n":N|null,"offset_frames":N|null,"offset_peer":".."|null,"faults":[..],
//!    "input_alive":..}`
//!   4 times a second;
//!   `input_alive` whether the input has its device (false: no sound device, or it is lost;
//!   the receivers then idle);
//!   `peak_db` is the input's largest sample over the last 0.25 s (dB full scale), `tx_bytes` /
//!   `rx_bytes` the data port's totals since the start, `link_t0` the current link's
//!   CONNECTED time, `cmd_peer` / `data_peer` / `kiss_peers` the connected clients' addresses,
//!   `out_rms_db` / `out_peak_db` the level of the audio sent to the output device over the
//!   last 0.25 s (dB full scale, -200: silence), `amp` the HF transmit amplitude (FM: null),
//!   `input_gain_db` the software input gain, `ptt_method` the config's `ptt.method`,
//!   `ptt_test` whether a PTT test is keying; FM only (else null): `fm_busy` the busy
//!   detection setting and `sense` what the channel sense sees: `level_db` the in-band level
//!   over ~0.25 s (dB full scale; null: digital silence), `floor_db` the in-band level of the
//!   noise reference it learned (null: still learning), `busy` whether it calls the channel
//!   busy under the setting now, `vara` its VARA FM detector (cyclic prefix) and `energy` its
//!   energy detector each on their own (`energy` whatever the setting, `off` included);
//!   HF only (else null; null too while nothing was heard in the last 45 s): `offset_hz` the
//!   other station's frequency offset as this station's receiver measures it (Hz, + : its
//!   signal arrives high; `crate::offset`: the weighted median of the last 8 good frames'
//!   corrections and named control bursts' offsets of the last 45 s, data frames at a good
//!   S/N counting most, moved only when it moves by more than 1 Hz), `offset_spread_hz` their
//!   median absolute deviation from it, `offset_n` / `offset_frames` the samples it is over
//!   and how many are data frames, `offset_peer` the station they came from (null: not known);
//!   `faults` the devices the engine could not open (empty: none; `crate::fault`): each
//!   `{"what":"audio_input|audio_output|audio_monitor|trusdx|digirig|ptt|rig","device":"..",
//!   "error":"not found"|"..","section":"audio|ptt","text":".."}`; while any is listed the
//!   engine runs degraded (no transmit or receive, `audio_ok` false), looks for the devices
//!   every few seconds and restarts once they are all there;
//!   `rig` the radio under Hamlib control (null: none; `verityrf_audio::hamlib::RigState`):
//!   `{"model":3081,"name":"Icom IC-9700","port":"..","ok":bool,"keyed":bool,"error":"..",
//!   "mode_error":".." (the last mode set the radio did not take, "PKTUSB asked, the radio
//!   reads PKTFM"; "" when it took it),
//!   "round_trip_ms":..,"freq_hz":..,"mode":"PKTUSB","width_hz":..,"split":bool|null,
//!   "tx_freq_hz":..|null,"updated":t,"read_only":bool,"can_set_freq":bool,"can_set_mode":bool,
//!   "serve":{"on":bool,"bind":"0.0.0.0:4532","clients":N,"error":".."}|null,..}` (`serve`: the
//!   built-in rigctld server, null when not started) (read every `rig.poll` s, also while keyed, under the rig's read gate)
//! * `{"type":"system","t":..,"every":2,"os":"linux|android|macos|windows","cpus":N,"cpu_pct":..,
//!    "cpu_sys_pct":..,"rss_mb":..,"mem_used_mb":..,"mem_total_mb":..,"rx_lag_s":..,"rx_lag_max_s":..,
//!    "underruns":N,"underruns_1m":N,"late":N,"late_1m":N,"out_lost":N,"out_lost_1m":N,"in_lost":N,
//!    "in_lost_1m":N,"cb_max_ms":..,"unavailable":{"FIELD":"reason",..}}` every 2 s (the last one
//!   replayed to a client that joins; `crate::system`): `cpu_pct` the engine process's CPU over
//!   the last 2 s, % of one core (up to `cpus` × 100), `cpu_sys_pct` the whole machine's, % of
//!   all its cores, `rss_mb` the process's resident memory (Windows: working set), `mem_used_mb`
//!   / `mem_total_mb` the machine's memory in use (total less available) and total, MiB;
//!   `rx_lag_s` how far the receiver ran behind the input at the most over the last 2 s (FM:
//!   the receive loop's unread input; HF: the input that came in while a listening window
//!   worked between two waits, or the idle monitor's longest look) and `rx_lag_max_s` over the
//!   last minute;
//!   `underruns` the output device's underruns (silence played because the writer was late),
//!   `late` the bursts that went out after their requested start, `out_lost` / `in_lost` the
//!   output / input device failures (each reopened), all since the start, with `_1m` the
//!   increase over the last minute; `cb_max_ms` the longest output device callback (a writer
//!   thread: the longest chunk render) over the last 2 s. Each is null where it is not known,
//!   `unavailable` naming why where a platform or backend does not give it (Android: no
//!   `cpu_sys_pct`; desktop cpal backends: no `underruns`)
//! * `{"type":"spectrum","t":..,"hz_per_bin":23.4375,"db":[..]}` 20 times a second (once a
//!   second while the input has no device): the input's 0-4 kHz (FM: 0-6 kHz) power spectrum
//!   (2048-point Hann FFT, dB full scale)
//! * `{"type":"log","t":..,"dir":">"|"<"|"#"|"D>"|"D<"|"K>"|"K<","text":".."}` as lines pass;
//!   `K<` is a KISS broadcast heard (`LEN HEX`: the whole KISS frame as sent to KISS clients)
//! * `{"type":"activity","t":..,"kind":"connect|disconnect|fail|warn|info","text":".."}` each
//!   activity log line as it is made (`activity.rs`: the text is the log file's line without
//!   its timestamp); the last `ACTIVITY_KEEP` are replayed after `history`'s log lines
//! * `{"type":"constellation","t":..,"level":L,"family":"FSK|PSK|OFDM","bits":B,"points":[[i,q],..],
//!    "ideal":[[i,q],..]}` after each good frame received on a link: up to 400 of its symbol
//!   points (PSK: each data symbol over the one before on its carrier; OFDM: the equalised
//!   data cells; FSK: each data bit's soft value at ±0.73 spread along the frame), in the scale
//!   of the level's ideal points
//! * `{"type":"light","t":..,"dir":"tx|rx","light":"DATA|ACK|IDLE|NACK|BREAK|REQ|QRT","red":..,
//!    "secs":..,"name":".."}` a burst light lit from `t` for `secs` (`lights.rs`): this
//!   station's transmissions as they go on the air, bursts heard as they are named or decoded
//! * `{"type":"test","t":..,"role":"idle|caller|listener","call":"N0CALL"|null,"mode":"hf|fm",
//!    "bw":"2300 Hz|narrow|wide","idle":..,"cmd_client":..,"listening_as":"N0CALL"|null,
//!    "armed_at":t|null,"run":{..}|null,"heard":[{..},..],"error":".."}` the Tests page's state
//!   (`linktest.rs`): on each change and once a second while a test runs, the last one replayed
//!   to a client that joins. `call` is the call a test uses (the first call set); `run` the caller's test in progress or last, or the link a listener is
//!   serving: `kind` (connect|speed), `phase`, `peer`, `secs`, `bw` (the link's, from
//!   CONNECTED), `own_mode` / `peer_mode` / `mismatch`, `top_bps`, `t0`, `t_connect`,
//!   `t_disc`, `t_end`, `connect_secs`, `attempts` (connect requests sent), `t_answer`
//!   (HF: the answer heard, before CONNECTED), `snr` ({avg,min,max,n}), `timeline`
//!   ([{t,text,kind:"info|ok|fail|warn"}]), `samples` ([{t,a,b,snr,ltx,lrx}]: bytes so far
//!   each way once a second, S/N, TX and RX levels), `ways` (per direction: label, send,
//!   bytes, secs, avg_bps, peak_bps, ttfb, frames, bad, bad_pct, levels [[L,secs]],
//!   top_level (the highest reached), eff_pct (of the mode's top rate), confirmed; and
//!   (`crate::linkinsight`) mode_top_level / mode_top_bps (the mode's top level and rate),
//!   possible_level (the top, or an unregistered call's cap), snr ({min,med,max,n}: the
//!   receiving station's S/N of this direction, `rx_by` "this|other" says whose),
//!   snr_level / snr_level_bps (the level the median S/N supports by the modem's level table,
//!   and its rate), next_need_db (the S/N the level above it needs), reached_level,
//!   final_level, limit ({code: top|unregistered|data|failures|climbing|snr|losses|choice|unknown,
//!   text}: what held the direction below the top, judged over the sending time),
//!   tw_level (time-weighted level), at_snr_level_pct (% of the sending time at or above
//!   snr_level), of_snr_pct / of_top_pct (the average rate as % of snr_level's and of the
//!   top level's), changes ([{t,from,to,why}]: each level change, `why` when a failed frame
//!   or the S/N explains it), rx (the receiver's figures: snr, level_db, peak_db, crest_db,
//!   clip_pct, mer_db, mer_hi_db, frames, bad, silent_pct, floor_db, gaps, gap_ms, secs,
//!   edged / cut_head / cut_tail (frames measured for their edges, and [frames, median s] of
//!   those whose start / end carried no signal, or null), offset ({hz, spread, n}: HF, the
//!   sender's frequency offset at the receiver, or null);
//!   `crate::linkmeter`), chart ({t0,t1,lv:[[t,L]],sn:[[t,dB]]}), queue_empty_pct (sender:
//!   % of its sending time with nothing queued)), `suggestions` (once both directions have
//!   ended: [{id,kind:"station|test",who:"this|other|link",text,evidence}], each from a
//!   measurement it quotes), `own` / `peer_own` (each station's own figures: drive_db,
//!   gain_db, underruns, late, out_lost, in_lost, lag_s, deaf_s, deaf_n, queue_empty_pct,
//!   registered, gaps, gap_ms; `peer_own` null when the other station sends none), `meas`
//!   (the other station sends its measurements), `level_need_db` / `level_bps` (each level's
//!   S/N need and rate, L1 first), `done`, `ok`, `reason`; `heard` the links a listener
//!   served (newest first), each like `run`
//!
//! Client -> server, one JSON object per WebSocket text message:
//! * `{"cmd":"host","line":"LISTEN ON"}` runs a command as if from the command client (its
//!   reply shows in the log).
//! * `{"cmd":"tune","secs":3,"ptt":true}` transmits a 1500 Hz tone at the modem's amplitude
//!   (HF: `amp`, read live while it plays; FM: from the drive level) for 0.5-10 s; with `ptt`
//!   (the default) the PTT is keyed and the `PTT ON`/`PTT OFF` lines sent as for a burst,
//!   without it the tone only plays (no PTT device keyed, no PTT lines). Refused (a `#` note)
//!   unless the link state is idle, the channel is not busy and no tune or PTT test is on.
//! * `{"cmd":"tune_stop"}` ends a tune early (a 10 ms fade).
//! * `{"cmd":"ptt_test","secs":1}` keys the transmitter for 0.2-5 s with no audio: a hardware
//!   PTT device is keyed and released (held to `ptt.max`), the `PTT ON`/`PTT OFF` lines sent
//!   to the client; with `ptt.method = "host"` only the lines (refused with no command
//!   client); with `"vox"` refused (VOX keys on audio: a tune keys it). Refused as a tune is.
//! * `{"cmd":"device_check"}` asks the engine's open PTT device whether it answers, without
//!   keying it (the (tr)uSDX: its CAT identity, frequency and mode, and its measured rates and
//!   receive level; CM108: the release report written again): the Settings checks of a device
//!   the engine holds open. Answered when done.
//! * `{"cmd":"rig_set","freq_hz":14105000,"mode":"PKTUSB","width_hz":0}` sets the radio's
//!   frequency and / or mode through Hamlib: not during a link or while transmitting (keyed, a
//!   tune; a busy channel does not stop it) and where `[rig]` allows it (`set_freq` / `set_mode`, `control = "full"`).
//! * `{"cmd":"rig_panel"}` (the Radio page, every 2 s while it is open): keeps the panel's
//!   reads going for 5 s (the meters 4 times a second, the controls in turn; none in a link;
//!   the transmit meters only while tuning) and replies with `data`: the controls the radio
//!   offers (`verityrf_audio::rigpanel::PanelCaps`) and `read_only`. Their values come in
//!   `status.rig.panel`.
//! * `{"cmd":"rig_control","level":"AF","value":0.4}` (or `"func":"NB","on":true`,
//!   `"rit_hz":120`, `"xit_hz":0`, `"step_hz":100`, `"vfo":"VFOB"`, `"vfo_toggle":true`,
//!   `"freq_hz":14105000`, `"mode":"PKTUSB"`) changes one control (the frequency and mode
//!   whenever the radio is not read-only, unlike `rig_set`), checked
//!   against what the radio offers and read back: as `rig_set`, but the AF gain at any time.
//! * Settings' radio tests (Hamlib), each refused during a link or while transmitting (keyed, a
//!   tune; not for a busy channel), with the reason: `{"cmd":"rig_check"}` (frequency, mode, VFO, the CAT round trip;
//!   never keys); `{"cmd":"rig_ptt_test","secs":1,"tone":false}` (a PTT test, or with `tone` a
//!   tune with PTT, and how long Hamlib took to key and release); `{"cmd":"rig_set_mode",
//!   "fm":true|false}` / `{"cmd":"rig_set_freq","fm":..}` (the mode / frequency `[rig]` names
//!   for FM or HF, without `fm` the protocol that runs, read back: "before → after"; only where
//!   `set_mode` / `set_freq` are on); `{"cmd":"rig_split_test"}` (the split `[rig]` sets up, read
//!   back, or one retune cycle without keying and its time); `{"cmd":"rig_serve_test"}`
//!   connects to the built-in rigctld server on this machine and asks `f` and `m`.
//! * `{"cmd":"amp","amp":0.19}` sets the HF transmit amplitude (0.01-1) for bursts and tunes
//!   from now on (FM: refused; its level is the drive level, `DRIVELEVEL`).
//! * `{"cmd":"input_gain","db":0}` sets the software input gain (-20 to +20 dB) live.
//! * `{"cmd":"drive","db":-5}` sets FM's drive level (-30 to 0 dB) live, as a client's
//!   DRIVELEVEL does but whether or not a call is registered (HF: refused).
//! * `{"cmd":"fm_busy","level":"normal"}` sets FM's busy detection (off, low, normal, high)
//!   live (HF: refused).
//! * `{"cmd":"test_run","kind":"connect|speed","target":"N1CALL","secs":60}` starts a test as
//!   the caller (`secs`: a speed test's length, 10-300, split between the two directions);
//!   `{"cmd":"test_listen","on":true|false}` waits for tests (or stops waiting);
//!   `{"cmd":"test_stop"}` ends what runs (a clean disconnect, then ABORT). Refused unless the
//!   link state is idle, no command client is connected and no tune or PTT test is on.
//!
//! A command with an `"id"` is answered on this connection only with
//! `{"type":"reply","id":..,"cmd":"..","ok":bool,"text":".."}`: tune, ptt_test and
//! device_check when they have ended (or at once when refused), the others at once.

use std::net::SocketAddr;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;
use serde_json::{json, Value};
use verityrf_audio::{now, Edge, Input, RATE};

use crate::engine::HostEngine;
use crate::hub::{Hub, HubEvent, HubOut};
use crate::linktest::LinkTest;
use crate::protocol::version_answer;
use crate::web::{Clients, Feed, Web, WebOptions};

pub const FFT: usize = 2048;
pub const TOP_HZ: f64 = 4000.0;
/// The spectrum's top in FM (wide FM reaches 5.7 kHz).
pub const TOP_HZ_FM: f64 = 6000.0;
/// Log messages replayed to a client that joins.
pub const LOG_KEEP: usize = 300;
/// Activity lines replayed to a client that joins.
pub const ACTIVITY_KEEP: usize = 300;
/// S/N history points kept (one a second while linked).
pub const SNR_KEEP: usize = 3600;
/// The tune tone, Hz.
pub const TUNE_HZ: f32 = 1500.0;
/// Offset samples held between two looks, at most.
const OFFSET_PENDING: usize = 64;

/// What the status port keeps for clients that join later.
#[derive(Default)]
struct Session {
    tx_bytes: u64,
    rx_bytes: u64,
    link_t0: Option<f64>,
    snr: VecDeque<(f64, f64)>,
    log: VecDeque<Arc<str>>,
    activity: VecDeque<Arc<str>>,
    /// The other station's frequency offset (HF), and the samples heard since the last look.
    offset: crate::offset::Tracker,
    offset_new: Vec<crate::offset::Sample>,
}

impl Session {
    /// The samples heard since the last call go to the tracker as `peer`'s.
    fn offset_take(&mut self, peer: Option<&str>) {
        for o in std::mem::take(&mut self.offset_new) {
            self.offset.add(o, peer);
        }
    }
}

/// The input's largest sample over the last `secs`, dB full scale.
pub fn peak_db(input: &Input, secs: f64) -> f64 {
    let n = input.n();
    let x = input.audio(n - (secs * RATE as f64) as i64, n);
    let p = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    20.0 * (p as f64).max(1e-10).log10()
}

/// A tone of `secs` at `amp` with 10 ms raised-cosine edges.
pub fn tune_tone(secs: f64, amp: f32) -> Vec<f32> {
    let n = (secs * RATE as f64) as usize;
    tone_segment(0, n, n, amp)
}

/// The 10 ms raised-cosine edge, samples.
const RAMP: usize = (0.01 * RATE as f64) as usize;

/// Samples [off, off + len) of the `n`-sample tune tone at `amp` (10 ms raised-cosine edges).
pub fn tone_segment(off: usize, len: usize, n: usize, amp: f32) -> Vec<f32> {
    (off..(off + len).min(n))
        .map(|i| {
            let e = i.min(n - 1 - i);
            let g = if e < RAMP { 0.5 - 0.5 * (std::f32::consts::PI * e as f32 / RAMP as f32).cos() } else { 1.0 };
            amp * g * tone_at(i)
        })
        .collect()
}

fn tone_at(i: usize) -> f32 {
    // the phase over whole cycles of 32 samples (1500 Hz at 48 kHz) stays exact
    let k = (i as u64 * TUNE_HZ as u64) % RATE as u64;
    (2.0 * std::f32::consts::PI * k as f32 / RATE as f32).sin()
}

/// FM's tone amplitude for drive level `drive` dB.
pub fn drive_amp(drive: f64) -> f32 {
    (std::f64::consts::SQRT_2 * 10f64.powf((drive - 5.007) / 20.0)) as f32
}

/// A tune or PTT test in progress (one at a time), and the request to end a tune early.
#[derive(Default)]
pub struct Tuning {
    on: AtomicBool,
    stop: AtomicBool,
    /// A PTT test (rather than a tune) is keying.
    ptt_test: AtomicBool,
}

impl Tuning {
    /// A tune or PTT test is on.
    pub fn busy(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
}

/// The input's power spectrum (dB) from 0 to `TOP_HZ` over the last FFT samples.
pub fn spectrum(input: &Input) -> Vec<f32> {
    spectrum_to(input, TOP_HZ)
}

/// The input's power spectrum (dB) from 0 to `top` Hz over the last FFT samples.
pub fn spectrum_to(input: &Input, top: f64) -> Vec<f32> {
    let n = input.n();
    let x = input.audio(n - FFT as i64, n);
    let pad = FFT - x.len().min(FFT);
    let mut buf: Vec<Complex32> = (0..FFT)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT as f32).cos();
            let v = if i < pad { 0.0 } else { x[i - pad] };
            Complex32::new(v * w, 0.0)
        })
        .collect();
    static PLAN: std::sync::OnceLock<Arc<dyn rustfft::Fft<f32>>> = std::sync::OnceLock::new();
    PLAN.get_or_init(|| FftPlanner::new().plan_fft_forward(FFT)).process(&mut buf);
    let bins = (top / (RATE as f64 / FFT as f64)) as usize;
    buf[..bins]
        .iter()
        .map(|c| 10.0 * ((c.norm_sqr() / (FFT as f32 * FFT as f32 / 16.0)).max(1e-12)).log10())
        .collect()
}

/// What the status port serves besides the feed.
#[derive(Clone, Default)]
pub struct StatusOptions {
    pub bind: String,
    pub port: u16,
    /// The token every request from another machine needs (a non-loopback bind refuses to
    /// start without one).
    pub token: Option<String>,
    /// The config file the engine runs on (reported in `hello`; the `/api` config endpoints
    /// read and write it).
    pub config_path: String,
    pub cmd_port: u16,
    /// Restarts the engine (the `engine_restart` endpoint); None: not offered.
    pub restart: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The running recorder (the `recordings` endpoints, `/recordings/NAME`); None: off.
    pub recording: Option<Arc<crate::record::Live>>,
    /// The log files the engine writes (the `logs` endpoint, `/logs/NAME`).
    pub logs: Arc<crate::logfiles::LogFiles>,
    /// The KISS port is served (the host WebSocket's KISS channel follows it).
    pub kiss: bool,
}

/// The engine's live feed: the hub's lines and events, the status and spectrum, the replay.
pub struct StatusFeed {
    hub: Arc<Hub>,
    engine: Arc<dyn HostEngine>,
    clients: Arc<Clients>,
    session: Arc<Mutex<Session>>,
    tuning: Arc<Tuning>,
    tests: Arc<LinkTest>,
    hello: Value,
    /// The last `system` message.
    system: Arc<Mutex<Option<Arc<str>>>>,
    stop: Arc<AtomicBool>,
}

impl Feed for StatusFeed {
    fn join(&self) -> (Vec<Arc<str>>, mpsc::Receiver<Arc<str>>, SyncSender<Arc<str>>) {
        let mut replay: Vec<Arc<str>> = vec![self.hello.to_string().into()];
        // lock order: session, then clients
        let s = self.session.lock().unwrap();
        let snr: Vec<[f64; 2]> = s.snr.iter().map(|&(t, v)| [t, v]).collect();
        replay.push(json!({"type": "history", "t": now(), "snr": snr, "link_t0": s.link_t0}).to_string().into());
        replay.extend(s.log.iter().chain(s.activity.iter()).cloned());
        replay.extend(self.tests.snapshot());
        replay.extend(self.system.lock().unwrap().clone());
        let (rx, own) = self.clients.add();
        drop(s);
        (replay, rx, own)
    }

    fn command(&self, v: &Value, own: &SyncSender<Arc<str>>) {
        if v["cmd"].as_str().is_some_and(|c| c.starts_with("test_")) {
            let reply = Reply { tx: Some(own.clone()), id: v["id"].clone(), cmd: v["cmd"].as_str().unwrap_or("").into() };
            self.tests.command(v, reply);
            return;
        }
        command(v, &self.hub, &self.engine, &self.tuning, Some(own.clone()));
    }
}

impl Drop for StatusFeed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// The status port's server; [`StatusServer::stop`] closes it (the port is free again).
pub struct StatusServer {
    pub web: Web,
    feed: Arc<StatusFeed>,
}

impl StatusServer {
    pub fn addr(&self) -> SocketAddr {
        self.web.server.addr()
    }

    /// Close the port and every connection; the feed's threads end.
    pub fn stop(&self) {
        self.feed.stop.store(true, Ordering::SeqCst);
        self.feed.clients.clear();
        self.web.server.stop();
    }
}

/// The `hello` features.
pub const FEATURES: [&str; 20] = ["tune", "history", "activity", "constellation", "lights", "tune_ptt", "ptt_test",
                                  "amp", "input_gain", "out_level", "web", "device_check", "tests", "fm_busy", "drive",
                                  "recordings", "system", "rx_audio", "rig_panel", "logs"];

/// Serve the status port (HTTP + WebSocket, see `crate::web`) on `opts.bind:opts.port`.
pub fn serve(opts: &StatusOptions, hub: Arc<Hub>, engine: Arc<dyn HostEngine>) -> Result<StatusServer, String> {
    let clients: Arc<Clients> = Arc::default();
    let session: Arc<Mutex<Session>> = Arc::default();
    let tuning: Arc<Tuning> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let system: Arc<Mutex<Option<Arc<str>>>> = Arc::default();
    let (fm, fm_bw) = {
        let h = hub.host();
        (h.fm, h.fm_bw.clone())
    };
    let top_hz = if fm { TOP_HZ_FM } else { TOP_HZ };
    let mut hello = json!({"type": "hello", "version": version_answer(fm), "config_path": opts.config_path,
                       "cmd_port": opts.cmd_port, "status_hz": 4, "spectrum_hz": 20,
                       "top_hz": top_hz, "mode": if fm { "fm" } else { "hf" }, "features": FEATURES,
                       "activity_path": hub.activity_path(),
                       "new_client": match hub.new_client() {
                           crate::hub::NewClient::Replace => "replace",
                           crate::hub::NewClient::Reject => "reject",
                       },
                       "ui_build": verityrf_web::BUILD_ID});
    crate::build_info::add_to(&mut hello);
    {
        let (c, ss, st) = (clients.clone(), session.clone(), stop.clone());
        hub.subscribe(move |ll| {
            if st.load(Ordering::Relaxed) {
                return;
            }
            let line: Arc<str> = json!({"type": "log", "t": ll.t, "dir": ll.dir, "text": ll.text}).to_string().into();
            // lock order: session, then clients
            let mut s = ss.lock().unwrap();
            let len = || ll.text.split(' ').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
            match ll.dir.as_str() {
                "D>" => s.tx_bytes += len(),
                "D<" => s.rx_bytes += len(),
                "<" if ll.text.starts_with("CONNECTED ") => {
                    s.link_t0 = Some(ll.t);
                    s.offset.new_link(ll.t);
                }
                "<" if ll.text == "DISCONNECTED" => s.link_t0 = None,
                _ => {}
            }
            s.log.push_back(line.clone());
            if s.log.len() > LOG_KEEP {
                s.log.pop_front();
            }
            c.send(&[line]);
        });
    }
    {
        let (c, ss, st) = (clients.clone(), session.clone(), stop.clone());
        hub.subscribe_events(move |ev| {
            if st.load(Ordering::Relaxed) {
                return;
            }
            let (line, keep) = match ev {
                HubEvent::Activity(a) => (json!({"type": "activity", "t": a.t, "kind": a.kind,
                                                 "text": a.text}).to_string(), true),
                HubEvent::Constellation(c) => (json!({"type": "constellation", "t": now(),
                                                      "level": c.level, "family": c.family,
                                                      "bits": c.bits, "points": c.points,
                                                      "ideal": c.ideal}).to_string(), false),
                HubEvent::Edges(_) | HubEvent::Note(_) => return,
                HubEvent::Offset(o) => {
                    let mut s = ss.lock().unwrap();
                    if s.offset_new.len() < OFFSET_PENDING {
                        s.offset_new.push(*o);
                    }
                    return;
                }
                HubEvent::Light(l) => (json!({"type": "light", "t": l.t + l.lit.at,
                                              "dir": if l.tx { "tx" } else { "rx" },
                                              "light": l.lit.light, "red": l.lit.red,
                                              "secs": l.lit.secs, "name": l.name}).to_string(), false),
            };
            let line: Arc<str> = line.into();
            let mut s = ss.lock().unwrap();
            if keep {
                s.activity.push_back(line.clone());
                if s.activity.len() > ACTIVITY_KEEP {
                    s.activity.pop_front();
                }
            }
            c.send(&[line]);
        });
    }
    {
        let (c, h, e) = (clients.clone(), hub.clone(), engine.clone());
        let (ss, tu, st, sy) = (session.clone(), tuning.clone(), stop.clone(), system.clone());
        thread::Builder::new().name("verityrf-status".into()).spawn(move || {
            let mut k = 0u64;
            let mut sampler = crate::system::Sampler::new();
            let every = (crate::system::EVERY / 0.05).round() as u64;
            while !st.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(50));
                k += 1;
                // the rig's gates follow the engine whether or not a client watches the feed
                rig_gates(&h, &tu);
                if k % every == 1 {
                    let line: Arc<str> = sampler.sample(now(), &system_audio(&e)).to_string().into();
                    *sy.lock().unwrap() = Some(line.clone());
                    if !c.is_empty() {
                        c.send(&[line]);
                    }
                }
                if k % 20 == 0 {
                    let st = h.status();
                    ss.lock().unwrap().offset_take(st.peer.as_deref());
                    if st.state == "linked" {
                        if let Some(v) = st.snr {
                            let mut s = ss.lock().unwrap();
                            s.snr.push_back((now(), v));
                            if s.snr.len() > SNR_KEEP {
                                s.snr.pop_front();
                            }
                        }
                    }
                }
                if c.is_empty() {
                    continue;
                }
                let mut msgs: Vec<Arc<str>> = Vec::new();
                // a dead input's spectrum (silence) once a second
                if e.input().alive() || k % 20 == 0 {
                    msgs.push(json!({"type": "spectrum", "t": now(), "hz_per_bin": RATE as f64 / FFT as f64,
                                     "db": spectrum_to(e.input(), top_hz)}).to_string().into());
                }
                if k % 5 == 0 {
                    msgs.push(status_json(&h, &e, &ss, &tu, fm, &fm_bw).into());
                }
                if !msgs.is_empty() {
                    c.send(&msgs);
                }
            }
        }).map_err(|e| e.to_string())?;
    }
    let tests = {
        let c = clients.clone();
        LinkTest::start(hub.clone(), engine.clone(), tuning.clone(), Box::new(move |l| c.send(&[l])), stop.clone())
    };
    let host: crate::web::Route = {
        let (hub, engine, kiss) = (hub.clone(), engine.clone(), opts.kiss);
        Arc::new(move |c| crate::host_ws::serve(c, hub.clone(), engine.clone(), kiss))
    };
    let audio: crate::web::Route = {
        let engine = engine.clone();
        Arc::new(move |c| crate::rx_audio::serve(c, engine.input().clone()))
    };
    let feed = Arc::new(StatusFeed { hub, engine, clients, session, tuning, tests, hello, system, stop });
    let api = Arc::new(crate::webapi::EngineApi {
        config_path: opts.config_path.clone(),
        status_port: opts.port,
        restart: opts.restart.clone(),
        recording: opts.recording.clone(),
        logs: opts.logs.clone(),
    });
    let wopts = WebOptions { what: "status port", bind: opts.bind.clone(), port: opts.port,
                             token: opts.token.clone().filter(|t| !t.is_empty()), require_token: true,
                             routes: vec![("/host", host), ("/audio", audio)] };
    let web = crate::web::serve(&wopts, feed.clone(), api)?;
    Ok(StatusServer { web, feed })
}

/// The engine's audio and receiver readings for the `system` message (atomics only: no lock
/// an audio callback takes).
pub fn system_audio(e: &Arc<dyn HostEngine>) -> crate::system::Audio {
    let sh = &e.output().shared;
    let input = e.input();
    crate::system::Audio {
        output: Some(sh.counts()),
        counts_underruns: sh.counts_underruns(),
        cb_max: sh.take_callback_max(),
        in_lost: Some(input.lost_count()),
        rx_lag: e.rx_lag().and_then(|l| l.take(input.clip_count().1)),
    }
}

/// The `status` message.
fn status_json(h: &Hub, e: &Arc<dyn HostEngine>, ss: &Mutex<Session>, tu: &Tuning, fm: bool, fm_bw: &str) -> String {
    let st = h.status();
    let (calls, listen, bw, comp, drive, chat, table_set) = {
        let ho = h.host();
        (ho.mycalls.clone(), ho.listen, ho.bw, ho.compression.clone(), ho.drive,
         ho.chat, ho.table_set.clone())
    };
    let (txb, rxb, t0, off) = {
        let mut s = ss.lock().unwrap();
        s.offset_take(st.peer.as_deref());
        let off = if fm { None } else { s.offset.current(now()) };
        (s.tx_bytes, s.rx_bytes, s.link_t0, off)
    };
    let (level, floor) = {
        let g = e.input().lock();
        (g.level_db(), 20.0 * g.floor.max(1e-10).log10())
    };
    let mut v = serde_json::to_value(&st).unwrap();
    let o = v.as_object_mut().unwrap();
    o.insert("type".into(), json!("status"));
    o.insert("t".into(), json!(now()));
    o.insert("mycalls".into(), json!(calls));
    o.insert("listen".into(), json!(listen));
    o.insert("bw".into(), json!(bw));
    o.insert("mode".into(), json!(if fm { "fm" } else { "hf" }));
    o.insert("fm_bw".into(), json!(fm_bw));
    o.insert("compression".into(), json!(comp));
    o.insert("table_set".into(), json!(table_set));
    o.insert("level_db".into(), json!(level));
    o.insert("floor_db".into(), json!(floor));
    o.insert("peak_db".into(), json!(peak_db(e.input(), 0.25)));
    o.insert("drive".into(), json!(drive));
    o.insert("chat".into(), json!(chat));
    o.insert("tx_bytes".into(), json!(txb));
    o.insert("rx_bytes".into(), json!(rxb));
    o.insert("link_t0".into(), json!(t0));
    o.insert("tuning".into(), json!(tu.on.load(Ordering::Relaxed) && !tu.ptt_test.load(Ordering::Relaxed)));
    o.insert("ptt_test".into(), json!(tu.ptt_test.load(Ordering::Relaxed)));
    let (orms, opk) = e.output().shared.level(0.25);
    o.insert("out_rms_db".into(), json!(orms));
    o.insert("out_peak_db".into(), json!(opk));
    o.insert("amp".into(), json!(e.amp().map(|a| a.to_string().parse::<f64>().unwrap_or(0.0))));
    o.insert("input_gain_db".into(), json!((e.input().gain_db() * 100.0).round() / 100.0));
    o.insert("ptt_method".into(), json!(h.host().ptt_method.clone()));
    o.insert("rig".into(), rig_status());
    let (fm_busy, sense) = match e.fm_busy() {
        Some((sens, v)) => {
            let r1 = |x: Option<f64>| x.map(|d| (d * 10.0).round() / 10.0);
            (json!(sens.name()), json!({"level_db": r1(v.level_db), "floor_db": r1(v.floor_db), "busy": v.busy,
                                        "vara": v.ofdm_busy, "energy": v.energy_busy}))
        }
        None => (Value::Null, Value::Null),
    };
    o.insert("fm_busy".into(), fm_busy);
    o.insert("sense".into(), sense);
    let r1 = crate::offset::r1;
    o.insert("offset_hz".into(), json!(off.as_ref().map(|e| r1(e.0.hz))));
    o.insert("offset_spread_hz".into(), json!(off.as_ref().map(|e| r1(e.0.spread))));
    o.insert("offset_n".into(), json!(off.as_ref().map(|e| e.0.n)));
    o.insert("offset_frames".into(), json!(off.as_ref().map(|e| e.0.frames)));
    o.insert("offset_peer".into(), json!(off.and_then(|e| e.1)));
    o.insert("input_alive".into(), json!(e.input().alive()));
    v.to_string()
}

/// Where a command's reply goes: this connection's queue, when the command had an `id`.
#[derive(Clone)]
pub struct Reply {
    tx: Option<SyncSender<Arc<str>>>,
    id: serde_json::Value,
    cmd: String,
}

impl Reply {
    /// The command's reply (nothing when it had no id).
    pub fn send(&self, ok: bool, text: &str) {
        if let Some(tx) = &self.tx {
            crate::web::reply(tx, &self.id, &self.cmd, ok, text);
        }
    }

    /// The reply with `data`.
    pub fn send_data(&self, ok: bool, text: &str, data: serde_json::Value) {
        if let Some(tx) = &self.tx {
            crate::web::reply_data(tx, &self.id, &self.cmd, ok, text, data);
        }
    }
}

/// Run one client command (see the module notes).
pub fn command(v: &serde_json::Value, hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, tuning: &Arc<Tuning>,
               tx: Option<SyncSender<Arc<str>>>) {
    let cmd = v["cmd"].as_str().unwrap_or("").to_string();
    let reply = Reply { tx, id: v["id"].clone(), cmd: cmd.clone() };
    match cmd.as_str() {
        "host" => {
            if let Some(l) = v["line"].as_str() {
                hub.logline(">", l, now());
                let mut out = HubOut(hub.clone());
                let mut eng = engine.control();
                hub.host().command(l, eng.as_mut(), &mut out);
                reply.send(true, "");
            }
        }
        "tune" => {
            let secs = v["secs"].as_f64().unwrap_or(3.0).clamp(0.5, 10.0);
            let ptt = v["ptt"].as_bool().unwrap_or(true);
            tune(secs, ptt, hub, engine, tuning, reply);
        }
        "tune_stop" => {
            if tuning.on.load(Ordering::SeqCst) && !tuning.ptt_test.load(Ordering::SeqCst) {
                tuning.stop.store(true, Ordering::SeqCst);
            }
            reply.send(true, "");
        }
        "ptt_test" => {
            let secs = v["secs"].as_f64().unwrap_or(1.0).clamp(0.2, 5.0);
            ptt_test(secs, hub, engine, tuning, reply);
        }
        "device_check" => device_check(hub, engine, reply),
        "rig_set" => rig_set(v, hub, tuning, reply),
        "rig_panel" => rig_panel(reply),
        "rig_control" => rig_control(v, hub, tuning, reply),
        "rig_check" | "rig_set_mode" | "rig_set_freq" | "rig_split_test" => rig_action(&cmd, v, hub, tuning, reply),
        "rig_serve_test" => match verityrf_audio::rigserve::test("") {
            Ok(t) => reply.send(true, &t),
            Err(e) => reply.send(false, &e),
        },
        "rig_ptt_test" => {
            if verityrf_audio::hamlib::current().is_none() {
                return reply.send(false, "no radio under Hamlib control (ptt.method = \"hamlib\")");
            }
            let secs = v["secs"].as_f64().unwrap_or(1.0);
            if v["tone"].as_bool() == Some(true) {
                tune(secs.clamp(0.5, 10.0), true, hub, engine, tuning, reply);
            } else {
                ptt_test(secs.clamp(0.2, 5.0), hub, engine, tuning, reply);
            }
        }
        "amp" => match v["amp"].as_f64() {
            Some(a) if engine.set_amp(a as f32) => reply.send(true, &format!("amp {:.3}", engine.tune_amp())),
            Some(_) => reply.send(false, "FM: the level is the drive level (DRIVELEVEL)"),
            None => reply.send(false, "amp: a number is needed"),
        },
        "input_gain" => match v["db"].as_f64() {
            Some(d) => {
                engine.input().set_gain_db(d);
                reply.send(true, &format!("input gain {:.1} dB", engine.input().gain_db()));
            }
            None => reply.send(false, "input_gain: a number (dB) is needed"),
        },
        "drive" => match v["db"].as_f64() {
            Some(d) if engine.amp().is_none() => {
                let d = d.round().clamp(-30.0, 0.0) as i64;
                hub.host().drive = d;
                reply.send(true, &format!("drive level {d} dB"));
            }
            Some(_) => reply.send(false, "HF: the level is the output level (amp)"),
            None => reply.send(false, "drive: a number (dB) is needed"),
        },
        "fm_busy" => match v["level"].as_str().and_then(verityrf_fm::rx::sense::Sensitivity::parse) {
            Some(l) if engine.set_fm_busy(l) => reply.send(true, &format!("FM busy detection {}", l.name())),
            Some(_) => reply.send(false, "fm_busy: FM only"),
            None => reply.send(false, "fm_busy: off, low, normal or high is needed"),
        },
        _ => {}
    }
}

/// Set the radio's frequency (`freq_hz`) and / or mode (`mode`, `width_hz`) through Hamlib:
/// not during a link or while transmitting (keyed, a tune or PTT test; a busy channel does not
/// stop it) and where `[rig]` allows it (`set_freq`, `set_mode`, not read-only).
fn rig_set(v: &Value, hub: &Hub, tuning: &Tuning, reply: Reply) {
    let Some(rig) = verityrf_audio::hamlib::current() else {
        return reply.send(false, "no radio under Hamlib control (ptt.method = \"hamlib\")");
    };
    let st = hub.status();
    if st.state != "idle" || st.ptt || tuning.on.load(Ordering::SeqCst) {
        return reply.send(false, "the radio is not changed during a link or while transmitting");
    }
    let mut done = Vec::new();
    if let Some(m) = v["mode"].as_str() {
        let w = v["width_hz"].as_i64().unwrap_or(0);
        if let Err(e) = rig.set_mode(m, w) {
            return reply.send(false, &e);
        }
        done.push(format!("mode {m}"));
    }
    if let Some(f) = v["freq_hz"].as_f64() {
        if let Err(e) = rig.set_freq(f) {
            return reply.send(false, &e);
        }
        done.push(verityrf_audio::hamlib::fmt_freq(f));
    }
    if done.is_empty() {
        return reply.send(false, "rig_set: freq_hz and / or mode is needed");
    }
    let t = format!("radio set: {}", done.join(", "));
    hub.note(&t);
    reply.send(true, &t);
}

/// The Radio page is open: the panel's reads kept going, and the controls the radio offers.
fn rig_panel(reply: Reply) {
    let Some(rig) = verityrf_audio::hamlib::current() else {
        return reply.send(false, "no radio under Hamlib control");
    };
    let caps = rig.panel_keepalive();
    let mut d = serde_json::to_value(&*caps).unwrap_or(Value::Null);
    d["read_only"] = json!(rig.state().read_only);
    reply.send_data(true, "", d);
}

/// A Radio page control from `{"level":"AF","value":0.4}`, `{"func":"NB","on":true}`,
/// `{"rit_hz":120}`, `{"xit_hz":0}`, `{"step_hz":100}`, `{"vfo":"VFOB"}` or
/// `{"vfo_toggle":true}` (a radio that toggles A/B rather than selecting a VFO).
pub fn parse_control(v: &Value) -> Result<verityrf_audio::rigpanel::Control, String> {
    use verityrf_audio::rigpanel::Control;
    if let Some(n) = v["level"].as_str() {
        let x = v["value"].as_f64().ok_or("a level needs its value")?;
        return Ok(Control::Level(n.to_string(), x));
    }
    if let Some(n) = v["func"].as_str() {
        let on = v["on"].as_bool().ok_or("a function needs on: true or false")?;
        return Ok(Control::Func(n.to_string(), on));
    }
    if let Some(x) = v["rit_hz"].as_f64() {
        return Ok(Control::Rit(x.round() as i64));
    }
    if let Some(x) = v["xit_hz"].as_f64() {
        return Ok(Control::Xit(x.round() as i64));
    }
    if let Some(x) = v["step_hz"].as_f64() {
        return Ok(Control::Step(x.round() as i64));
    }
    if let Some(n) = v["vfo"].as_str() {
        return Ok(Control::Vfo(n.to_string()));
    }
    if v["vfo_toggle"] == true {
        return Ok(Control::VfoToggle);
    }
    if let Some(x) = v["freq_hz"].as_f64() {
        return Ok(Control::Freq(x));
    }
    if let Some(m) = v["mode"].as_str() {
        return Ok(Control::Mode(m.to_string()));
    }
    Err("rig_control: level, func, rit_hz, xit_hz, step_hz, vfo, vfo_toggle, freq_hz or mode".into())
}

/// Change a Radio page control: not during a link or while transmitting (keyed, a tune; a busy
/// channel does not stop it), but the AF gain at any time.
fn rig_control(v: &Value, hub: &Hub, tuning: &Tuning, reply: Reply) {
    let Some(rig) = verityrf_audio::hamlib::current() else {
        return reply.send(false, "no radio under Hamlib control");
    };
    let c = match parse_control(v) {
        Ok(c) => c,
        Err(e) => return reply.send(false, &e),
    };
    let st = hub.status();
    let idle = st.state == "idle" && !st.ptt && !tuning.on.load(Ordering::SeqCst);
    if !idle && !c.harmless() {
        return reply.send(false, "the radio is not changed during a link or while transmitting");
    }
    match rig.panel_set(c) {
        Ok(t) => {
            hub.note(&format!("radio set: {t}"));
            reply.send(true, &t);
        }
        Err(e) => reply.send(false, &e),
    }
}

/// "; Hamlib key 12 ms, release 51 ms": how long the radio's last PTT commands took.
fn rig_ptt_times() -> String {
    let Some(r) = verityrf_audio::hamlib::current() else { return String::new() };
    let s = r.state();
    match (s.key_ms, s.unkey_ms) {
        (Some(k), Some(u)) => format!("; Hamlib key {k:.0} ms, release {u:.0} ms"),
        _ => String::new(),
    }
}

/// Why the radio may not be changed or tested now (None: it may): not during a link or while
/// transmitting; a busy channel does not stop it.
fn rig_busy(hub: &Hub, tuning: &Tuning) -> Option<&'static str> {
    let st = hub.status();
    if st.ptt || tuning.on.load(Ordering::SeqCst) {
        Some("refused: transmitting or tuning")
    } else if st.state != "idle" {
        Some("refused: a link is active")
    } else {
        None
    }
}

/// Settings' radio tests on the engine's radio: `rig_check` (frequency, mode, VFO, round trip;
/// never keys), `rig_set_mode` / `rig_set_freq` (`fm`: true / false, else the protocol that
/// runs; before → after), `rig_split_test`. Only while idle.
fn rig_action(cmd: &str, v: &Value, hub: &Hub, tuning: &Tuning, reply: Reply) {
    let Some(rig) = verityrf_audio::hamlib::current() else {
        return reply.send(false, "no radio under Hamlib control (ptt.method = \"hamlib\")");
    };
    if let Some(why) = rig_busy(hub, tuning) {
        return reply.send(false, why);
    }
    let fm = v["fm"].as_bool();
    let r = match cmd {
        "rig_check" => rig.call(false, Duration::from_secs(30), |o| o.check_text()),
        "rig_set_mode" => rig.call(false, Duration::from_secs(15), move |o| o.apply_mode(fm)),
        "rig_set_freq" => rig.call(false, Duration::from_secs(15), move |o| o.apply_freq(fm)),
        _ => rig.call(false, Duration::from_secs(30), |o| o.split_test()),
    };
    match r {
        Ok(t) => {
            if cmd != "rig_check" {
                hub.note(&t);
            }
            reply.send(true, &t)
        }
        Err(e) => reply.send(false, &e),
    }
}

/// The engine's state passed to the radio under Hamlib control, every 50 ms: quiet (clients'
/// changes refused, but a link owner's retune) during a link or while transmitting (a busy
/// channel is not); tuning while a tune
/// keys it (the panel's transmit meters).
fn rig_gates(h: &Hub, tu: &Tuning) {
    if let Some(r) = verityrf_audio::hamlib::current() {
        let st = h.status();
        let tuning = tu.on.load(Ordering::Relaxed);
        r.set_quiet(!(st.state == "idle" && !st.ptt && !tuning));
        r.set_tune(tuning && !tu.ptt_test.load(Ordering::Relaxed));
    }
}

/// The radio under Hamlib control (null: none).
fn rig_status() -> Value {
    match verityrf_audio::hamlib::current() {
        Some(r) => {
            let mut v = serde_json::to_value(r.state()).unwrap_or(Value::Null);
            v["serve"] = serde_json::to_value(verityrf_audio::rigserve::state()).unwrap_or(Value::Null);
            v
        }
        None => Value::Null,
    }
}

/// Take the transmitter for a tune or PTT test: refused (a `#` note and the reply) unless the
/// link is idle, the channel is not busy and nothing else holds it.
fn take(hub: &Hub, tuning: &Tuning, what: &str, reply: &Reply) -> bool {
    let st = hub.status();
    if st.state != "idle" || st.busy || tuning.on.swap(true, Ordering::SeqCst) {
        let t = format!("{what} refused: link active, channel busy or already tuning");
        hub.note(&t);
        reply.send(false, &t);
        return false;
    }
    true
}

/// Transmit the tune tone for `secs`, with or without PTT (see the module notes).
fn tune(secs: f64, ptt: bool, hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, tuning: &Arc<Tuning>, reply: Reply) {
    if !take(hub, tuning, "tune", &reply) {
        return;
    }
    tuning.stop.store(false, Ordering::SeqCst);
    let how = if ptt { "with PTT" } else { "without PTT" };
    hub.note(&format!("tune: {TUNE_HZ} Hz for {secs:.1} s {how}"));
    let (h, e, tu) = (hub.clone(), engine.clone(), tuning.clone());
    thread::spawn(move || {
        let n = (secs * RATE as f64) as usize;
        // the offset where a stop request began the fade
        let mut fade_at: Option<usize> = None;
        let (s, e2) = e.output().play_live(n, |off, len| {
            if fade_at.is_none() && tu.stop.load(Ordering::SeqCst) {
                fade_at = Some(off);
            }
            match fade_at {
                None => tone_segment(off, len, n, e.tune_amp()),
                Some(f) => {
                    let done = off - f;
                    let a = e.tune_amp();
                    (0..RAMP.saturating_sub(done).min(len)).map(|j| {
                        let g = 0.5 + 0.5 * (std::f32::consts::PI * (done + j) as f32 / RAMP as f32).cos();
                        a * g * tone_at(off + j)
                    }).collect()
                }
            }
        }, ptt, |edge| if ptt {
            match edge {
                Edge::On => h.send1("PTT ON"),
                Edge::Off => h.send1("PTT OFF"),
            }
        });
        let played = (e2 - s) as f64 / RATE as f64;
        tu.on.store(false, Ordering::SeqCst);
        tu.stop.store(false, Ordering::SeqCst);
        reply.send(true, &format!("tune: {TUNE_HZ} Hz for {played:.1} s {how}{}", if ptt { rig_ptt_times() } else { String::new() }));
    });
}

/// Ask the engine's PTT device whether it answers (see the module notes).
fn device_check(hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, reply: Reply) {
    let method = hub.host().ptt_method.clone();
    if !engine.output().has_ptt() {
        reply.send(false, &format!("the running engine holds no PTT device (ptt.method {method})"));
        return;
    }
    let e = engine.clone();
    thread::spawn(move || match e.output().ptt_check() {
        Ok(t) => reply.send(true, &t),
        Err(err) => reply.send(false, &format!("{method}: {err}")),
    });
}

/// Key the transmitter for `secs` with no audio (see the module notes).
fn ptt_test(secs: f64, hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, tuning: &Arc<Tuning>, reply: Reply) {
    let method = hub.host().ptt_method.clone();
    let out = engine.output();
    if !out.has_ptt() {
        let why = match method.as_str() {
            "vox" => Some("PTT test: VOX keys the radio on audio: test it with a tune (with PTT)"),
            "host" if !hub.status().cmd_client => Some("PTT test: the client keys the radio (ptt.method host) and no client is connected"),
            "host" => None,
            _ => Some("PTT test: no PTT device"),
        };
        if let Some(w) = why {
            hub.note(w);
            reply.send(false, w);
            return;
        }
    }
    if !take(hub, tuning, "PTT test", &reply) {
        return;
    }
    tuning.ptt_test.store(true, Ordering::SeqCst);
    hub.note(&format!("PTT test: keyed for {secs:.1} s"));
    let (h, e, tu) = (hub.clone(), engine.clone(), tuning.clone());
    thread::spawn(move || {
        let out = e.output();
        h.send1("PTT ON");
        let r = if out.has_ptt() {
            out.key_for(secs).map(|held| format!("PTT test: {}: keyed for {held:.1} s and released{}",
                                                 out.ptt_describe().unwrap_or_default(), rig_ptt_times()))
        } else {
            thread::sleep(Duration::from_secs_f64(secs));
            Ok(format!("PTT test: PTT ON / PTT OFF sent to the client {secs:.1} s apart (the client keys the radio)"))
        };
        h.send1("PTT OFF");
        tu.ptt_test.store(false, Ordering::SeqCst);
        tu.on.store(false, Ordering::SeqCst);
        match r {
            Ok(t) => {
                h.note(&t);
                reply.send(true, &t);
            }
            Err(err) => {
                let t = format!("PTT test failed: {err}");
                h.note(&t);
                reply.send(false, &t);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tune_tone_shape() {
        let x = tune_tone(1.0, 0.2);
        assert_eq!(x.len(), RATE as usize);
        assert_eq!(x[0], 0.0);
        let p = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((p - 0.2).abs() < 1e-3);
        assert!(x[x.len() - 1].abs() < 1e-3);
    }
}
