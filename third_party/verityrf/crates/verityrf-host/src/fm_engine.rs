//! The VARA FM engine: one [`verityrf_fm::station::Station`] on the sound card's input clock,
//! its transmissions played on the output with PTT placed on the audio, and its reports turned
//! into the host lines (PENDING, CONNECTED ... NARROW|WIDE, LINK REGISTERED, BUFFER, SN,
//! BITRATE, PTT, BUSY, DISCONNECTED) and data-port bytes. The host settings (calls, LISTEN,
//! CHAT, COMPRESSION, RETRIES, registration, drive level) are read from the hub's `Host`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;

use verityrf_audio::{now, Edge, Input, Output, BLOCK, RATE};
use verityrf_fm::arq::{Compression, Config as FmConfig, HostEvent};
use verityrf_fm::control::code;
use verityrf_fm::level::Bandwidth;
use verityrf_fm::rx::sense::{SenseView, Sensitivity};
use verityrf_fm::station::{Report, Station, TxJob};

use crate::commands::{Clean, EngineControl, EngineView};
use crate::engine::HostEngine;
use crate::hub::{FrameEdges, Hub, HubOut};
use crate::iface::Constellation;
use crate::lights::{LightEvent, Lit};

/// Engine settings.
#[derive(Debug, Clone)]
pub struct FmEngineConfig {
    /// FM narrow or wide (what this station asks for and accepts).
    pub bw: Bandwidth,
    /// The gap from the end of a heard transmission to this station's reply on the air, s.
    pub turnaround: f64,
    /// Seconds after the last activity before BUSY OFF.
    pub busy_hold: f64,
    /// The KISS port is served: broadcasts are heard and sent.
    pub kiss: bool,
    /// Digipeat links naming this call as a via ("": off).
    pub digipeater: String,
    /// How readily heard sound makes the channel busy.
    pub busy: Sensitivity,
    /// The protocol's table set.
    pub set: vara_dsp::table_set::TableSet,
}

impl Default for FmEngineConfig {
    fn default() -> Self {
        Self { bw: Bandwidth::Narrow, turnaround: 0.1, busy_hold: 1.0, kiss: false, digipeater: String::new(),
               busy: Sensitivity::Normal, set: Default::default() }
    }
}

/// The host settings the station was last configured with.
#[derive(Debug, Clone, PartialEq)]
struct Applied {
    mycalls: Vec<String>,
    chat: bool,
    compression: Compression,
    retries: u32,
    listen: bool,
    drive: i64,
}

/// A host request, carried out by the receive loop (the command port holds the host lock).
enum Op {
    Connect(String, String, Vec<String>),
    Disconnect,
    Abort,
    Drop,
}

/// What the FM host interface reports with the PTT ON of the transmission that follows a
/// reception: the lines before PTT ON, those after it, and the received data (delivered just
/// after it).
#[derive(Default)]
struct Held {
    pre: Vec<String>,
    post: Vec<String>,
    data: Vec<Vec<u8>>,
    since: Option<f64>,
}

/// Received data reaches the data port this long after the reply's PTT ON, s.
const DELIVER_AFTER: f64 = 0.18;
/// Held lines go out on their own after this long without a transmission, s.
const HOLD_MAX: f64 = 2.0;
/// The receive loop at rest on a dead input looks again for host requests this often, s.
pub const DEAD_WAIT: f64 = 0.25;

struct St {
    st: Station,
    ops: Vec<Op>,
    ended: bool,
    /// Input-clock sample of the station's time 0.
    base: i64,
    applied: Option<Applied>,
    linked: bool,
    requested: bool,
    last_activity: f64,
    last_heard: f64,
    /// When the last BUSY OFF went out.
    last_off: f64,
    unencrypted_told: bool,
    /// The block just fed is one of the station's own transmissions or its guard (the receiver's
    /// recovery after it): the channel sense's view of it is not another station.
    own: bool,
    /// The gap before the station's next transmission last given to the rig (station time).
    gap: Option<i64>,
}

