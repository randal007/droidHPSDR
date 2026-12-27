//! The Tests page's speed test between two real engines through simulated radios (`radio`):
//! one scenario per radio characteristic or station profile, FM narrow and wide and HF 2300 and 500,
//! each with its expectation: a pass at a minimum average rate each way, or a known limit (the
//! test fails with the reason given, in bounded time).
//!
//! Opt-in: `VERITYRF_RADIO_SUITE=1 cargo test -p verityrf-host --release --test radio_suite --
//! --nocapture` (without the variable the test returns at once). `VERITYRF_RADIO_ONLY=a,b`
//! runs the scenarios whose names contain any of the words; `VERITYRF_RADIO_JOBS=n` sets how
//! many run at once (default 12); `VERITYRF_RADIO_LOG=1` prints the engines' debug lines
//! (thread ids tell the stations apart); `VERITYRF_RADIO_HOLD=s` keeps each scenario's two engines
//! and status ports up for `s` seconds after its test (their addresses printed). Real time: every scenario is two engines and a speed test of
//! 20 s (FM ~55-85 s in all, at most 120; HF ~70-120, at most 200); the table of results is printed at the end.

mod radio;

use std::net::TcpStream;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use radio::{Fade, Keying, Radio, Squelch};
use serde_json::{json, Value};
use verityrf_audio::{Input, Output};
use verityrf_fm::level::Bandwidth;
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::fm_engine::{FmEngine, FmEngineConfig};
use verityrf_host::hub::Hub;
use verityrf_host::iface::{BurstSpec, Constellation, Dsp, DspAnswer, DspQuery, HearRequest, Heard, LinkSetup, Rendered};
use verityrf_host::modem_dsp::{ModemDsp, ModemMonitor};
use verityrf_host::runner::RealLinks;
use verityrf_host::status;
use verityrf_host::Host;
use verityrf_modem::listen_sm::RxFrame;
use verityrf_modem::rx::FrameRx;
use verityrf_web::ws;

/// The speed test's length, s (`VERITYRF_RADIO_SECS` sets another; the expectations and time
/// limits are for this one).
const SECS: u32 = 20;

fn secs() -> u32 {
    std::env::var("VERITYRF_RADIO_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(SECS)
}
/// A scenario's whole run (connect, handshake, both directions, disconnect) ends within this, s.
fn limit(sc: &Scenario) -> f64 {
    (if sc.mode.hf() { 200.0 } else { 120.0 }) + (sc_secs(sc) - SECS.min(sc_secs(sc))) as f64
}

/// A max speed scenario's test length, s (with levels lost: `JUMP_SECS_LOST`: the search's
/// failures cost an answer each).
const JUMP_SECS: u32 = 120;
const JUMP_SECS_LOST: u32 = 180;
/// A max speed test's search ends within this of its way's start, s.
const JUMP_FOUND: f64 = 60.0;

fn sc_secs(sc: &Scenario) -> u32 {
    match (sc.jump.is_some(), sc.lost.is_some()) {
        (true, true) => JUMP_SECS_LOST,
        (true, false) => JUMP_SECS,
        _ => secs(),
    }
}

/// What a max speed scenario's search must find in each way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum JumpWant {
    /// The mode's top level.
    Top,
    /// A level under the mode's top.
    Below,
    /// Frames lost: each way that ran ends its search within its time with the frames heard
    /// counted at their levels (none when it ended on silence).
    Ended,
    /// This level, the search over within its time (the levels above it tried and failed
    /// first).
    Level(u32),
}

/// A max speed search ends within this of its way's start (its time limit and a tick), s.
fn jump_ended(sc: &Scenario) -> f64 {
    verityrf_host::linktest::jump_secs(sc_secs(sc) as f64) + 3.0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    FmNarrow,
    FmWide,
    Hf,
    Hf500,
}

impl Mode {
    fn hf(self) -> bool {
        matches!(self, Mode::Hf | Mode::Hf500)
    }
    fn name(self) -> &'static str {
        match self {
            Mode::FmNarrow => "FM narrow",
            Mode::FmWide => "FM wide",
            Mode::Hf => "HF 2300",
            Mode::Hf500 => "HF 500",
        }
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
enum Expect {
    /// The test passes with at least this average rate each way, bps.
    Pass(f64),
    /// A known limit: the test fails, its reason containing this.
    Limit(&'static str),
    /// A known limit at the edge: the test passes, or fails with this reason ("": any) within
    /// its time.
    Marginal(&'static str),
    /// A known limit: no link is made; after `NO_LINK_WAIT` the test is stopped and ends as
    /// cancelled before connecting.
    NoLink,
}

/// HF: a measured frequency offset is within this of the radios' tuning, Hz.
const OFFSET_TOL: f64 = 3.0;
/// How long a `NoLink` scenario calls before it is stopped, s.
const NO_LINK_WAIT: f64 = 60.0;

struct Scenario {
    name: String,
    mode: Mode,
    a: Radio,
    b: Radio,
    expect: Expect,
    /// A max speed test, and what its search must find.
    jump: Option<JumpWant>,
    /// Frames the receivers do not decode (both stations; HF).
    lost: Option<Lost>,
}

/// Data frames a receiver does not decode, whatever the channel: the levels a radio path
/// carries no frames at while its S/N reading supports them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lost {
    /// Frames at this level and above are lost.
    from: i32,
    /// Lost frames are heard as CRC-failed frames at their level (else as energy that
    /// decoded to nothing).
    failed: bool,
}

/// The engine's DSP with the frames of `lost` taken away from what it hears.
struct LossyDsp {
    dsp: ModemDsp,
    lost: Lost,
}

impl LossyDsp {
    fn spoil(&self, f: &mut Option<RxFrame>) {
        if f.as_ref().is_some_and(|x| x.crc_ok && x.level >= self.lost.from) {
            if self.lost.failed {
                let x = f.as_mut().unwrap();
                x.crc_ok = false;
                x.partial = false;
                x.payload.clear();
                x.data.clear();
                x.extra = None;
            } else {
                *f = None;
            }
        }
    }
}

impl Dsp for LossyDsp {
    fn set_mode(&mut self, bw: u32) {
        self.dsp.set_mode(bw)
    }
    fn link(&mut self, setup: &LinkSetup) {
        self.dsp.link(setup)
    }
    fn render(&mut self, burst: &BurstSpec, amp: f32) -> Rendered {
        self.dsp.render(burst, amp)
    }
    fn hear(&mut self, input: &Input, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        let mut h = self.dsp.hear(input, req, abort);
        if let Some(Heard::Frame { frame, snr, pair, .. }) = h.as_mut() {
            let had = frame.as_ref().is_some_and(|f| f.crc_ok);
            self.spoil(frame);
            if had && !frame.as_ref().is_some_and(|f| f.crc_ok) {
                *snr = None;
            }
            if let Some(p) = pair.as_mut() {
                self.spoil(&mut p.first);
            }
        }
        h
    }
    fn query(&mut self, input: &Input, q: &DspQuery) -> DspAnswer {
        self.dsp.query(input, q)
    }
    fn take_points(&mut self) -> Option<Constellation> {
        self.dsp.take_points()
    }
    fn take_offset(&mut self) -> Option<verityrf_host::offset::Sample> {
        self.dsp.take_offset()
    }
    fn take_behind(&mut self) -> Option<i64> {
        self.dsp.take_behind()
    }
    fn snr_thresholds(&self) -> Vec<f64> {
        self.dsp.snr_thresholds()
    }
}

struct Station {
    hub: Arc<Hub>,
    engine: Arc<dyn HostEngine>,
    srv: status::StatusServer,
    rd: Receiver<String>,
    wr: TcpStream,
    id: u64,
    test: Value,
    /// The status messages' last `offset_hz` while linked (HF).
    offset: Option<f64>,
}

fn station(mode: Mode, call: &str, input: Arc<Input>, output: Arc<Output>, turnaround: Option<f64>,
           lost: Option<Lost>) -> Station {
    let fm = !mode.hf();
    let mut host = Host::new();
    host.mycalls = vec![call.to_string()];
    host.fm = fm;
    if mode == Mode::Hf500 {
        host.bw = 500;
    }
    if fm {
        host.default_retries = 4;
        host.fm_bw = if mode == Mode::FmWide { "wide".into() } else { "narrow".into() };
    }
    let hub = Hub::new(host, None);
    let engine: Arc<dyn HostEngine> = if fm {
        let bw = if mode == Mode::FmWide { Bandwidth::Wide } else { Bandwidth::Narrow };
        let e = FmEngine::new(hub.clone(), input, output, FmEngineConfig { bw, ..FmEngineConfig::default() });
        e.start();
        e
    } else {
        let mut frx = FrameRx::new(500, 8, vara_dsp::table_set::TableSet::Pre2027).unwrap();
        frx.monitor = true;
        let cfg = EngineConfig { turnaround: Some(turnaround.unwrap_or(0.115)), ..EngineConfig::default() };
        let dsp: Box<dyn Dsp> = match lost {
            Some(lost) => Box::new(LossyDsp { dsp: ModemDsp::default(), lost }),
            None => Box::new(ModemDsp::default()),
        };
        let e = Engine::new(hub.clone(), input, output, cfg, dsp,
                            Box::new(ModemMonitor::new(frx, false, vara_dsp::table_set::TableSet::Pre2027)), Box::new(RealLinks));
        e.start();
        e
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), ..Default::default() };
    let srv = status::serve(&opts, hub.clone(), engine.clone()).unwrap();
    let t = ws::Target::parse(&srv.addr().to_string()).unwrap();
    let (wr, mut msgs) = ws::connect(&t, "/ws", Duration::from_secs(2)).unwrap();
    let (tx, rd) = std::sync::mpsc::channel();
    thread::spawn(move || while let Ok(m) = ws::next_text(&mut msgs) {
        if tx.send(m).is_err() {
            return;
        }
    });
    Station { hub, engine, srv, rd, wr, id: 0, test: Value::Null, offset: None }
}

impl Station {
    fn call(&mut self, mut cmd: Value) -> (bool, String) {
        self.id += 1;
        cmd["id"] = json!(self.id);
        ws::client_send(&mut self.wr, ws::OP_TEXT, cmd.to_string().as_bytes()).unwrap();
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs() < 5, "no reply to {cmd}");
            if let Some(v) = self.next() {
                if v["type"] == "reply" && v["id"] == self.id {
                    if cmd["cmd"] == "test_run" {
                        self.test = Value::Null;
                    }
                    return (v["ok"].as_bool().unwrap(), v["text"].as_str().unwrap().to_string());
                }
            }
        }
    }

    fn next(&mut self) -> Option<Value> {
        let l = self.rd.recv_timeout(Duration::from_millis(30)).ok()?;
        let v: Value = serde_json::from_str(&l).unwrap();
        if v["type"] == "test" {
            self.test = v.clone();
        }
        if v["type"] == "status" && v["state"] == "linked" && v["offset_hz"].is_number() {
            self.offset = v["offset_hz"].as_f64();
        }
        Some(v)
    }

    fn stop(&self) {
        self.engine.halt();
        self.srv.stop();
        let _ = &self.hub;
    }
}