pub struct FmEngine {
    pub hub: Arc<Hub>,
    pub input: Arc<Input>,
    pub output: Arc<Output>,
    pub cfg: FmEngineConfig,
    st: Mutex<St>,
    /// Lines that go out with the next PTT ON: before it, after it, data delivered after it.
    tx_lines: Mutex<Held>,
    /// The BUSY line's state.
    busy: AtomicBool,
    /// The busy detection setting (applied to the station by the receive loop).
    sens: Mutex<Sensitivity>,
    /// What the channel sense saw at the last block.
    sense: Mutex<SenseView>,
    jobs: Mutex<Option<mpsc::Sender<TxJob>>>,
    /// `halt` was called: the receive loop ends (the transmit thread ends with `jobs`).
    halted: AtomicBool,
    /// How far the receive loop is behind the input.
    lag: crate::system::RxLag,
    me: Weak<FmEngine>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn f1(v: f64) -> String {
    format!("{:.1}", v)
}

impl FmEngine {
    pub fn new(hub: Arc<Hub>, input: Arc<Input>, output: Arc<Output>, cfg: FmEngineConfig) -> Arc<Self> {
        output.mark_on(input.clone());
        let mut fc = FmConfig::new(cfg.bw, "");
        fc.seed = now().to_bits();
        fc.set = cfg.set;
        let mut station = Station::new(fc);
        station.gap = (cfg.turnaround * RATE as f64) as i64;
        station.set_kiss_rx(cfg.kiss);
        station.set_digipeater(&cfg.digipeater);
        station.set_busy_sensitivity(cfg.busy);
        let sens = cfg.busy;
        Arc::new_cyclic(|me| Self {
            hub,
            input,
            output,
            cfg,
            st: Mutex::new(St {
                st: station,
                ops: Vec::new(),
                ended: false,
                base: 0,
                applied: None,
                linked: false,
                requested: false,
                last_activity: 0.0,
                last_heard: 0.0,
                last_off: f64::NEG_INFINITY,
                unencrypted_told: false,
                own: false, gap: None,
            }),
            tx_lines: Mutex::new(Held::default()),
            busy: AtomicBool::new(false),
            sens: Mutex::new(sens),
            sense: Mutex::new(SenseView::default()),
            jobs: Mutex::new(None),
            halted: AtomicBool::new(false),
            lag: crate::system::RxLag::continuous(),
            me: me.clone(),
        })
    }

    fn st(&self) -> MutexGuard<'_, St> {
        lock(&self.st)
    }

    /// Start the receive loop and the transmit thread.
    pub fn start(self: &Arc<Self>) {
        let (tx, rx) = mpsc::channel::<TxJob>();
        *lock(&self.jobs) = Some(tx);
        let e = self.clone();
        thread::Builder::new().name("verityrf-fm-tx".into()).spawn(move || e.tx_loop(rx)).unwrap();
        let e = self.clone();
        thread::Builder::new().name("verityrf-fm-rx".into()).spawn(move || e.rx_loop()).unwrap();
    }

    fn host_settings(&self) -> Applied {
        {
            let h = self.hub.host();
            Applied {
                mycalls: h.mycalls.clone(),
                chat: h.chat,
                compression: Compression::parse(&h.compression).unwrap_or(Compression::Text),
                retries: h.tries().max(1),
                listen: h.listen,
                drive: h.drive,
            }
        }
    }

    fn sync_host(&self, s: &mut St, a: Applied) {
        if s.applied.as_ref() == Some(&a) {
            return;
        }
        let old = s.applied.replace(a.clone());
        if old.as_ref().map(|o| o.listen) != Some(a.listen) {
            s.st.set_listen(a.listen);
        }
        s.st.drive_db = a.drive as f64;
        let bw = self.cfg.bw;
        s.st.configure(|c| {
            c.bw = bw;
            c.host.mycalls = a.mycalls.clone();
            c.host.chat = a.chat;
            c.host.compression = a.compression;
            c.host.retries = a.retries;
        });
    }

    fn rx_loop(&self) {
        let mut pos = self.input.n();
        self.st().base = pos;
        let mut clip = ClipWatch::default();
        while !self.halted.load(Ordering::SeqCst) {
            if let Some(t) = clip.check(self.input.clip_count()) {
                self.hub.note(&t);
            }
            if !self.input.alive() && self.at_rest() {
                // no device: nothing to hear and nothing due; the silence fed meanwhile is
                // passed over (the station's clock stands still, its base moves on)
                if self.input.wait_alive(DEAD_WAIT) {
                    continue;
                }
                let n = self.input.n();
                if n > pos && !self.input.alive() {
                    self.st().base += n - pos;
                    pos = n;
                }
                continue;
            }
            if !self.input.wait(pos + BLOCK as i64, 1.0) {
                continue;
            }
            let x: Vec<f64> = self.input.audio(pos, pos + BLOCK as i64).iter().map(|&v| v as f64).collect();
            if x.len() < BLOCK {
                // the input's history no longer reaches back here: go on from its end
                pos = self.input.n() - BLOCK as i64;
                continue;
            }
            let own = self.input.is_own_at(pos) || self.input.is_own_at(pos + BLOCK as i64 - 1);
            pos += BLOCK as i64;
            let lag = self.input.n() - pos;
            self.lag.note(lag, self.input.clip_count().1);
            if lag > RATE as i64 / 2 && pos % (100 * BLOCK as i64) == 0 {
                log::debug!("fm: receive loop {:.2} s behind the input", lag as f64 / RATE as f64);
            }
            let a = self.host_settings();
            let sens = *lock(&self.sens);
            let mut s = self.st();
            self.sync_host(&mut s, a);
            s.st.set_busy_sensitivity(sens);
            s.own = own;
            for op in std::mem::take(&mut s.ops) {
                match op {
                    Op::Connect(src, dst, vias) => {
                        if !s.st.connect(&src, &dst, &vias) {
                            s.requested = false;
                            self.hub.send1("DISCONNECTED");
                        }
                    }
                    Op::Disconnect => s.st.disconnect(),
                    Op::Abort => s.st.abort(),
                    Op::Drop => s.st.drop_link(),
                }
            }
            let target = self.hub.steer.target().map(|t| t as usize);
            for (l, good) in s.st.steer(target) {
                self.hub.steer.heard(l as u32, good);
            }
            s.st.process(&x);
            self.pump(&mut s);
            let gap = if s.linked { s.st.no_tx_before() } else { None };
            if gap != s.gap {
                s.gap = gap;
                let secs = gap.map(|t| self.input.time_of(s.base + t) - now());
                verityrf_audio::hamlib::set_gap(secs);
            }
            let ended = std::mem::take(&mut s.ended);
            drop(s);
            if ended {
                let mut out = HubOut(self.hub.clone());
                self.hub.host().link_ended(&mut out);
            }
        }
    }

    /// Nothing for the receive loop to do but hear: no link, call, broadcast or host request
    /// pending, no transmission, no BUSY ON and no lines held.
    fn at_rest(&self) -> bool {
        let s = self.st();
        let rest = s.ops.is_empty() && !s.linked && !s.requested && !s.ended && s.st.idle()
            && !s.st.broadcast_queued() && !self.busy.load(Ordering::SeqCst);
        drop(s);
        rest && lock(&self.tx_lines).since.is_none()
    }