/// What a scenario's run gave.
#[derive(Clone, Debug, Default)]
struct Outcome {
    ok: bool,
    reason: String,
    /// Average rates: A to B, B to A, bps.
    up: f64,
    down: f64,
    secs: f64,
    /// The test ended (within `limit`, or within 20 s of being stopped).
    ended: bool,
    /// It was stopped (`test_stop`) at `limit` (`NO_LINK_WAIT` for `NoLink`).
    stopped: bool,
    /// The link was made.
    connected: bool,
    timeline: Vec<String>,
    /// Each station's transmit audio (RMS, peak).
    levels: [(f64, f32); 2],
    /// Each way's time per transmit level: "A→B L1 2.1 s, ...".
    level_time: Vec<String>,
    /// Each way's time at level 1, s (A to B, B to A, as the caller counted them).
    l1: Vec<f64>,
    /// Station suggestions shown on either station's page: (id, station "A"/"B"/"link").
    sugg: Vec<(String, String)>,
    /// Test suggestions (longer test, level choice), and each way's figures, for the report.
    notes: Vec<String>,
    /// HF: each way's frequency offset at its receiver (A to B, B to A, from the caller's
    /// run), and each station's last status-port offset on the link (A, B), Hz.
    offsets: [Option<f64>; 2],
    status_offsets: [Option<f64>; 2],
    /// Each station's receiver: how far it ran behind its input at the most over the test, s
    /// (A, B).
    lags: [Option<f64>; 2],
    /// Max speed test: each way's search result and the mode's top level.
    jump: Vec<(Value, u32)>,
}