    /// Reports to lines, jobs to the transmit thread.
    fn pump(&self, s: &mut St) {
        let mut lines: Vec<String> = Vec::new();
        let mut ended = false;
        while let Some(r) = s.st.pop() {
            let mut h = lock(&self.tx_lines);
            if h.since.is_none() {
                h.since = Some(now());
            }
            match r {
                Report::Host(e) => match e {
                    HostEvent::Pending => {
                        s.requested = true;
                        if s.st.session().caller().is_empty() || s.st.session().state() == verityrf_fm::arq::State::Listen {
                            lines.push("PENDING".into());
                        } else if self.answering(s) {
                            h.post.push("PENDING".into());
                        } else {
                            h.pre.push("PENDING".into());
                        }
                    }
                    HostEvent::CancelPending => {
                        if !ended {
                            // the end of a broadcast or CQ frame: BUSY OFF with it, unless
                            // the channel is heard busy (the busy rule ends it then)
                            let quiet = !s.st.signal() && now() - s.last_heard > self.cfg.busy_hold;
                            if !s.linked && quiet && self.busy.swap(false, Ordering::SeqCst) {
                                lines.push("BUSY OFF".into());
                                s.last_off = now();
                                s.requested = false;
                                s.last_activity = 0.0;
                            }
                            lines.push("CANCELPENDING".into());
                        }
                    }
                    HostEvent::Connected { caller, answerer, vias, bw } => {
                        s.linked = true;
                        s.requested = false;
                        let mut l = format!("CONNECTED {caller} {answerer}");
                        if !vias.is_empty() {
                            l.push_str(" VIA");
                            for v in &vias {
                                l.push(' ');
                                l.push_str(v);
                            }
                        }
                        l.push_str(if bw == Bandwidth::Wide { " WIDE" } else { " NARROW" });
                        if self.answering(s) { h.post.push(l) } else { h.pre.push(l) }
                    }
                    HostEvent::Registered(r) => {
                        h.post.push(if r { "LINK REGISTERED".into() } else { "LINK UNREGISTERED".into() })
                    }
                    HostEvent::Unencrypted => {
                        // one per connect request until CONNECTED, then none
                        if !s.unencrypted_told || !s.linked {
                            s.unencrypted_told = true;
                            h.pre.push("UNENCRYPTED LINK".into());
                        }
                    }
                    HostEvent::Buffer(n) => h.pre.push(format!("BUFFER {n}")),
                    HostEvent::Sn(v) => h.pre.push(format!("SN {}", f1(v))),
                    HostEvent::Data(d) => h.data.push(d),
                    HostEvent::Disconnected => {
                        drop(h);
                        self.flush_held(&mut lines);
                        lines.extend(["DISCONNECTED".to_string(), "BUSY OFF".into(), "CANCELPENDING".into()]);
                        self.busy.store(false, Ordering::SeqCst);
                        s.last_off = now();
                        ended = true;
                    }
                    HostEvent::UnableToConnect | HostEvent::TimedOut | HostEvent::QrtReceived => {}
                    HostEvent::RxFrame(_) => {}
                    HostEvent::Log(t) => self.hub.note(&t),
                },
                Report::Bitrate { level, bps, tx } => {
                    h.pre.push(format!("BITRATE ({level})  {bps} bps {}", if tx { "TX" } else { "RX" }));
                }
                Report::Ctrl { code: c, tx } => {
                    if !tx {
                        self.light(false, code::name(c), c);
                    }
                }
                Report::Frame { record, ok, cells, edges, .. } => {
                    self.light_data(false, ok);
                    if let Some((head, tail)) = edges.filter(|_| s.linked) {
                        self.hub.frame_edges(FrameEdges { head, tail });
                    }
                    if ok && !cells.is_empty() {
                        let p = s.st.bandwidth().params(record);
                        self.hub.constellation(constellation(record.level(), p.layout.bps, &cells));
                    }
                }
                Report::Kiss(m) => {
                    // a broadcast heard outside a link: its SN line goes out at once
                    if !s.linked {
                        lines.extend(std::mem::take(&mut h.pre));
                    }
                    match verityrf_modem::kiss_bcast::decode(&m) {
                        Ok(content) => {
                            if s.st.config().host.chat {
                                if let Some(call) = cq_source(&content) {
                                    lines.push(format!("CQFRAME {call}"));
                                }
                            }
                            self.hub.kiss_out(&content)
                        }
                        Err(e) => log::debug!("fm: broadcast not decoded: {e}"),
                    }
                }
                Report::Trace(t) => log::debug!("fm: {t}"),
            }
        }
        {
            let h = lock(&self.tx_lines);
            let stale = h.since.is_some_and(|t| now() - t > HOLD_MAX);
            drop(h);
            if stale && s.st.idle() {
                self.flush_held(&mut lines);
            }
        }
        if !s.linked && s.st.state() != verityrf_fm::arq::State::Listen {
            s.requested = true;
        }
        if !lines.is_empty() {
            self.hub.send(&lines);
        }
        if ended {
            s.unencrypted_told = false;
            s.linked = false;
            s.requested = false;
            s.ended = true;
        }
        if s.st.state() == verityrf_fm::arq::State::Listen && !s.linked && s.ops.is_empty() {
            s.requested = false;
        }
        while let Some(j) = s.st.take_job() {
            if let Some(tx) = lock(&self.jobs).as_ref() {
                let _ = tx.send(j);
            }
        }
        self.busy_rule(s);
    }