fn run(sc: &Scenario, seed: u64) -> Outcome {
    let link = radio::link(sc.a.clone(), sc.b.clone(), seed);
    let mut a = station(sc.mode, "N0CALL", link.a.input.clone(), link.a.output.clone(), sc.a.turnaround, sc.lost);
    let mut b = station(sc.mode, "N1CALL", link.b.input.clone(), link.b.output.clone(), sc.b.turnaround, sc.lost);
    thread::sleep(Duration::from_secs(1));
    let (ok, t) = b.call(json!({"cmd": "test_listen", "on": true}));
    assert!(ok, "{t}");
    let t0 = Instant::now();
    let (ok, t) = a.call(json!({"cmd": "test_run", "kind": "speed", "target": "N1CALL", "secs": sc_secs(sc),
                                "jump": sc.jump.is_some()}));
    assert!(ok, "{t}");
    let mut out = Outcome::default();
    let until = if matches!(sc.expect, Expect::NoLink) { NO_LINK_WAIT } else { limit(sc) };
    let done = |a: &mut Station, b: &mut Station, secs: f64| -> bool {
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            a.next();
            b.next();
            if a.test["role"] == "idle" && a.test["run"]["done"] == true {
                return true;
            }
        }
        false
    };
    out.ended = done(&mut a, &mut b, until);
    if !out.ended {
        // stopped by the user: it must end, and say so
        let _ = a.call(json!({"cmd": "test_stop"}));
        out.stopped = true;
        out.ended = done(&mut a, &mut b, 20.0);
    }
    let r = &a.test["run"];
    out.ok = r["ok"] == true;
    out.reason = r["reason"].as_str().unwrap_or("").to_string();
    let w = r["ways"].as_array().cloned().unwrap_or_default();
    let bps = |i: usize| w.get(i).and_then(|x| x["avg_bps"].as_f64()).unwrap_or(0.0);
    out.up = bps(0);
    out.down = bps(1);
    // the ways that ran (only they carry the key)
    out.jump = w.iter().filter(|x| x.get("jump").is_some()).map(|x| (x["jump"].clone(), x["mode_top_level"].as_u64().unwrap_or(0) as u32)).collect();
    for (x, _) in &out.jump {
        out.notes.push(format!("max speed: {x}"));
    }
    let tz = r["t0"].as_f64().unwrap_or(0.0);
    out.timeline = r["timeline"].as_array().map(|v| v.iter().map(|m| format!("{:5.1} {}",
        m["t"].as_f64().unwrap_or(0.0) - tz, m["text"].as_str().unwrap_or(""))).collect()).unwrap_or_default();
    out.connected = r["t_connect"].is_number();
    out.secs = t0.elapsed().as_secs_f64();
    out.levels = [link.a.tx_level(), link.b.tx_level()];
    // the listener's record of the same link
    let t = Instant::now();
    while t.elapsed().as_secs_f64() < 8.0 && b.test["heard"].as_array().is_none_or(|h| h.is_empty() || h[0]["done"] != true) {
        a.next();
        b.next();
    }
    let served = b.test["heard"].get(0).cloned().unwrap_or(Value::Null);
    let caller = a.test["run"].clone();
    for (run, me, other) in [(&caller, "A", "B"), (&served, "B", "A")] {
        for sg in run["suggestions"].as_array().cloned().unwrap_or_default() {
            let who = match sg["who"].as_str().unwrap_or("") { "this" => me, "other" => other, _ => "link" };
            let id = sg["id"].as_str().unwrap_or("").to_string();
            if sg["kind"] == "station" {
                if !out.sugg.iter().any(|x| x.0 == id && x.1 == who) {
                    out.sugg.push((id, who.to_string()));
                }
            } else {
                out.notes.push(format!("{me}: {id}: {}", sg["evidence"].as_str().unwrap_or("")));
            }
            if std::env::var("VERITYRF_RADIO_VERBOSE").is_ok() {
                out.notes.push(format!("{me} says [{who}] {}: {}", sg["text"].as_str().unwrap_or(""), sg["evidence"].as_str().unwrap_or("")));
            }
        }
        for w in run["ways"].as_array().cloned().unwrap_or_default() {
            let x = &w["rx"];
            out.notes.push(format!("{me} {}: off {} answered {}/{} sn {} lvl {} pk {} cr {} clip {} mer {}/{} fr {}/{} sil {} flo {} gaps {} | L{}→{} of {} supports {} limit {}: {}",
                w["label"].as_str().unwrap_or(""), x["offset"], w["bad"], w["frames"], x["snr"]["med"], x["level_db"], x["peak_db"], x["crest_db"], x["clip_pct"],
                x["mer_db"], x["mer_hi_db"], x["bad"], x["frames"], x["silent_pct"], x["floor_db"], x["gaps"],
                w["reached_level"], w["final_level"], w["mode_top_level"], w["snr_level"], w["limit"]["code"],
                w["limit"]["text"].as_str().unwrap_or("")));
        }
        let o = &run["own"];
        out.lags[if me == "A" { 0 } else { 1 }] = o["lag_s"].as_f64();
        out.notes.push(format!("{me} own: deaf {}/{} gaps {} ({} ms) ur {} late {} lag {} drv {} qe {}", o["deaf_s"], o["deaf_n"], o["gaps"],
            o["gap_ms"], o["underruns"], o["late"], o["lag_s"], o["drive_db"], o["queue_empty_pct"]));
    }
    for (i, x) in w.iter().take(2).enumerate() {
        out.offsets[i] = x["rx"]["offset"]["hz"].as_f64();
    }
    out.status_offsets = [a.offset, b.offset];
    out.l1 = w.iter().map(|x| x["levels"].as_array().and_then(|v| v.iter().find(|p| p[0] == 1))
        .and_then(|p| p[1].as_f64()).unwrap_or(0.0)).collect();
    out.level_time = w.iter().map(|x| format!("{}: {}", x["label"].as_str().unwrap_or(""),
        x["levels"].as_array().map(|v| v.iter().map(|p| format!("L{} {:.1} s", p[0], p[1].as_f64().unwrap_or(0.0)))
            .collect::<Vec<_>>().join(", ")).unwrap_or_default())).collect();
    // keep both status ports up for a look at their pages (`VERITYRF_RADIO_HOLD` s)
    if let Some(h) = std::env::var("VERITYRF_RADIO_HOLD").ok().and_then(|v| v.parse::<f64>().ok()) {
        eprintln!("hold {:.0} s: {} A http://{}/  B http://{}/", h, sc.name, a.srv.addr(), b.srv.addr());
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < h {
            a.next();
            b.next();
        }
    }
    a.stop();
    b.stop();
    link.stop();
    out
}

/// Suggestions that depend on the machine running the suite (12 scenarios at once), allowed
/// anywhere.
const LOAD: [&str; 2] = ["rx_lag", "underruns"];

/// The station suggestions a scenario must show (`id@A`, `id@B`, `id@link`, `id@any`: on
/// either station) and may show besides; None: not checked (shown in the report).
fn wanted(name: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    const NOISE_OK: &[&str] = &["rx_clip@A", "rx_clip@B"];
    const LATENCY_OK: &[&str] = &["frames_fail@A", "frames_fail@B", "ptt_tail@A", "ptt_tail@B", "snr_low@link"];
    let t: &[(&str, &[&str], &[&str])] = &[
        ("fmn clean", &[], &[]), ("fmw clean", &[], &[]), ("hf clean", &[], &[]),
        // under linkinsight's RETUNE_HZ (40 Hz) off: nothing; over it: retune
        ("hf tuned +30 Hz", &[], &[]), ("hf tuned -60 Hz", &["retune@link"], &[]),
        ("hf tuned +100 Hz", &["retune@link"], &[]), ("hf tuned -100 Hz", &["retune@link"], &[]),
        ("RX clipped", &["rx_clip@any"], &["rx_clip@A", "rx_clip@B"]),
        ("TX audio clipped", &["tx_limited@any"], &["tx_limited@A", "tx_limited@B"]),
        ("over-deviation", &["tx_limited@any"], &["tx_limited@A", "tx_limited@B"]),
        ("fmn RX level -30 dB", &["rx_low@any"], &["rx_low@A", "rx_low@B"]),
        ("hf RX level -30 dB", &["rx_low@any"], &["rx_low@A", "rx_low@B"]),
        ("hf S/N 15 dB", &[], &[]),
        ("hf RX level -25 dB, S/N 15 dB", &["rx_low@any"], &["rx_low@A", "rx_low@B"]),
        ("hf RX level -12 dB", &["rx_low@any"], &["rx_low@A", "rx_low@B"]),
        ("FT-897 ↔ IC-9700", &[], &["slow_switch@A", "slow_switch@B"]),
        ("B deviation -10 dB", &["tx_low@B"], &[]),
        ("fmn mute 0.3 s + thump", &["slow_switch@B"], &[]),
        ("fmn mute 0.5 s + thump both", &["slow_switch@A", "slow_switch@B"], &[]),
        ("fmn mute 0.5 s + thump", &["slow_switch@B"], &[]),
        ("handheld fast switch", &["slow_switch@B"], &[]),
        ("fmn handheld on-air switch", &["slow_switch@B"], &[]),
        // when the test gets past its handshake (one run in three does not)
        ("hf mute 0.1 s + thump", &["slow_switch@B"], &[]),
        // B hears little of the test: mostly no figures to exchange; when it hears enough of
        // A's turns, its slow switch back to receive is named
        ("hf mute 0.5 s + thump", &[], &["slow_switch@B"]),
        // the cut frame ends: a lower S/N, and the frames' missing ends once enough are cut
        ("output latency", &[], LATENCY_OK),
        // B's deviation is low (tx_low), A's squelch-tail bursts reach full scale (rx_clip, and
        // B's signal reads flattened: tx_limited); B's receiver is deaf through its PTT tail
        // (slow_switch) and misses an answer now and then (frames_fail)
        ("frames cut at the end, PTT tail", &[], &["slow_switch@B", "frames_fail@B", "tx_low@B", "tx_limited@B", "rx_clip@A"]),
        ("frames cut at the end", &["ptt_tail@B"], &["frames_fail@B", "tx_low@B", "tx_limited@B", "rx_clip@A"]),
        // one dropout in ~8 s mostly falls in a transmission or the 2.5 s after one, where it
        // is not told from the radio's own silence: not always seen
        ("dropouts 50-100 ms every ~8 s", &[], &["dropouts@A", "dropouts@B"]),
        ("dropouts", &["dropouts@any"], &["dropouts@A", "dropouts@B"]),
        // at 20 dB the S/N supports L8: a way that is still climbing below it (or held by
        // the level choice) gives no snr_low
        ("noise 20 dB", &[], &["snr_low@link", "rx_clip@A", "rx_clip@B"]),
        ("noise", &["snr_low@link"], NOISE_OK),
    ];
    t.iter().find(|(k, _, _)| name.contains(k)).map(|&(_, w, a)| (w, a))
}

/// Whether the suggestions shown match the scenario's (None: not checked).
fn sugg_ok(sc: &Scenario, o: &Outcome) -> Option<bool> {
    let (want, allow) = wanted(&sc.name)?;
    // a test that never got past its handshake exchanged no figures
    if want.iter().any(|w| !w.starts_with("dropouts")) && o.reason.contains("didn't answer the speed test") {
        return None;
    }
    let shown: Vec<String> = o.sugg.iter().filter(|(id, _)| !LOAD.contains(&id.as_str())).map(|(id, w)| format!("{id}@{w}")).collect();
    let has = |w: &str| match w.strip_suffix("@any") {
        Some(id) => shown.iter().any(|s| s == &format!("{id}@A") || s == &format!("{id}@B")),
        None => shown.iter().any(|s| s == w),
    };
    let all_wanted = want.iter().all(|w| has(w));
    let none_else = shown.iter().all(|s| want.contains(&s.as_str()) || allow.contains(&s.as_str())
        || want.iter().any(|w| w.strip_suffix("@any").is_some_and(|id| s.starts_with(&format!("{id}@")))));
    Some(all_wanted && none_else)
}

/// The scenarios whose every way must leave level 1 within this many seconds (FM: a link
/// that loses no frames climbs from its first answers).
fn climb_within(name: &str) -> Option<f64> {
    const L1_MAX: f64 = 8.0;
    ["fmn clean", "fmw clean", "frames cut at the end, PTT tail"].iter().any(|k| name.contains(k)).then_some(L1_MAX)
}

/// HF scenarios whose receivers must keep up with their input, and how far behind it each
/// may fall at the most, s (the input that came in while a listening window worked between
/// two waits: a failed frame's tries at every level included). Judged when at most `LAG_JOBS`
/// scenarios run at once (the engines of a run share one decode pool). Typical with two at
/// once: clean 0.07-0.08 s; S/N 6 dB 0.23-0.61 s (a due frame placed from the end of the
/// station's own burst and then tried from its onset in one window).
const LAG_BOUNDED: [(&str, f64); 2] = [("hf jump clean", 0.3), ("hf jump S/N 6 dB", 0.8)];
const LAG_JOBS: usize = 2;

/// Scenarios run at once.
static JOBS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