    /// This station answered the other station's connect request (not its own call).
    fn answering(&self, s: &St) -> bool {
        let caller = s.st.session().caller();
        !caller.is_empty() && !s.st.config().host.mycalls.iter().any(|c| c.eq_ignore_ascii_case(caller))
    }

    /// Held lines out now (with no PTT ON), held data delivered.
    fn flush_held(&self, lines: &mut Vec<String>) {
        let h = std::mem::take(&mut *lock(&self.tx_lines));
        lines.extend(h.pre);
        lines.extend(h.post);
        for d in h.data {
            self.hub.deliver_later(d, 0.0);
        }
    }

    /// BUSY ON when another station is heard (the station's channel sense or a frame its
    /// receiver heard) outside the station's own link activity, and not within `busy_hold` of the
    /// last BUSY OFF; BUSY OFF `busy_hold` after the last of either. Each heard BUSY ON or BUSY OFF
    /// therefore lasts at least `busy_hold`. The station's `channel_busy` is the same hearing
    /// held for a second.
    fn busy_rule(&self, s: &mut St) {
        let t = now();
        let active = s.linked || s.requested || !s.st.idle() || s.st.digipeating();
        let heard = if s.own { s.st.frame_heard() } else { s.st.signal() };
        *lock(&self.sense) = s.st.sense();
        s.st.channel_busy = heard || t - s.last_heard < 1.0;
        if heard {
            s.last_heard = t;
        }
        if active || heard {
            s.last_activity = t;
        }
        let busy = self.busy.load(Ordering::SeqCst);
        if !busy && heard && !active && t - s.last_off >= self.cfg.busy_hold {
            self.busy.store(true, Ordering::SeqCst);
            self.hub.send1("BUSY ON");
        } else if busy && !active && t - s.last_activity > self.cfg.busy_hold {
            self.busy.store(false, Ordering::SeqCst);
            s.last_off = t;
            self.hub.send1("BUSY OFF");
        }
    }

    fn light(&self, tx: bool, name: &str, c: u32) {
        let light = match c {
            code::NACK => ("NACK", true),
            code::QRT => ("QRT", false),
            code::BREAK => ("BREAK", false),
            code::IDLE | code::NO_TRAFFIC => ("IDLE", false),
            code::ACK_REQ_0 | code::ACK_REQ_1 => ("REQ", false),
            _ => ("ACK", false),
        };
        let lit = Lit { light: light.0, red: light.1, at: 0.0, secs: 0.3 };
        self.hub.light(LightEvent { t: now(), tx, name: name.to_string(), lit });
    }

    fn light_data(&self, tx: bool, ok: bool) {
        let lit = Lit { light: "DATA", red: !ok, at: 0.0, secs: 0.5 };
        self.hub.light(LightEvent { t: now(), tx, name: "data".into(), lit });
    }

    fn tx_loop(&self, rx: mpsc::Receiver<TxJob>) {
        for job in rx {
            let base = self.st().base;
            let after = self.input.time_of(base + job.earliest);
            let mut audio = job.audio.clone();
            audio.extend(std::iter::repeat_n(0.0, job.tail));
            let ctrl = job.what.starts_with("tx ") && job.what.contains("(c");
            let hub = self.hub.clone();
            let (start, end) = self.output.play(audio, Some(after), 0.0, |edge| match edge {
                Edge::On => {
                    let held = std::mem::take(&mut *lock(&self.tx_lines));
                    let was_busy = self.busy.swap(true, Ordering::SeqCst);
                    let mut lines = held.pre;
                    lines.push("PTT ON".into());
                    lines.extend(held.post);
                    if !was_busy {
                        lines.push("BUSY ON".into());
                    }
                    hub.send(&lines);
                    for d in held.data {
                        hub.deliver_later(d, DELIVER_AFTER);
                    }
                    if ctrl {
                        let name = job.what.split_whitespace().nth(1).unwrap_or("ctrl").to_string();
                        let lit = Lit { light: "ACK", red: false, at: 0.0, secs: 0.3 };
                        hub.light(LightEvent { t: now(), tx: true, name, lit });
                    } else {
                        self.light_data(true, true);
                    }
                }
                Edge::Off => hub.send1("PTT OFF"),
            });
            let (t0, t1) = (self.output.on_air(start), self.output.on_air(end));
            let (i0, i1) = (self.input.sample_at(t0) - base, self.input.sample_at(t1) - base);
            log::debug!("fm: played {} samples at {start}..{end} on air {t0:.3}..{t1:.3} (asked after {after:.3}, now {:.3}), input {i0}..{i1}, earliest {}",
                        job.audio.len(), now(), job.earliest);
            let mut s = self.st();
            s.st.tx_done(i0, i1);
            self.pump(&mut s);
        }
    }

    pub fn view(&self) -> EngineView {
        let s = self.st();
        EngineView { linked: s.linked, request: s.requested && !s.linked, audio_dead: !self.input.alive(),
                     busy: self.busy.load(Ordering::SeqCst) }
    }

    pub fn write(&self, data: &[u8]) {
        self.st().st.send(data);
    }

    /// The busy detection setting and the channel sense's last view.
    pub fn busy_sense(&self) -> (Sensitivity, SenseView) {
        (*lock(&self.sens), *lock(&self.sense))
    }

    /// Set the busy detection (applied from the next input block).
    pub fn set_busy_sensitivity(&self, s: Sensitivity) {
        *lock(&self.sens) = s;
    }

    fn connect(&self, src: &str, dst: &str, vias: &[String]) {
        let mut s = self.st();
        s.requested = true;
        s.ops.push(Op::Connect(src.to_string(), dst.to_string(), vias.to_vec()));
    }

    fn op(&self, op: Op) {
        self.st().ops.push(op);
    }
}

/// One note, the first time more than 0.1 % of a second's input samples were at full scale
/// before the input gain.
#[derive(Default)]
struct ClipWatch {
    last: (u64, u64),
    told: bool,
}

impl ClipWatch {
    fn check(&mut self, now: (u64, u64)) -> Option<String> {
        let (dc, dn) = (now.0.saturating_sub(self.last.0), now.1.saturating_sub(self.last.1));
        if dn < RATE as u64 {
            return None;
        }
        self.last = now;
        if self.told || dc * 1000 <= dn {
            return None;
        }
        self.told = true;
        Some(format!("input clipping: {:.1} % of the samples at the sound card's full scale (before the input gain); \
                      turn the radio's audio down", 100.0 * dc as f64 / dn as f64))
    }
}