fn verdict(sc: &Scenario, o: &Outcome) -> (bool, String) {
    let bound = LAG_BOUNDED.iter().find(|(k, _)| sc.name.contains(k)).map(|b| b.1);
    if let Some(most) = bound.filter(|_| JOBS.get().is_some_and(|&j| j <= LAG_JOBS)) {
        for (who, l) in ["A", "B"].iter().zip(o.lags) {
            if let Some(l) = l.filter(|&l| l > most) {
                return (false, format!("{who}'s receiver ran {l:.2} s behind its input (at most {most} s)"));
            }
        }
    }
    // a max speed test's searches end within its time, and the test with them
    if sc.jump.is_some() && o.reason.contains("ran past its time limit") {
        return (false, format!("max speed: the test ran past its time limit ({})", o.reason));
    }
    if sc.jump == Some(JumpWant::Ended) {
        for (j, _) in &o.jump {
            let found = j["found_secs"].as_f64();
            let frames: u64 = j["tried"].as_array().map_or(0, |v| v.iter().filter_map(|x| x["frames"].as_u64()).sum());
            // the sender's count (no result from the receiver) ends with the way
            let limit = if j["confirmed"] == false { f64::INFINITY } else { jump_ended(sc) };
            if j["done"] != true || found.is_none_or(|f| f > limit) {
                return (false, format!("max speed: search not over within {:.0} s ({j})", jump_ended(sc)));
            }
            if frames == 0 && j["end"] != "silent" {
                return (false, format!("max speed: no frames counted ({j})"));
            }
        }
    } else if let Some(want) = sc.jump {
        if o.jump.len() < 2 {
            return (false, "max speed: not both ways ran".into());
        }
        for (j, top) in &o.jump {
            let best = j["best"].as_u64().map(|b| b as u32);
            let found = j["found_secs"].as_f64();
            let within = if matches!(want, JumpWant::Level(_)) { jump_ended(sc) } else { JUMP_FOUND };
            if found.is_none_or(|f| f > within) {
                return (false, format!("max speed: search not over within {within:.0} s ({j})"));
            }
            let good = match want {
                JumpWant::Top => best == Some(*top),
                JumpWant::Below => best.is_some_and(|b| b < *top),
                JumpWant::Ended => true,
                JumpWant::Level(l) => best == Some(l) && j["end"] == "found",
            };
            if !good {
                return (false, format!("max speed: want {want:?} (top L{top}), found {j}"));
            }
        }
    }
    if let Some(m) = climb_within(&sc.name) {
        if let Some(l) = o.l1.iter().find(|&&l| l > m) {
            return (false, format!("each way off L1 within {m:.0} s (one took {l:.1} s)"));
        }
    }
    // HF clean and tuned: each receiver's offset of the other's signal is its own tuning (the
    // radio's `rx_offset_hz`)
    if sc.mode == Mode::Hf && o.ok && (sc.name.contains("clean") || sc.name.contains("tuned")) {
        let want = [("A→B in the test", o.offsets[0], sc.b.rx_offset_hz), ("B→A in the test", o.offsets[1], sc.a.rx_offset_hz),
                    ("A's status", o.status_offsets[0], sc.a.rx_offset_hz), ("B's status", o.status_offsets[1], sc.b.rx_offset_hz)];
        for (what, got, df) in want {
            if got.is_none_or(|g| (g - df).abs() > OFFSET_TOL) {
                return (false, format!("{what}: frequency offset {got:?} Hz, the radio's {df:+} Hz"));
            }
        }
    }
    match &sc.expect {
        Expect::NoLink => {
            let good = o.ended && o.stopped && !o.connected && o.reason.contains("cancelled by the user before connecting");
            (good, "LIMIT no link (stopped cleanly)".into())
        }
        Expect::Pass(min) => {
            let good = o.ended && !o.stopped && o.ok && o.up >= *min && o.down >= *min;
            (good, format!("PASS ≥ {min:.0} bps"))
        }
        Expect::Limit(why) => {
            let good = o.ended && !o.stopped && !o.ok && o.reason.contains(why);
            (good, format!("LIMIT \"{why}\""))
        }
        Expect::Marginal(why) => {
            let good = o.ended && !o.stopped && (o.ok || o.reason.contains(why));
            (good, if why.is_empty() { "pass or a clean failure".into() } else { format!("pass or LIMIT \"{why}\"") })
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The scenarios

/// The FM radio of a station on a data port (flat audio, hardware PTT).
fn fm() -> Radio {
    Radio::ideal()
}

fn hf() -> Radio {
    Radio::ideal_hf()
}

/// A handheld through a Digirig-style interface: microphone and speaker audio (pre-/de-
/// emphasis, 300-2700 Hz), RTS PTT with a 120 ms transmit delay, squelch with an opening burst
/// and a tail, a 40 ms receive recovery, some hum, the interface's CM108 clock 120 ppm off,
/// 20 dB of FM noise.
fn handheld() -> Radio {
    Radio {
        key_delay: 0.12, pre_emph: true, de_emph: true, tx_band: Some((300.0, 2700.0)), rx_band: Some((300.0, 2700.0)),
        dev_gain: 1.4, dev_limit: Some(3.0),
        squelch: Squelch::Closed { open_s: 0.06, burst_s: 0.02, tail_s: 0.15 }, mute_s: 0.04,
        hum: 0.01, dc: 0.002, ppm: 120.0, jitter: 0.004, write_jitter: 0.004, snr_db: Some(20.0),
        ..fm()
    }
}

/// A base station with a USB codec (IC-9700-like): data audio flat, CAT PTT with 60 ms of
/// command latency the engine is told of and 25 ms of transmit delay, a fast squelch, a
/// clean receiver, its codec 20 ppm off and 10 ms jitter.
fn ic9700() -> Radio {
    Radio {
        keying: Keying::Ptt { lead: 0.05, tail: 0.02, latency: 0.06 }, ptt_delay: 0.06, key_delay: 0.025,
        unkey_delay: 0.06, rx_band: Some((100.0, 5000.0)), tx_band: Some((100.0, 5000.0)),
        squelch: Squelch::Closed { open_s: 0.03, burst_s: 0.0, tail_s: 0.0 }, mute_s: 0.05,
        ppm: -20.0, jitter: 0.01, write_jitter: 0.01, snr_db: Some(30.0),
        ..fm()
    }
}

/// A mobile on its data port (flat, 9600 port bandwidth), PTT on the data port's line with
/// 50 ms of transmit delay, squelch tail 0.1 s, a sound card 80 ppm off, 25 dB.
fn mobile() -> Radio {
    Radio {
        key_delay: 0.05, tx_band: Some((20.0, 6000.0)), rx_band: Some((20.0, 6000.0)),
        squelch: Squelch::Closed { open_s: 0.03, burst_s: 0.01, tail_s: 0.1 }, mute_s: 0.06,
        ppm: -80.0, jitter: 0.005, write_jitter: 0.005, snr_db: Some(25.0), dc: -0.01,
        ..fm()
    }
}

/// The receive side of a handheld switching back from transmit (keyed by hand): after the
/// release its audio fades out to digital zero by 0.1 s until 0.29 s, a switching thump
/// (0.2 s), the noise again, then from 1.15 s a second fade-out to digital zero from 1.23 s to
/// 2.1 s.
fn onair_switch(r: Radio) -> Radio {
    Radio { mute_s: 0.0, after_tx: vec![Fade { fade: 0.0, zero: 0.1, until: 0.29 }, Fade { fade: 1.15, zero: 1.23, until: 2.1 }],
            thump: Some((0.29, 0.2)), ..r }
}

/// A faster handheld: the first window only (zero to 0.2 s) and the thump.
fn fast_switch(r: Radio) -> Radio {
    Radio { mute_s: 0.0, after_tx: vec![Fade { fade: 0.0, zero: 0.05, until: 0.2 }], thump: Some((0.2, 0.2)), ..r }
}

/// The scenarios. Minimum rates are about half the typical rates with 12 scenarios at once:
/// the runs are in real time on a shared machine and vary by up to ~20 %.
fn scenarios() -> Vec<Scenario> {
    use Expect::*;
    use Mode::*;
    let mut v = Vec::new();
    let mut add = |name: &str, mode: Mode, a: Radio, b: Radio, expect: Expect| {
        v.push(Scenario { name: format!("{} {name}", match mode { FmNarrow => "fmn", FmWide => "fmw", Hf => "hf", Hf500 => "hf500" }),
                          mode, a, b, expect, jump: None, lost: None });
    };
    // baselines (typical: FM 3040 / 3800 bps narrow, 3920 / 4490 wide, HF 200 / 310); wide
    // must beat narrow both ways (`radio_suite` checks)
    add("clean", FmNarrow, fm(), fm(), Pass(1500.0));
    add("clean", FmWide, fm(), fm(), Pass(1900.0));
    add("clean", Hf, hf(), hf(), Pass(100.0));
    add("clean", Hf500, hf(), hf(), Pass(60.0));
    // a pair on SSB: A an FT-897 (back on receive 0.15 s after its PTT release, PTT lead
    // 0.2 s, its audio 80 ms later than its engine knows: the last 60 ms of each transmission
    // cut), B an IC-9700 over USB (CAT PTT, receive digital zero while it transmits,
    // modem.turnaround 0.3 s), both through SSB filters
    let ft897 = Radio { keying: Keying::Ptt { lead: 0.2, tail: 0.02, latency: 0.0 }, mute_s: 0.15, out_latency: 0.08,
                        tx_band: Some((300.0, 2700.0)), rx_band: Some((300.0, 2700.0)), snr_db: Some(25.0), ..hf() };
    let ic9700hf = Radio { keying: Keying::Ptt { lead: 0.05, tail: 0.02, latency: 0.06 }, ptt_delay: 0.06, key_delay: 0.025,
                           unkey_delay: 0.06, mute_s: 0.05, tx_band: Some((300.0, 2700.0)), rx_band: Some((300.0, 2700.0)),
                           snr_db: Some(25.0), turnaround: Some(0.3), jitter: 0.01, write_jitter: 0.01, ..hf() };
    // 170-175 / 355-420 bps, the cut ends costing repeats: at 500 Hz once in two past its time
    add("FT-897 ↔ IC-9700 (on air)", Hf500, ft897.clone(), ic9700hf.clone(), Marginal("ran past its time limit"));
    add("FT-897 ↔ IC-9700 (on air)", Hf, ft897.clone(), ic9700hf.clone(), Pass(100.0));
    // A's PTT tail 100 ms: its transmissions whole
    let ft897t2 = Radio { keying: Keying::Ptt { lead: 0.2, tail: 0.2, latency: 0.0 }, ..ft897.clone() };
    let ft897t = Radio { keying: Keying::Ptt { lead: 0.2, tail: 0.1, latency: 0.0 }, ..ft897 };
    add("FT-897 tail 100 ms ↔ IC-9700 (on air)", Hf500, ft897t, ic9700hf.clone(), Pass(60.0));

    // B's receiver with its AGC holding signals near its own noise: with no signal (after its
    // own transmissions) its noise is 27 dB over the noise under a signal, 6-7 dB under A's
    // frames, so a frame arrives with a few dB of energy over it; after a signal the AGC holds
    // the noise down, rising 60 dB/s. A's frame starts ~0.45 s after B's answers end (its
    // turnaround 0.5 s in the model)
    let a = Radio { turnaround: Some(0.5), ..ft897t2 };
    let b = Radio { agc_idle: Some((27.0, 60.0)), ..ic9700hf };
    add("FT-897 tail 200 ms → IC-9700 at full gain between frames (on air)", Hf, a, b, Pass(140.0));
    // a receiver (both stations) at the codec's floor while transmitting (-96 dBFS, not
    // digital zero), its noise (-45 dBFS) 30 dB down after each transmission, back over
    // 1.3 s (an AGC held down by its own signal): a busy link's windows hold almost none of
    // its noise
    let agc = Radio { rx_floor: 1.6e-5, agc: Some((30.0, 1.3)), snr_db: Some(25.0), ..hf() };
    add("receiver -96 dBFS in TX, AGC 1.3 s", Hf, agc.clone(), agc.clone(), Pass(100.0));
    add("receiver -96 dBFS in TX, AGC 1.3 s", Hf500, agc.clone(), agc, Pass(60.0));

    // TX→RX: the receiver muted after its station's own transmission (B, or both), a thump
    let muted = |s: f64| Radio { mute_s: s, thump: Some((s, 0.2)), ..fm() };
    add("mute 0.3 s + thump", FmNarrow, fm(), muted(0.3), Pass(1000.0));
    add("mute 0.5 s + thump", FmNarrow, fm(), muted(0.5), Pass(900.0));
    // typical 1630 / 2060: B's acks after A's data are heard late
    add("mute 0.5 s + thump both", FmNarrow, muted(0.5), muted(0.5), Pass(800.0));
    add("handheld fast switch", FmNarrow, fm(), fast_switch(fm()), Pass(1000.0));
    // the second zero window (1.23-2.1 s) takes the end of every long reply; control
    // replies (code in their last 0.21 s, ~0.95 s after the release) land in the gap between;
    // with 30 s for the handshake: ~2100 / 2520
    add("handheld on-air switch", FmNarrow, fm(), onair_switch(fm()), Pass(1000.0));
    // ~150-210 / 320; the thump (12 Hz) is under the link input's level high-pass
    add("mute 0.1 s + thump", Hf, hf(), Radio { mute_s: 0.1, thump: Some((0.1, 0.2)), ..hf() },
        Marginal("didn't answer the speed test"));
    // HF replies 0.115 s after the frame: a receiver deaf for 0.5 s misses each one (B hears
    // the speed test request now and then, none of its frames: the test fails either way)
    add("mute 0.5 s + thump", Hf, hf(), Radio { mute_s: 0.5, thump: Some((0.5, 0.2)), ..hf() },
        Marginal(""));

    // RX→TX: keying delay, PTT latency, VOX
    for d in [0.05, 0.15, 0.3] {
        let r = Radio { key_delay: d, ..fm() };
        add(&format!("key delay {:.0} ms", d * 1e3), FmNarrow, r.clone(), r, Pass(900.0));
    }
    let r = Radio { key_delay: 0.3, keying: Keying::Ptt { lead: 0.35, tail: 0.02, latency: 0.0 }, ..fm() };
    add("key delay 300 ms, lead 350 ms", FmNarrow, r.clone(), r, Pass(900.0));
    let r = Radio { key_delay: 0.05, ..hf() };
    add("key delay 50 ms", Hf, r.clone(), r, Pass(100.0));
    // 100 ms of each HF frame's start lost: the data turns stall (the test runs past its time
    // at ~80 / 290 bps, or completes after 95 s)
    let r = Radio { key_delay: 0.15, ..hf() };
    add("key delay 150 ms", Hf, r.clone(), r, Marginal(""));
    let r = Radio { key_delay: 0.15, keying: Keying::Ptt { lead: 0.2, tail: 0.02, latency: 0.0 }, ..hf() };
    add("key delay 150 ms, lead 200 ms", Hf, r.clone(), r, Pass(90.0));
    let r = Radio { keying: Keying::Ptt { lead: 0.05, tail: 0.02, latency: 0.1 }, ptt_delay: 0.1, ..fm() };
    add("PTT latency 100 ms (known)", FmNarrow, r.clone(), r, Pass(900.0));
    let r = Radio { ptt_delay: 0.1, ..fm() };
    add("PTT latency 100 ms (unknown)", FmNarrow, r.clone(), r, Pass(900.0));
    let r = Radio { keying: Keying::Vox { attack: 0.03, hang: 0.25 }, ..fm() };
    add("VOX 30 ms / hang 250 ms", FmNarrow, r.clone(), r, Pass(900.0));

    // output latency the engine does not know of: hardware PTT released 45 ms after the audio
    // the engine placed, so any more cuts the end of every frame
    for l in [0.05, 0.1] {
        let r = Radio { out_latency: l, ..fm() };
        add(&format!("output latency {:.0} ms", l * 1e3), FmNarrow, r.clone(), r, Pass(900.0));
    }
    // 105 ms of every frame's end lost: 690-1565 / 665-1650 bps in 86-101 s, once past its
    // time, once the request unanswered
    let r = Radio { out_latency: 0.15, ..fm() };
    add("output latency 150 ms", FmNarrow, r.clone(), r, Marginal(""));
    let r = Radio { out_latency: 0.1, ..hf() };
    add("output latency 100 ms", Hf, r.clone(), r, Pass(90.0));
    // B's transmitter released 60 ms before its audio has played (80 ms of output latency it
    // does not know of, its PTT tail 20 ms), A's squelch closing with a 0.2 s noise burst 18 dB
    // over B's signal: the last symbols of each of B's frames are lost, which B's long frames
    // survive and the short first frame of each of its turns does not; after a lost frame the
    // receiving side climbs only once it has 12 good frames for each lost one, so B→A stays at
    // L1. A PTT tail of 100 ms covers it (B's receiver then deaf ~0.1 s after its audio).
    let a = Radio { squelch: Squelch::Closed { open_s: 0.02, burst_s: 0.0, tail_s: 0.2 }, noise_rms: 0.15, ..fm() };
    let b = Radio { out_latency: 0.08, dev_gain: 0.12, ..fm() };
    add("B's frames cut at the end", FmNarrow, a.clone(), b.clone(), Marginal(""));
    let b = Radio { keying: Keying::Ptt { lead: 0.05, tail: 0.1, latency: 0.0 }, ..b };
    add("B's frames cut at the end, PTT tail 100 ms", FmNarrow, a, b, Pass(1000.0));
    // both receivers' squelch tails: 0.25 s of noise 9 dB over the signal from the carrier's
    // drop, which comes as the audio ends (20 ms of output latency against the 20 ms PTT
    // tail): a one-frame QAM transmission is still answered at once, not held a frame's length
    // for a second frame
    let r = Radio { squelch: Squelch::Closed { open_s: 0.02, burst_s: 0.0, tail_s: 0.25 }, noise_rms: 0.42,
                    out_latency: 0.02, ..fm() };
    add("squelch tail 0.25 s +9 dB", FmNarrow, r.clone(), r.clone(), Pass(3500.0));
    add("squelch tail 0.25 s +9 dB", FmWide, r.clone(), r, Pass(4000.0));

    // levels: clipping and over-deviation
    let r = Radio { rx_gain: 4.0, ..fm() };
    add("RX clipped (+12 dB into the card)", FmNarrow, r.clone(), r, Pass(900.0));
    // the link holds at ~750-1080 / 850 bps; the radio's deviation set for its clipped audio
    // (the far end hears it at about the usual level)
    let r = Radio { tx_drive: 6.0, dev_gain: 1.0 / 6.0, ..fm() };
    add("TX audio clipped (+16 dB into the radio)", FmNarrow, r.clone(), r, Pass(350.0));
    let r = Radio { dev_gain: 2.0, dev_limit: Some(2.0), ..fm() };
    add("over-deviation +6 dB, limiter", FmNarrow, r.clone(), r.clone(), Pass(350.0));
    add("over-deviation +6 dB, limiter", FmWide, r.clone(), r, Pass(350.0));
    let r = Radio { rx_gain: 4.0, ..hf() };
    add("RX clipped (+12 dB)", Hf, r.clone(), r, Pass(100.0));
    // the receive audio 30 dB under the engine's level into the card (-46 dBFS)
    let r = Radio { rx_gain: 0.03, ..fm() };
    add("RX level -30 dB", FmNarrow, r.clone(), r, Marginal(""));
    // the HF receive audio 30 dB down (-50 dBFS) over a near-silent input (-100 dBFS), and 25 dB
    // down (-45 dBFS) at 15 dB S/N against the same S/N at the engine's level: the same rates
    // (211 / 321 bps)
    let r = Radio { rx_gain: 0.03, ..hf() };
    add("RX level -30 dB", Hf, r.clone(), r, Pass(100.0));
    let r = Radio { snr_db: Some(15.0), ..hf() };
    add("S/N 15 dB", Hf, r.clone(), r, Pass(100.0));
    let r = Radio { snr_db: Some(15.0), rx_gain: 0.056, ..hf() };
    add("RX level -25 dB, S/N 15 dB", Hf, r.clone(), r, Pass(100.0));
    let r = Radio { rx_gain: 0.25, ..hf() };
    add("RX level -12 dB", Hf, r.clone(), r, Pass(100.0));
    // B's deviation 10 dB low: A hears it at 20 dB S/N, B hears A at 30
    let a = Radio { snr_db: Some(30.0), ..fm() };
    let b = Radio { dev_gain: 0.316, snr_db: Some(30.0), ..fm() };
    add("B deviation -10 dB (30 dB noise)", FmNarrow, a, b, Marginal(""));

    // emphasis and audio filters
    let r = Radio { pre_emph: true, de_emph: true, ..fm() };
    add("pre-/de-emphasis", FmNarrow, r.clone(), r, Pass(1500.0));
    let a = Radio { pre_emph: true, ..fm() };
    add("pre-emphasis, no de-emphasis", FmNarrow, a, fm(), Pass(1500.0));
    let r = Radio { tx_band: Some((300.0, 2700.0)), rx_band: Some((300.0, 2700.0)), ..fm() };
    add("band-pass 300-2700", FmNarrow, r.clone(), r.clone(), Pass(1500.0));
    add("band-pass 300-2700", FmWide, r.clone(), r, Pass(1900.0));
    let r = Radio { tx_band: Some((300.0, 2700.0)), rx_band: Some((300.0, 2700.0)), ..hf() };
    add("band-pass 300-2700", Hf, r.clone(), r, Pass(100.0));

    // FM noise and quieting (S/N in the audio band against the engine's level)
    let r = Radio { snr_db: Some(20.0), ..fm() };
    add("noise 20 dB", FmNarrow, r.clone(), r, Pass(1200.0));
    // 12 dB: ~1440-1820 / 1570-2090 bps; 8 dB ~550-730 / 610-840 and with clicks ~410-730 /
    // 475-840, both ending at the edge of the speed test's time (~84 s; about half the runs
    // past it)
    let r = Radio { snr_db: Some(12.0), ..fm() };
    add("noise 12 dB", FmNarrow, r.clone(), r.clone(), Pass(700.0));
    // wide at 12 dB: ~1400-1900 / 1150-1700 bps, about one run in three past the test's time
    add("noise 12 dB", FmWide, r.clone(), r, Marginal("ran past its time limit"));
    let r = Radio { snr_db: Some(8.0), ..fm() };
    add("noise 8 dB", FmNarrow, r.clone(), r, Marginal("ran past its time limit"));
    let r = Radio { snr_db: Some(8.0), clicks: 3.0, ..fm() };
    add("noise 8 dB with clicks", FmNarrow, r.clone(), r, Marginal("ran past its time limit"));

    // squelch
    let r = Radio { squelch: Squelch::Closed { open_s: 0.02, burst_s: 0.0, tail_s: 0.2 }, ..fm() };
    add("squelch tail 200 ms", FmNarrow, r.clone(), r, Pass(1500.0));
    let r = Radio { squelch: Squelch::Closed { open_s: 0.12, burst_s: 0.06, tail_s: 0.0 }, ..fm() };
    add("squelch opening 120 ms, burst 60 ms", FmNarrow, r.clone(), r, Pass(1300.0));
    let r = Radio { squelch: Squelch::Open, ..fm() };
    add("squelch open", FmNarrow, r.clone(), r, Pass(1500.0));

    // sound card
    let a = Radio { ppm: 200.0, ..fm() };
    let b = Radio { ppm: -200.0, ..fm() };
    add("sound cards +200/-200 ppm", FmNarrow, a.clone(), b.clone(), Pass(1500.0));
    add("sound cards +200/-200 ppm", FmWide, a, b, Pass(1900.0));
    let a = Radio { ppm: 200.0, ..hf() };
    let b = Radio { ppm: -200.0, ..hf() };
    add("sound cards +200/-200 ppm", Hf, a, b, Pass(100.0));
    for j in [0.01, 0.02] {
        let r = Radio { jitter: j, ..fm() };
        add(&format!("input jitter {:.0} ms", j * 1e3), FmNarrow, r.clone(), r, Pass(1500.0));
        let r = Radio { write_jitter: j, ..fm() };
        add(&format!("output jitter {:.0} ms", j * 1e3), FmNarrow, r.clone(), r, Pass(1500.0));
    }
    let r = Radio { jitter: 0.01, write_jitter: 0.01, ..hf() };
    add("jitter 10 ms in and out", Hf, r.clone(), r, Pass(100.0));
    // FM 830-2190 / 1255-2750 bps, once in three past its time; HF 120-195 / 140-320, once
    // past its time
    let r = Radio { dropout_every: 4.0, dropout_len: (0.05, 0.3), ..fm() };
    add("dropouts 50-300 ms every ~4 s", FmNarrow, r.clone(), r, Marginal(""));
    let r = Radio { dropout_every: 4.0, dropout_len: (0.05, 0.3), ..hf() };
    add("dropouts 50-300 ms every ~4 s", Hf, r.clone(), r, Marginal(""));
    let r = Radio { dropout_every: 8.0, dropout_len: (0.05, 0.1), ..fm() };
    add("dropouts 50-100 ms every ~8 s", FmNarrow, r.clone(), r, Pass(1500.0));

    // hum and DC at the sound card input
    let r = Radio { hum: 0.1, dc: 0.05, ..fm() };
    add("hum 0.1 + DC 0.05", FmNarrow, r.clone(), r, Pass(1500.0));
    let r = Radio { hum: 0.01, dc: 0.01, ..hf() };
    add("hum 0.01 + DC 0.01", Hf, r.clone(), r, Pass(100.0));
    // HF block levels leave out DC and hum (a high-pass on the level path while they are a
    // material part of the floor)
    let r = Radio { dc: 0.05, ..hf() };
    add("DC 0.05", Hf, r.clone(), r, Pass(60.0));
    let r = Radio { hum: 0.03, ..hf() };
    add("hum 0.03", Hf, r.clone(), r, Pass(60.0));
    let r = Radio { hum: 0.1, dc: 0.05, ..hf() };
    add("hum 0.1 + DC 0.05", Hf, r.clone(), r, Pass(60.0));

    // HF receivers tuned off each other (B's dial +df from A's: A hears B df low, B hears A
    // df high); every connect request and control burst, and the frames, off frequency
    // (typical ~200 / 310 at every df in ±30…±100, as clean)
    for df in [30.0, -60.0, 100.0, -100.0] {
        add(&format!("tuned {df:+} Hz"), Hf, Radio { rx_offset_hz: -df, ..hf() }, Radio { rx_offset_hz: df, ..hf() },
            Pass(100.0));
    }

    // station profiles
    add("IC-9700 ↔ mobile", FmNarrow, ic9700(), mobile(), Pass(1100.0));
    add("IC-9700 ↔ mobile", FmWide, ic9700(), mobile(), Pass(1100.0));
    // typical ~2420 / 820: the handheld's limiter and emphasis
    add("IC-9700 ↔ handheld", FmNarrow, ic9700(), handheld(), Pass(400.0));
    add("handheld ↔ IC-9700", FmNarrow, handheld(), ic9700(), Pass(350.0));
    add("IC-9700 ↔ handheld, fast switch", FmNarrow, ic9700(), fast_switch(handheld()), Pass(400.0));
    // 310-1590 / 795
    add("IC-9700 ↔ handheld, on-air switch", FmNarrow, ic9700(), onair_switch(handheld()), Pass(150.0));
    // typical 386 / 460
    add("handheld ↔ handheld", FmNarrow, handheld(), handheld(), Pass(180.0));

    // max speed test: each receiver steers the sender to the level its S/N predicts and
    // brackets from there
    let noisy = Radio { snr_db: Some(12.0), ..fm() };
    for (name, mode, r, expect, want) in [
        ("jump clean", Hf, hf(), Pass(100.0), JumpWant::Top),
        ("jump clean", FmNarrow, fm(), Pass(1500.0), JumpWant::Top),
        ("jump noise 12 dB", FmNarrow, noisy, Pass(700.0), JumpWant::Below),
    ] {
        v.push(Scenario { name: format!("{} {name}", if mode == Hf { "hf" } else { "fmn" }), mode, a: r.clone(), b: r,
                          expect, jump: Some(want), lost: None });
    }
    // max speed test where the top levels carry no frames though the S/N reading supports
    // them (each receiver steers to L16 first): every failure answered (a repeat request, or
    // the poll after a frame that decoded to nothing), L16 and L15 judged failed, L14 found,
    // the link carrying data there (typical: found in 67-82 s of the way, 1300-1480 bps)
    for (name, failed) in [("jump L15 and up lost (CRC failed)", true), ("jump L15 and up lost (nothing decoded)", false)] {
        v.push(Scenario { name: format!("hf {name}"), mode: Hf, a: hf(), b: hf(), expect: Pass(100.0),
                          jump: Some(JumpWant::Level(14)), lost: Some(Lost { from: 15, failed }) });
    }
    // the same with L11 and up lost (L10 carries; the climb +4 from L6 jumps past it): the
    // failures on the way up judge the target and the levels between, and the rest of the way
    // is held at L10 (the link's own adaptation would climb L9 -> L13 after every good frame,
    // a frame lost unheard repeated at L9 each ~11 s, and the drain outlast the test).
    // Typical: L10 found in 76-82 s of the way, 740-1090 bps
    for (name, failed) in [("jump L11 and up lost (CRC failed)", true), ("jump L11 and up lost (nothing decoded)", false)] {
        v.push(Scenario { name: format!("hf {name}"), mode: Hf, a: hf(), b: hf(), expect: Pass(100.0),
                          jump: Some(JumpWant::Level(10)), lost: Some(Lost { from: 11, failed }) });
    }
    // max speed test with frames lost: the search ends within its time and counts the frames
    let cut_a = Radio { squelch: Squelch::Closed { open_s: 0.02, burst_s: 0.0, tail_s: 0.2 }, noise_rms: 0.15, ..fm() };
    let cut_b = Radio { out_latency: 0.08, dev_gain: 0.12, ..fm() };
    let drop_fm = Radio { dropout_every: 4.0, dropout_len: (0.05, 0.3), ..fm() };
    let drop_hf = Radio { dropout_every: 4.0, dropout_len: (0.05, 0.3), ..hf() };
    let n8 = Radio { snr_db: Some(8.0), ..fm() };
    let thump = Radio { mute_s: 0.5, thump: Some((0.5, 0.2)), ..hf() };
    for (name, mode, a, b) in [
        ("jump B's frames cut at the end", FmNarrow, cut_a, cut_b),
        ("jump dropouts 50-300 ms every ~4 s", FmNarrow, drop_fm.clone(), drop_fm),
        ("jump noise 8 dB", FmNarrow, n8.clone(), n8),
        ("jump dropouts 50-300 ms every ~4 s", Hf, drop_hf.clone(), drop_hf),
        ("jump mute 0.5 s + thump", Hf, hf(), thump),
        ("jump S/N 6 dB", Hf, Radio { snr_db: Some(6.0), ..hf() }, Radio { snr_db: Some(6.0), ..hf() }),
    ] {
        v.push(Scenario { name: format!("{} {name}", if mode == Hf { "hf" } else { "fmn" }), mode, a, b,
                          expect: Marginal(""), jump: Some(JumpWant::Ended), lost: None });
    }
    v
}

#[test]
fn radio_suite() {
    if std::env::var("VERITYRF_RADIO_SUITE").map_or(true, |v| v != "1") {
        eprintln!("radio suite: set VERITYRF_RADIO_SUITE=1 to run it");
        return;
    }
    if std::env::var("VERITYRF_RADIO_LOG").is_ok() {
        struct L(Instant);
        impl log::Log for L {
            fn enabled(&self, m: &log::Metadata) -> bool {
                m.level() <= log::Level::Debug && m.target().starts_with("verityrf_host")
            }
            fn log(&self, r: &log::Record) {
                if self.enabled(r.metadata()) {
                    eprintln!("{:8.3} {:?} {}", self.0.elapsed().as_secs_f64(), thread::current().id(), r.args());
                }
            }
            fn flush(&self) {}
        }
        let _ = log::set_boxed_logger(Box::new(L(Instant::now())));
        log::set_max_level(log::LevelFilter::Debug);
    }
    let only: Vec<String> = std::env::var("VERITYRF_RADIO_ONLY").map(|s| s.split(',').map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty()).collect()).unwrap_or_default();
    let jobs: usize = std::env::var("VERITYRF_RADIO_JOBS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let all: Vec<Scenario> = scenarios().into_iter()
        .filter(|s| only.is_empty() || only.iter().any(|w| s.name.contains(w.as_str()))).collect();
    let n = all.len();
    let _ = JOBS.set(jobs.min(n));
    let all = Arc::new(all);
    let results: Arc<Mutex<Vec<Option<Outcome>>>> = Arc::new(Mutex::new(vec![None; n]));
    let next = Arc::new(Mutex::new(0usize));
    let t0 = Instant::now();
    let workers: Vec<_> = (0..jobs.min(n)).map(|_| {
        let (all, results, next) = (all.clone(), results.clone(), next.clone());
        thread::spawn(move || loop {
            let i = {
                let mut k = next.lock().unwrap();
                let i = *k;
                *k += 1;
                i
            };
            if i >= all.len() {
                return;
            }
            let sc = &all[i];
            let o = run(sc, 1000 + i as u64);
            let (good, _) = verdict(sc, &o);
            let good = good && sugg_ok(sc, &o) != Some(false);
            eprintln!("[{:5.0} s] {:<45} {} ok={} {:.0}/{:.0} bps {:.1} s {}", t0.elapsed().as_secs_f64(), sc.name,
                      if good { "as expected" } else { "UNEXPECTED" }, o.ok, o.up, o.down, o.secs, o.reason);
            eprintln!("      tx levels: A rms {:.3} peak {:.2}, B rms {:.3} peak {:.2}", o.levels[0].0, o.levels[0].1,
                      o.levels[1].0, o.levels[1].1);
            eprintln!("      suggestions: {:?}", o.sugg);
            for l in &o.notes {
                eprintln!("      {l}");
            }
            if !good || std::env::var("VERITYRF_RADIO_VERBOSE").is_ok() {
                for l in &o.level_time {
                    eprintln!("      {l}");
                }
                for l in &o.timeline {
                    eprintln!("      {l}");
                }
            }
            results.lock().unwrap()[i] = Some(o);
        })
    }).collect();
    for w in workers {
        w.join().unwrap();
    }
    let results = results.lock().unwrap();
    let mut bad = Vec::new();
    eprintln!("\n| scenario | mode | expected | result | A→B bps | B→A bps | s | reason | suggestions |");
    eprintln!("|---|---|---|---|---|---|---|---|---|");
    for (sc, o) in all.iter().zip(results.iter()) {
        let o = o.as_ref().unwrap();
        let (good, exp) = verdict(sc, o);
        let sg = sugg_ok(sc, o);
        let shown = o.sugg.iter().map(|(id, w)| format!("{id}@{w}")).collect::<Vec<_>>().join(" ");
        let shown = match sg { Some(true) => format!("{shown} (as expected)"), Some(false) => format!("{shown} UNEXPECTED, want {:?}", wanted(&sc.name).map(|w| w.0)), None => shown };
        if sg == Some(false) {
            bad.push(format!("{}: suggestions", sc.name));
        }
        eprintln!("| {} | {} | {} | {} | {:.0} | {:.0} | {:.1} | {} | {shown} |", sc.name, sc.mode.name(), exp,
                  if !o.ended { "no end".to_string() } else if o.stopped && !matches!(sc.expect, Expect::NoLink) { "stopped at the limit".into() } else if good { "as expected".into() } else { "UNEXPECTED".into() },
                  o.up, o.down, o.secs, if o.ok { "" } else { &o.reason });
        if !good {
            bad.push(sc.name.clone());
        }
    }
    // on a clean link wide carries more than narrow both ways
    let clean = |m: Mode| all.iter().zip(results.iter()).find(|(sc, _)| sc.mode == m && sc.name.ends_with(" clean"))
        .and_then(|(_, o)| o.as_ref()).map(|o| (o.up, o.down));
    if let (Some(n), Some(w)) = (clean(Mode::FmNarrow), clean(Mode::FmWide)) {
        if !(w.0 > n.0 && w.1 > n.1) {
            eprintln!("FM clean: wide {:.0} / {:.0} bps not above narrow {:.0} / {:.0}", w.0, w.1, n.0, n.1);
            bad.push("FM clean: wide not above narrow".into());
        }
    }
    eprintln!("\n{n} scenarios in {:.0} s, {} unexpected", t0.elapsed().as_secs_f64(), bad.len());
    assert!(bad.is_empty(), "unexpected: {bad:?}");
}