/// The frame's equalised cells for the constellation display.
fn constellation(level: usize, bps: u32, cells: &[num_complex::Complex64]) -> Constellation {
    let ideal = verityrf_fm::qam::constellation(bps);
    let scale = (ideal.iter().map(|z| z.norm_sqr()).sum::<f64>() / ideal.len().max(1) as f64).sqrt().max(1e-9);
    let mean = (cells.iter().map(|z| z.norm_sqr()).sum::<f64>() / cells.len().max(1) as f64).sqrt().max(1e-9);
    let k = scale / mean;
    let step = (cells.len() / 400).max(1);
    let points = cells
        .iter()
        .step_by(step)
        .map(|z| [(z.re * k).clamp(-1.8, 1.8) as f32, (z.im * k).clamp(-1.8, 1.8) as f32])
        .collect();
    let ideal = ideal.iter().map(|z| [z.re as f32, z.im as f32]).collect();
    Constellation { level, family: "OFDM", bits: bps as usize, points, ideal }
}

/// The source call of a KISS broadcast's AX.25 frame to VCHAT (FM's CQ frame), else None.
fn cq_source(content: &[u8]) -> Option<String> {
    let f = content.get(1..)?;
    let call = |a: &[u8]| {
        let base: String = a[..6].iter().map(|&b| (b >> 1) as char).collect::<String>().trim_end().to_string();
        match (a[6] >> 1) & 15 {
            0 => base,
            n => format!("{base}-{n}"),
        }
    };
    (f.len() >= 16 && call(&f[..7]) == "VCHAT").then(|| call(&f[7..14]))
}

/// A UI frame from `call` to VCHAT (no info): FM's CQ.
fn cq_ax25(call: &str) -> Vec<u8> {
    let addr = |c: &str, last: bool| {
        let (base, ssid) = c.split_once('-').map_or((c, 0u8), |(b, s)| (b, s.parse().unwrap_or(0)));
        let mut a = [0x40u8; 7];
        for (o, ch) in a.iter_mut().zip(base.bytes().take(6)) {
            *o = ch.to_ascii_uppercase() << 1;
        }
        a[6] = 0x60 | ((ssid & 15) << 1) | u8::from(last);
        a
    };
    let mut f = addr("VCHAT", false).to_vec();
    f.extend(addr(call, true));
    f.extend([0x03, 0xf0]);
    f
}

/// `EngineControl` for the command port.
pub struct FmRef(pub Arc<FmEngine>);

impl EngineControl for FmRef {
    fn view(&self) -> EngineView {
        self.0.view()
    }
    fn connect(&mut self, src: &str, dst: &str) {
        self.0.connect(src, dst, &[])
    }
    fn connect_via(&mut self, src: &str, dst: &str, vias: &[String]) {
        self.0.connect(src, dst, vias)
    }
    fn cq(&mut self, call: &str, _bw: u32) {
        let mut content = vec![0u8];
        content.extend(cq_ax25(call));
        match verityrf_modem::kiss_bcast::encode(&content) {
            Ok(m) => {
                self.0.st().st.broadcast(m);
            }
            Err(e) => self.0.hub.note(&format!("CQFRAME not sent: {e}")),
        }
    }
    fn disconnect(&mut self) {
        self.0.op(Op::Disconnect)
    }
    fn abort(&mut self) {
        self.0.op(Op::Abort)
    }
    fn drop_link(&mut self) {
        self.0.op(Op::Drop)
    }
    fn wake(&mut self) {}
    fn clean_tx_buffer(&mut self) -> Clean {
        let mut s = self.0.st();
        if s.st.buffered() == 0 {
            return Clean::BufferEmpty;
        }
        s.st.clean_tx_buffer();
        Clean::Ok
    }
}

impl HostEngine for FmEngine {
    fn view(&self) -> EngineView {
        FmEngine::view(self)
    }
    fn rx_lag(&self) -> Option<&crate::system::RxLag> {
        Some(&self.lag)
    }
    fn halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
        lock(&self.jobs).take();
    }
    fn write(&self, data: &[u8]) {
        FmEngine::write(self, data)
    }
    fn drop_unsent(&self, keep: usize, tail: usize) -> Option<usize> {
        Some(self.st().st.drop_unsent(keep, tail))
    }
    fn broadcast(&self, content: Vec<u8>) {
        match verityrf_modem::kiss_bcast::encode(&content) {
            Ok(m) => {
                if !self.st().st.broadcast(m) {
                    self.hub.note("KISS frame too long for an FM broadcast (10 frames at most)");
                }
            }
            Err(e) => self.hub.note(&format!("KISS frame not sent: {e}")),
        }
    }
    fn control(&self) -> Box<dyn EngineControl> {
        Box::new(FmRef(self.me.upgrade().expect("engine alive")))
    }
    fn input(&self) -> &Arc<Input> {
        &self.input
    }
    fn output(&self) -> &Arc<Output> {
        &self.output
    }
    fn tune_amp(&self) -> f32 {
        crate::status::drive_amp(self.hub.host().drive as f64)
    }
    fn lock_probe(&self) -> Vec<(&'static str, bool)> {
        use crate::stuck::free;
        vec![("engine state", free(&self.st)), ("transmit lines", free(&self.tx_lines))]
    }
    fn fm_busy(&self) -> Option<(Sensitivity, SenseView)> {
        Some(self.busy_sense())
    }
    fn set_fm_busy(&self, s: Sensitivity) -> bool {
        self.set_busy_sensitivity(s);
        true
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_is_told_once() {
        let mut w = ClipWatch::default();
        assert_eq!(w.check((0, 1000)), None);
        assert_eq!(w.check((10, 48_000)), None);
        let t = w.check((5000, 96_000)).unwrap();
        assert!(t.starts_with("input clipping: 10.4 %"), "{t}");
        assert_eq!(w.check((50_000, 144_000)), None);
    }

    /// The receive loop does no receiver work on a dead input at rest (the station's clock
    /// stands still while silence is fed) and hears again once the input is alive, its clock
    /// still on the input's.
    #[test]
    fn receiver_idles_while_the_input_is_dead() {
        use std::time::Duration;
        use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
        let hub = Hub::new(crate::Host::new(), None);
        let input = Arc::new(Input::link());
        input.set_alive(false);
        let sh = OutputShared::new(0.04, CHUNK, None);
        spawn_clock_writer(sh.clone(), None);
        assert!(sh.wait_started(2.0));
        let e = FmEngine::new(hub, input.clone(), Arc::new(Output::new(sh, None)), FmEngineConfig::default());
        e.start();
        let station_now = || e.st().st.now();
        let t0 = now();
        for k in 0..100 {
            input.feed_at(&[0.0; BLOCK], t0 + k as f64 * 0.01);
        }
        thread::sleep(Duration::from_millis(300));
        assert_eq!(station_now(), 0, "silence processed while dead");
        input.set_alive(true);
        let n0 = input.n();
        for k in 0..100 {
            input.feed_at(&[0.0; BLOCK], t0 + 1.0 + k as f64 * 0.01);
        }
        let end = now() + 5.0;
        while station_now() < 100 * BLOCK as i64 && now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(station_now(), 100 * BLOCK as i64, "not hearing once alive");
        assert_eq!(e.st().base, n0);
        e.halted.store(true, Ordering::SeqCst);
    }

    #[test]
    fn cq_frame_source() {
        let mut content = vec![0u8];
        content.extend(cq_ax25("N0CALL-9"));
        assert_eq!(cq_source(&content).as_deref(), Some("N0CALL-9"));
        let mut content = vec![0u8];
        content.extend(cq_ax25("N1CALL"));
        assert_eq!(cq_source(&content).as_deref(), Some("N1CALL"));
        content[1] = b'Q' << 1;
        assert_eq!(cq_source(&content), None);
        assert_eq!(cq_source(&[0, 1, 2]), None);
    }
}
