//! The engine: one audio input and output for the whole run, a caller or a listener link at a
//! time (driven through a `LinkMachine`), idle monitoring in between, CQ and KISS broadcasts,
//! and the host-side rules: the PTT / BUSY lines on this station's audio, the pending lines
//! that go with the next PTT ON, the end of a link (DISCONNECTED, BUSY OFF after the right
//! delay, a deferred MYCALL), MISSING SOUNDCARD, CLEANTXBUFFER, the KISS p-persistence.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use rand::Rng;
use verityrf_audio::{now, sleep_until, AudioWatch, Edge, Input, Output, Watch, BLOCK, RATE};

use crate::commands::{clean_rule, Clean, EngineControl, EngineView};
use crate::hub::{Hub, HubOut};
use crate::iface::*;
use crate::lights::{self, LightEvent, Lit};
use crate::protocol::*;
use crate::runner::EARLY_REPLY;

/// s past a burst's end on the output's clock, when its PTT OFF has gone out, beyond which that
/// clock is behind the device.
pub const OUTPUT_BEHIND: f64 = 0.5;

/// s after the host's ABORT on a link by which the link has ended: past it the engine ends
/// the link itself.
pub const ABORT_GRACE: f64 = 15.0;
/// s after the host's DISCONNECT on a link with the other station not heard, past which the
/// engine ends the link itself.
pub const DISCONNECT_QUIET: f64 = 30.0;
/// The engine's own link timeout: s with the other station not heard on the link (connect
/// requests left out) past which it ends the link, whatever the link machine does.
pub const LINK_GUARD: f64 = 90.0;
/// The idle monitor on a dead input looks at it this often, s.
pub const DEAD_LOOK: f64 = 1.0;
/// A listening window on a dead input looks for host events this often, s.
pub const DEAD_LOOK_HOST: f64 = 0.1;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Peak into the sound device.
    pub amp: f32,
    /// The answer gap (None: CALLER/LISTENER_TURNAROUND).
    pub turnaround: Option<f64>,
    /// A CW ID at the end of every link (else only a US-format call sends one).
    pub cw_id: bool,
    pub persistence: f64,
    /// The KISS port is served (the idle monitor decodes broadcasts).
    pub kiss: bool,
    /// The engine's own link timeout, s (`LINK_GUARD`).
    pub link_guard: f64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self { amp: 0.19, turnaround: None, cw_id: false, persistence: PERSISTENCE, kiss: false,
               link_guard: LINK_GUARD }
    }
}

/// The host settings a listener machine is made with, besides its calls: a change while it
/// waits for a call makes a new one with them.
#[derive(Debug, Clone, PartialEq)]
struct ListenKey {
    chat: bool,
    bw: u32,
    compression: String,
    cwid: bool,
    tries: u32,
    extra: u64,
}

fn listen_key(h: &crate::commands::Host) -> ListenKey {
    ListenKey { chat: h.chat, bw: h.bw, compression: h.compression.clone(), cwid: h.cwid, tries: h.tries(),
                extra: h.request_extra(true).to_bits() }
}

/// Why the engine ended a link itself.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Overdue {
    Abort,
    Disconnect,
    Silent,
}

#[derive(Debug, Clone, PartialEq)]
enum Req {
    Connect(String, String),
    Cq(String, u32),
}

/// Which `HostChanged` events the running machine has already been sent.
#[derive(Default, Clone, Copy)]
struct ChangedSent {
    /// The urgent one: a connect or broadcast is waiting for the machine to stand down.
    urgent: bool,
    /// The other: the listening settings changed.
    settings: bool,
}

#[derive(Default)]
struct St {
    req: Option<Req>,
    want_disc: bool,
    want_abort: bool,
    want_drop: bool,
    linked: bool,
    busy: bool,
    busy_tx: bool,
    busy_gen: u64,
    busy_cleared: f64,
    audio_dead: bool,
    audio_told: bool,
    audio_gone_sent: bool,
    bcast_q: VecDeque<Vec<u8>>,
    /// droidHPSDR: a broadcast waits for a clear channel; it's to be dropped ([`Engine::take_back`]).
    bcast_waits: bool,
    bcast_drop: bool,
    /// Data written with no link (dropped when a call starts).
    stream: Vec<u8>,
    host_data: VecDeque<Vec<u8>>,
    pending_lines: Vec<String>,
    deliver_after: Vec<Vec<u8>>,
    /// A listener machine is running.
    listening: bool,
    machine_at_rest: bool,
    listen_calls: Vec<String>,
    /// The settings the running listener machine was made with.
    listen_key: Option<ListenKey>,
    /// When the other station was last heard on the link (`runner::link_heard`).
    peer_heard: f64,
    /// When the host's ABORT / DISCONNECT went to the machine on this link.
    abort_at: Option<f64>,
    disc_at: Option<f64>,
    /// The HostChanged events sent to the running machine.
    changed_sent: ChangedSent,
    /// The machine ended during this station's transmission.
    ended_mid: bool,
    /// The other station's message 2 was heard: this station's next frame is a repeat.
    repeat_next: bool,
    /// The busy detector's burst ended while BUSY could not go OFF (a link, this station's
    /// burst, a pending call, or a listener not at rest): BUSY goes OFF once nothing holds it.
    busy_off_owed: bool,
}

impl St {
    /// Nothing holds BUSY: no link, no burst of this station's, no pending call, and the
    /// listener (when one runs) at rest.
    fn busy_off_allowed(&self) -> bool {
        !self.linked && !self.busy_tx && self.req.is_none() && (!self.listening || self.machine_at_rest)
    }

    /// The busy detector heard a burst's onset: true when BUSY goes ON now.
    fn detector_on(&mut self) -> bool {
        self.busy_gen += 1;
        self.busy_off_owed = false;
        !std::mem::replace(&mut self.busy, true)
    }

    /// The busy detector's burst ended: true when BUSY goes OFF now; while something holds
    /// BUSY the OFF is owed instead ([`St::settle_busy`]).
    fn detector_off(&mut self, t: f64) -> bool {
        if !self.busy {
            return false;
        }
        if !self.busy_off_allowed() {
            self.busy_off_owed = true;
            return false;
        }
        self.clear_busy(t);
        true
    }

    /// An owed OFF whose hold has ended: true when BUSY goes OFF now.
    fn settle_busy(&mut self, t: f64) -> bool {
        if !self.busy_off_owed || !self.busy {
            self.busy_off_owed = false;
            return false;
        }
        if !self.busy_off_allowed() {
            return false;
        }
        self.clear_busy(t);
        true
    }

    /// Another rule takes BUSY over (a link starts or ends, this station transmits): an owed
    /// OFF is dropped.
    fn busy_taken(&mut self) {
        self.busy_off_owed = false;
    }

    fn clear_busy(&mut self, t: f64) {
        self.busy = false;
        self.busy_off_owed = false;
        self.busy_cleared = t;
    }
}

/// Lock order: the hub's `host` (a command holds it while it calls the engine), then `st`;
/// `st` before `machine`. No thread takes `host` while it holds `st` or `machine`, and the hub's
/// line locks are taken last (a line is written with `st` released).
pub struct Engine {
    pub hub: Arc<Hub>,
    pub input: Arc<Input>,
    pub output: Arc<Output>,
    pub cfg: EngineConfig,
    st: Mutex<St>,
    ev: Condvar,
    /// `halt` was called: the threads end.
    halted: std::sync::atomic::AtomicBool,
    dsp: Mutex<Box<dyn Dsp>>,
    monitor: Mutex<Box<dyn IdleMonitor>>,
    links: Box<dyn LinkFactory>,
    machine: Mutex<Option<Box<dyn LinkMachine>>>,
    /// The transmit amplitude (f32 bits): `cfg.amp` at the start, then as set live.
    amp: std::sync::atomic::AtomicU32,
    /// The output's clock was found behind the device (warned once).
    behind_told: std::sync::atomic::AtomicBool,
    /// How far the receiver is behind the input: each listening window's longest stretch of
    /// work between two waits (the input that came in meanwhile) and each look of the idle
    /// monitor (its length).
    lag: crate::system::RxLag,
    me: std::sync::Weak<Engine>,
}

/// Every panic in this process goes to the log too (a thread's panic otherwise reaches only
/// standard error, which a GUI build does not have), then to the hook that was there before.
pub fn log_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let name = thread::current().name().unwrap_or("unnamed").to_string();
            log::error!("panic in thread {name}: {info}");
            prev(info);
        }));
    });
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A call that sends a CW ID at its links' end (a US-format call).
pub use verityrf_modem::cwid::is_us_call;

impl Engine {
    pub fn new(hub: Arc<Hub>, input: Arc<Input>, output: Arc<Output>, cfg: EngineConfig,
               dsp: Box<dyn Dsp>, monitor: Box<dyn IdleMonitor>, links: Box<dyn LinkFactory>)
               -> Arc<Self> {
        output.mark_on(input.clone());
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            amp: std::sync::atomic::AtomicU32::new(cfg.amp.to_bits()),
            behind_told: std::sync::atomic::AtomicBool::new(false),
            lag: crate::system::RxLag::events(),
            hub, input, output, cfg,
            st: Mutex::new(St::default()),
            ev: Condvar::new(),
            halted: std::sync::atomic::AtomicBool::new(false),
            dsp: Mutex::new(dsp),
            monitor: Mutex::new(monitor),
            links,
            machine: Mutex::new(None),
        })
    }

    fn st(&self) -> MutexGuard<'_, St> {
        lock(&self.st)
    }

    /// The transmit amplitude (peak into the sound device).
    pub fn amp(&self) -> f32 {
        f32::from_bits(self.amp.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Set the transmit amplitude for bursts rendered from now on (clamped to 0.01-1).
    pub fn set_amp(&self, amp: f32) {
        let a = if amp.is_finite() { amp.clamp(0.01, 1.0) } else { self.cfg.amp };
        self.amp.store(a.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }

    fn wake_all(&self) {
        self.ev.notify_all();
    }

    fn is_halted(&self) -> bool {
        self.halted.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Wait for a request (or `secs`).
    fn wait_event(&self, secs: f64) {
        let g = self.st();
        let _ = self.ev.wait_timeout(g, Duration::from_secs_f64(secs));
    }

    pub fn view(&self) -> EngineView {
        let s = self.st();
        EngineView { linked: s.linked, request: s.req.is_some(), audio_dead: s.audio_dead,
                     busy: s.busy }
    }

    // --- requests from the host -----------------------------------------------------------

    pub fn connect(&self, src: &str, dst: &str) {
        self.st().req = Some(Req::Connect(src.into(), dst.into()));
        self.wake_all();
    }

    pub fn cq(&self, call: &str, bw: u32) {
        self.st().req = Some(Req::Cq(call.into(), bw));
        self.wake_all();
    }

    pub fn broadcast(&self, content: Vec<u8>) {
        self.st().bcast_q.push_back(content);
        self.wake_all();
    }

    /// droidHPSDR: the broadcasts that wait for a clear channel are dropped. True: nothing goes out any more, and nothing is
    /// said about them; false: there was none, or it's going out already.
    pub fn take_back(&self) -> bool {
        let mut s = self.st();
        let any = s.bcast_waits && !s.bcast_drop || !s.bcast_q.is_empty();
        s.bcast_q.clear();
        s.bcast_drop = s.bcast_waits;
        any
    }

    pub fn disconnect(&self) {
        let mut s = self.st();
        if s.linked || (s.listening && !s.machine_at_rest) {
            s.want_disc = true;
        }
        drop(s);
        self.wake_all();
    }

    pub fn abort(&self) {
        let mut s = self.st();
        if s.linked || s.req.is_some() || (s.listening && !s.machine_at_rest) {
            s.want_abort = true;
        }
        drop(s);
        self.wake_all();
    }

    /// LISTEN ON/OFF during a call or link: dropped, nothing more on the air.
    pub fn drop_link(&self) {
        let mut s = self.st();
        if s.linked || s.req.is_some() {
            s.want_drop = true;
            if matches!(s.req, Some(Req::Connect(..))) && !s.linked {
                s.req = None;
            }
        }
        drop(s);
        self.wake_all();
    }

    /// Bytes from the data port.
    pub fn write(&self, data: &[u8]) {
        let mut s = self.st();
        if lock(&self.machine).is_some() && !s.machine_at_rest {
            s.host_data.push_back(data.to_vec());
        } else {
            s.stream.extend_from_slice(data);
        }
        drop(s);
        self.wake_all();
    }

    pub fn clean_tx_buffer(&self) -> Clean {
        let (linked, stream) = {
            let s = self.st();
            (s.linked, s.stream.len())
        };
        let mut m = lock(&self.machine);
        match m.as_mut() {
            Some(mach) if !mach.at_rest() => {
                let mut q = mach.queue();
                q.linked = linked;
                let (r, d) = clean_rule(&q);
                if let Some(d) = d {
                    mach.clean(d);
                }
                r
            }
            _ => {
                let q = QueueView { linked, stream, ..Default::default() };
                clean_rule(&q).0
            }
        }
    }

    // --- the threads -----------------------------------------------------------------------

    /// Start the engine loop, the idle monitor and the sound-card watchdog.
    pub fn start(self: &Arc<Self>) {
        log_panics();
        let e = self.clone();
        thread::Builder::new().name("verityrf-engine".into()).spawn(move || e.run()).unwrap();
        let e = self.clone();
        thread::Builder::new().name("verityrf-monitor".into()).spawn(move || e.monitor_loop()).unwrap();
        let e = self.clone();
        thread::Builder::new().name("verityrf-watch".into()).spawn(move || e.watch_audio()).unwrap();
    }

    fn watch_audio(&self) {
        let mut w = AudioWatch::new(now());
        while !self.is_halted() {
            thread::sleep(Duration::from_millis(500));
            let (t, in_alive, out_alive) = (now(), self.input.alive(), self.output.alive());
            // a stopped engine's devices close after the halt
            if self.is_halted() {
                break;
            }
            let r = w.step(t, self.input.n(), in_alive, out_alive);
            match r {
                Some(Watch::Missing) => {
                    log::warn!("sound card missing: {}", w.why(t, in_alive, out_alive));
                    let mut s = self.st();
                    s.audio_dead = true;
                    let busy = s.linked || s.req.is_some();
                    if busy {
                        s.audio_told = true;
                        s.want_drop = true;
                    }
                    drop(s);
                    self.hub.set_audio_ok(false);
                    self.hub.send1("MISSING SOUNDCARD");
                    if busy {
                        // DISCONNECTED on the device's error event itself
                        self.hub.send1("DISCONNECTED");
                    }
                    self.wake_all();
                }
                Some(Watch::Back) => {
                    log::warn!("sound card back after {:.1} s: input samples coming, output open", t - w.dead_since);
                    self.st().audio_dead = false;
                    self.hub.set_audio_ok(true);
                }
                None => {}
            }
        }
    }

    fn monitor_loop(&self) {
        while !self.is_halted() {
            thread::sleep(Duration::from_millis(50));
            // a dead input is looked at once every DEAD_LOOK s (a BUSY OFF due still goes out)
            if !self.input.alive() {
                self.input.wait_alive(DEAD_LOOK);
                if self.is_halted() {
                    break;
                }
            }
            // (the host's settings first, then the engine's state: never the host under it)
            let (chat, bw) = {
                let h = self.hub.host();
                (h.chat, h.bw)
            };
            let (active, cq) = {
                let s = self.st();
                (!s.linked && !s.busy_tx && (chat || self.cfg.kiss || s.req.is_none()), chat)
            };
            let t_poll = std::time::Instant::now();
            let evs = {
                let mut m = lock(&self.monitor);
                m.set_bw(bw);
                m.poll(&self.input, active, cq)
            };
            self.lag.note((t_poll.elapsed().as_secs_f64() * RATE as f64) as i64, 0);
            self.settle_busy();
            for e in evs {
                match e {
                    MonitorEvent::Busy(on) => self.heard_busy(on),
                    MonitorEvent::Lines(l) => self.hub.send(&l),
                    MonitorEvent::Kiss(c) => {
                        if self.cfg.kiss {
                            // (its SN line first)
                            let hub = self.hub.clone();
                            thread::spawn(move || {
                                thread::sleep(Duration::from_secs_f64(verityrf_modem::cq::KISS_AFTER_SN));
                                hub.kiss_out(&c);
                            });
                        }
                    }
                }
            }
        }
    }

    /// The idle busy detector: BUSY ON at a burst's onset, BUSY OFF after it unless a link,
    /// a call of this station's or its own burst holds the channel.
    pub fn heard_busy(&self, on: bool) {
        let send = {
            let mut s = self.st();
            if on { s.detector_on() } else { s.detector_off(now()) }
        };
        if send {
            self.hub.send1(if on { "BUSY ON" } else { "BUSY OFF" });
        }
    }

    /// BUSY OFF for a burst that ended while BUSY was held, once nothing holds it.
    fn settle_busy(&self) {
        let off = self.st().settle_busy(now());
        if off {
            self.hub.send1("BUSY OFF");
        }
    }

    fn run(self: Arc<Self>) {
        let bw = self.hub.host().bw;
        lock(&self.dsp).set_mode(bw);
        while !self.is_halted() {
            let req = self.st().req.clone();
            if let Some(Req::Cq(call, bw)) = req {
                self.st().req = None;
                self.send_cq(&call, bw);
                continue;
            }
            let bcast = {
                let mut s = self.st();
                if !s.bcast_q.is_empty() && !s.linked && s.req.is_none() { s.bcast_waits = true; s.bcast_q.pop_front() } else { None }
            };
            if let Some(c) = bcast {
                self.send_broadcast(c);
                continue;
            }
            if let Some(Req::Connect(src, dst)) = req {
                {
                    let mut s = self.st();
                    s.req = None;
                    s.want_abort = false;
                }
                self.call(&src, &dst);
                continue;
            }
            let (listen, calls) = {
                let h = self.hub.host();
                (h.listen, h.mycalls.clone())
            };
            if listen && !calls.is_empty() {
                self.listen_once(calls);
                continue;
            }
            self.wait_event(0.3);
        }
    }

    fn params(&self, src: &str, dst: &str) -> LinkParams {
        let h = self.hub.host();
        LinkParams {
            mycalls: h.mycalls.clone(),
            src: src.into(),
            dst: dst.into(),
            bw: h.bw,
            compression: Compression::parse(&h.compression).unwrap_or_default(),
            cwid: h.cwid,
            two_rounds: false,
            cw_id_any: self.cfg.cw_id,
            chat: h.chat,
            tries: h.tries(),
            request_extra: h.request_extra(true),
            turnaround: self.cfg.turnaround.unwrap_or(CALLER_TURNAROUND),
            steer: Some(self.hub.steer.clone()),
        }
    }

    fn call(&self, src: &str, dst: &str) {
        let p = self.params(src, dst);
        {
            let mut d = lock(&self.dsp);
            d.set_mode(p.bw);
            d.link(&LinkSetup { caller: src.into(), listener: dst.into(), bw: p.bw, we_call: true,
                                others: Vec::new() });
        }
        self.st().stream.clear();
        let m = self.links.caller(&p, self.input.clone());
        {
            let mut s = self.st();
            s.linked = true;
            s.busy_taken();
            s.want_disc = false;
            s.listening = false;
            s.machine_at_rest = false;
        }
        self.drive(m);
    }

    fn listen_once(&self, calls: Vec<String>) {
        let key = listen_key(&self.hub.host());
        let mut p = self.params(&calls[0], "");
        p.turnaround = self.cfg.turnaround.unwrap_or(LISTENER_TURNAROUND);
        lock(&self.dsp).set_mode(p.bw);
        let m = self.links.listener(&p, self.input.clone());
        {
            let mut s = self.st();
            s.listening = true;
            s.machine_at_rest = m.at_rest();
            s.listen_calls = calls;
            s.listen_key = Some(key);
            s.deliver_after.clear();
        }
        self.drive(m);
        let left: Vec<Vec<u8>> = std::mem::take(&mut self.st().deliver_after);
        for d in left {
            self.hub.deliver_later(d, 0.0);
        }
        self.st().listening = false;
    }

    /// The host events for the running machine, in order of precedence.
    fn host_events(&self) -> Vec<LinkEvent> {
        let (listen, mycalls, key) = {
            let h = self.hub.host();
            (h.listen, h.mycalls.clone(), listen_key(&h))
        };
        let mut s = self.st();
        let mut out = Vec::new();
        if s.audio_dead && !s.audio_gone_sent {
            s.audio_gone_sent = true;
            out.push(LinkEvent::AudioGone);
        }
        if !s.audio_dead && s.audio_gone_sent {
            s.audio_gone_sent = false;
            out.push(LinkEvent::AudioBack);
        }
        if s.want_drop {
            s.want_drop = false;
            out.push(LinkEvent::HostDrop);
        }
        if s.want_abort {
            s.want_abort = false;
            if s.linked && s.abort_at.is_none() {
                s.abort_at = Some(now());
            }
            out.push(LinkEvent::HostAbort);
        }
        if s.want_disc {
            s.want_disc = false;
            if s.linked && s.disc_at.is_none() {
                s.disc_at = Some(now());
            }
            out.push(LinkEvent::HostDisconnect);
        }
        while let Some(d) = s.host_data.pop_front() {
            out.push(LinkEvent::HostData(d));
        }
        if s.listening && s.machine_at_rest {
            let changed = !listen || mycalls != s.listen_calls || s.listen_key.as_ref() != Some(&key);
            if (s.req.is_some() || !s.bcast_q.is_empty()) && !s.changed_sent.urgent {
                s.changed_sent.urgent = true;
                out.push(LinkEvent::HostChanged { urgent: true });
            }
            if changed && !s.changed_sent.settings {
                s.changed_sent.settings = true;
                out.push(LinkEvent::HostChanged { urgent: false });
            }
        }
        out
    }

    fn has_host_events(&self) -> bool {
        let s = self.st();
        let changed = s.listening && s.machine_at_rest && {
            match self.hub.host.try_lock() {
                Ok(h) => !h.listen || h.mycalls != s.listen_calls || s.listen_key.as_ref() != Some(&listen_key(&h)),
                Err(_) => false,
            }
        };
        s.audio_dead != s.audio_gone_sent || s.want_drop || s.want_abort || s.want_disc
            || !s.host_data.is_empty()
            || (s.listening && s.machine_at_rest
                && ((s.req.is_some() || !s.bcast_q.is_empty()) && !s.changed_sent.urgent
                    || changed && !s.changed_sent.settings))
    }

    fn step(&self, ev: LinkEvent) -> Vec<LinkAction> {
        let mut m = lock(&self.machine);
        let acts = m.as_mut().map(|m| m.on_event(ev, now())).unwrap_or_default();
        let rest = m.as_ref().map(|m| m.at_rest()).unwrap_or(false);
        drop(m);
        let was = std::mem::replace(&mut self.st().machine_at_rest, rest);
        if rest && !was {
            self.hub.machine_at_rest();
        }
        acts
    }

    /// Run a link machine until it ends. A link machine that fails (panics) ends its link:
    /// DISCONNECTED, and the engine goes on.
    fn drive(&self, m: Box<dyn LinkMachine>) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.drive_machine(m)));
        if let Err(e) = r {
            let what = e.downcast_ref::<&str>().map(|x| x.to_string())
                .or_else(|| e.downcast_ref::<String>().cloned()).unwrap_or_default();
            log::error!("the link machine failed ({what}): the link ends");
            *lock(&self.machine) = None;
            if self.st().linked {
                self.end_link(true, BusyAfter::After(BUSY_OFF_HEARD));
            }
            self.hub.machine_at_rest();
            let mut s = self.st();
            s.machine_at_rest = false;
            s.host_data.clear();
            s.abort_at = None;
            s.disc_at = None;
        }
    }

    /// Whether the link is past one of the engine's own limits (`ABORT_GRACE`,
    /// `DISCONNECT_QUIET`, `cfg.link_guard`).
    fn overdue(&self) -> Option<Overdue> {
        let s = self.st();
        if !s.linked {
            return None;
        }
        let t = now();
        if s.abort_at.is_some_and(|a| t - a > ABORT_GRACE) {
            return Some(Overdue::Abort);
        }
        if s.disc_at.is_some_and(|d| t - d.max(s.peer_heard) > DISCONNECT_QUIET) {
            return Some(Overdue::Disconnect);
        }
        (t - s.peer_heard > self.cfg.link_guard).then_some(Overdue::Silent)
    }

    /// The engine ends the link itself (`overdue`).
    fn end_overdue(&self, why: Overdue) {
        match why {
            Overdue::Abort => log::warn!("ABORT: the link had not ended after {ABORT_GRACE:.0} s: ended"),
            Overdue::Disconnect => log::warn!("DISCONNECT: the other station not heard for \
                                               {DISCONNECT_QUIET:.0} s since: the link ended"),
            Overdue::Silent => {
                log::warn!("the other station not heard on the link for {:.0} s: the link ended", self.cfg.link_guard);
                self.hub.link_note(&LinkNote::Timeout);
            }
        }
        self.end_link(true, if why == Overdue::Silent { BusyAfter::After(BUSY_OFF_HEARD) } else { BusyAfter::Now });
    }

    fn drive_machine(&self, m: Box<dyn LinkMachine>) {
        *lock(&self.machine) = Some(m);
        {
            let mut s = self.st();
            s.audio_gone_sent = false;
            s.changed_sent = ChangedSent::default();
            s.ended_mid = false;
            s.abort_at = None;
            s.disc_at = None;
            s.peer_heard = now();
        }
        let mut q: VecDeque<LinkEvent> = VecDeque::from([LinkEvent::Start]);
        let mut resume: Option<LinkAction> = None;
        'outer: loop {
            if let Some(why) = self.overdue() {
                self.end_overdue(why);
                break 'outer;
            }
            for e in self.host_events().into_iter().rev() {
                q.push_front(e);
            }
            let ev = match q.pop_front() {
                Some(e) => e,
                None => match resume.take() {
                    // a wait interrupted by host events that asked for nothing else: go on
                    Some(a) => {
                        let (r, interrupted) = self.blocking(&a);
                        if interrupted { resume = Some(a) } else { q.push_back(r) }
                        continue;
                    }
                    None => {
                        self.wait_event(0.1);
                        continue;
                    }
                },
            };
            let acts = self.step(ev);
            let mut ended = false;
            for a in acts {
                match self.act(a, &mut ended) {
                    None => {}
                    Some(LinkAction::Ask(dq)) => {
                        let ans = lock(&self.dsp).query(&self.input, &dq);
                        resume = None;
                        q.push_back(LinkEvent::Answer(ans));
                    }
                    Some(_) if ended => {}
                    Some(a) => {
                        resume = None;
                        let (r, interrupted) = self.blocking(&a);
                        if std::mem::take(&mut self.st().ended_mid) {
                            // the link ended during this station's transmission
                            ended = true;
                        } else if interrupted {
                            resume = Some(a);
                        } else {
                            q.push_back(r);
                        }
                    }
                }
            }
            if ended {
                break 'outer;
            }
        }
        *lock(&self.machine) = None;
        self.hub.machine_at_rest();
        let mut s = self.st();
        s.machine_at_rest = false;
        s.host_data.clear();
        s.abort_at = None;
        s.disc_at = None;
    }

    /// Carry out a non-blocking action at once (`ended` set by `End`); a blocking one, or a
    /// DSP question, is handed back.
    fn act(&self, a: LinkAction, ended: &mut bool) -> Option<LinkAction> {
        match a {
            LinkAction::Lines(l) => self.hub.send(&l),
            LinkAction::Pending { lines, front } => {
                let mut s = self.st();
                if front {
                    let mut v = lines;
                    v.append(&mut s.pending_lines);
                    s.pending_lines = v;
                } else {
                    s.pending_lines.extend(lines);
                }
            }
            LinkAction::Deliver { data, delay } => self.hub.deliver_later(data, delay),
            LinkAction::DeliverAtPtt(d) => self.st().deliver_after.push(d),
            LinkAction::Linked => {
                let mut s = self.st();
                s.linked = true;
                s.busy_taken();
                s.peer_heard = now();
            }
            LinkAction::End { tell, busy_after } => {
                let linked = self.st().linked;
                if linked || tell {
                    self.end_link(tell, busy_after);
                }
                *ended = true;
            }
            LinkAction::Dropped { busy_after } => {
                if self.st().linked {
                    self.end_link(true, busy_after);
                }
            }
            LinkAction::BusyAfterId { announce } => self.busy_after_id(announce),
            LinkAction::Note(n) => self.hub.link_note(&n),
            LinkAction::Setup(setup) => lock(&self.dsp).link(&setup),
            LinkAction::FlushPending => {
                let p = std::mem::take(&mut self.st().pending_lines);
                if !p.is_empty() {
                    self.hub.send(&p);
                }
            }
            other => return Some(other),
        }
        None
    }

    /// Host events during this station's transmission go to the machine as they come (its flags
    /// and deadlines are set then, a dropped link reported then); `End` among its actions ends
    /// the link at once and the drive loop after the transmission.
    fn host_events_now(&self) {
        let evs = self.host_events();
        for e in evs {
            let mut ended = false;
            for a in self.step(e) {
                if let Some(b) = self.act(a, &mut ended) {
                    log::warn!("during a transmission the link machine asked for {b:?}: dropped");
                }
            }
            if ended {
                self.st().ended_mid = true;
            }
        }
    }

    /// Carry out a blocking action: its result event, or `interrupted` when host events came
    /// first (a listening window or a wait; a transmission always completes).
    fn blocking(&self, a: &LinkAction) -> (LinkEvent, bool) {
        match a {
            LinkAction::Transmit { burst, after_end, lines } => {
                let r = lock(&self.dsp).render(burst, self.amp());
                let lit = self.tx_lights(burst, &r);
                let (s, e) = thread::scope(|sc| {
                    let h = sc.spawn(|| self.transmit_lit(r, *after_end, lines.clone(), lit));
                    while !h.is_finished() {
                        if !self.st().ended_mid && self.has_host_events() {
                            self.host_events_now();
                        }
                        self.wait_event(0.01);
                    }
                    h.join().unwrap_or((now(), now()))
                });
                (LinkEvent::Sent { start: s, end: e }, false)
            }
            LinkAction::Listen(req) => {
                // a dead input: nothing to hear until the window's end, a host event or the
                // device back
                while !self.input.alive() && !self.is_halted() {
                    if self.has_host_events() || self.overdue().is_some() {
                        return (LinkEvent::Heard(None), true);
                    }
                    let left = req.until - now();
                    if left <= 0.0 {
                        return (LinkEvent::Heard(None), false);
                    }
                    self.input.wait_alive(left.min(DEAD_LOOK_HOST));
                }
                let mut r = req.clone();
                if r.since.is_none() {
                    r.since = Some(self.input.sample_at(now()) - (EARLY_REPLY * RATE as f64) as i64);
                }
                let abort = || self.has_host_events() || self.overdue().is_some();
                let h = lock(&self.dsp).hear(&self.input, &r, &abort);
                if h.as_ref().is_some_and(crate::runner::link_heard) {
                    self.st().peer_heard = now();
                }
                if let Some(c) = lock(&self.dsp).take_points() {
                    self.hub.constellation(c);
                }
                if let Some(o) = lock(&self.dsp).take_offset() {
                    self.hub.offset(o);
                }
                if let Some(b) = lock(&self.dsp).take_behind() {
                    self.lag.note(b, 0);
                }
                if let Some(h) = &h {
                    self.rx_light(h);
                }
                if h.is_none() && now() < r.until && (self.has_host_events() || self.overdue().is_some()) {
                    return (LinkEvent::Heard(None), true);
                }
                (LinkEvent::Heard(h), false)
            }
            LinkAction::Wait { until } => {
                while now() < *until {
                    if self.has_host_events() || self.overdue().is_some() {
                        return (LinkEvent::Waited, true);
                    }
                    self.wait_event((*until - now()).clamp(0.001, 0.05));
                }
                (LinkEvent::Waited, false)
            }
            _ => unreachable!(),
        }
    }

    // --- transmit ---------------------------------------------------------------------------

    /// The lights of a transmission (the frame after the other's message 2 is a repeat).
    fn tx_lights(&self, b: &BurstSpec, r: &Rendered) -> (String, Vec<Lit>) {
        let secs = r.audio.len() as f64 / RATE as f64;
        let lead = r.marks.first().map(|m| m.0 as f64 / RATE as f64);
        let repeat = matches!(b, BurstSpec::Frame { .. }) && std::mem::take(&mut self.st().repeat_next);
        let name = match b {
            BurstSpec::Control { name } => name.clone(),
            BurstSpec::Concat(v) => match v.first() {
                Some(BurstSpec::Control { name }) => name.clone(),
                _ => String::new(),
            },
            BurstSpec::Frame { level, .. } => format!("frame L{level}"),
            BurstSpec::Cq { .. } => "cq".into(),
            BurstSpec::Broadcast { .. } => "broadcast".into(),
            BurstSpec::CwId { .. } => "cw id".into(),
            BurstSpec::Silence(_) => String::new(),
        };
        (name, lights::tx_lights(b, secs, lead, repeat))
    }

    /// The light of a burst heard (and a message 2 noted).
    fn rx_light(&self, h: &Heard) {
        let (name, good, secs) = match h {
            Heard::Control { name, start, end, .. } => (Some(name), true, (end - start) as f64 / RATE as f64),
            Heard::Frame { frame, b0, b1, .. } => (None, frame.as_ref().is_some_and(|f| f.crc_ok),
                                                   (b1 - b0) as f64 / RATE as f64),
        };
        if name.and_then(|n| n.msg.msg()) == Some(verityrf_modem::code::REPEAT) {
            self.st().repeat_next = true;
        }
        if let Some(lit) = lights::rx_light(name.map(|n| n.msg), good, secs.clamp(0.3, 1.5)) {
            let label = name.map(|n| n.to_string()).unwrap_or_else(|| "frame".into());
            self.hub.light(LightEvent { t: now(), tx: false, name: label, lit });
        }
    }

    /// `transmit` with the burst's lights lit as its audio starts.
    pub fn transmit_lit(&self, r: Rendered, after_end: Option<f64>, lines: Vec<String>,
                        lit: (String, Vec<Lit>)) -> (f64, f64) {
        let (name, lits) = lit;
        self.transmit_with(r, after_end, lines, move |hub, t| {
            for l in &lits {
                hub.light(LightEvent { t, tx: true, name: name.clone(), lit: l.clone() });
            }
        })
    }

    /// Put a burst on the air `turnaround` after `after_end`, with the pending lines + `lines`
    /// + PTT ON in one write as its audio reaches the device (BUSY ON after it if not busy),
    /// PTT OFF when it has played. Returns its (start, end) on the air.
    pub fn transmit(&self, r: Rendered, after_end: Option<f64>, lines: Vec<String>) -> (f64, f64) {
        self.transmit_with(r, after_end, lines, |_, _| {})
    }

    /// `transmit`, calling `on_air` with the hub and the time as the audio starts.
    fn transmit_with(&self, r: Rendered, after_end: Option<f64>, lines: Vec<String>,
                     on_air: impl Fn(&Hub, f64)) -> (f64, f64) {
        let ta = self.cfg.turnaround.unwrap_or(CALLER_TURNAROUND);
        let marks = r.marks;
        let hub = self.hub.clone();
        let (s, e) = self.output.play(r.audio, after_end, ta, |edge| match edge {
            Edge::On => {
                let (mut all, was_busy, deliver) = {
                    let mut s = self.st();
                    let p = std::mem::take(&mut s.pending_lines);
                    let b = s.busy;
                    s.busy = true;
                    s.busy_taken();
                    (p, b, std::mem::take(&mut s.deliver_after))
                };
                all.extend(lines.iter().cloned());
                all.push("PTT ON".into());
                hub.send(&all);
                if !was_busy {
                    hub.send1("BUSY ON");
                }
                for d in deliver {
                    hub.deliver_later(d, DELIVER_LISTENER);
                }
                let t_on = now();
                on_air(&hub, t_on);
                for (off, line) in marks.iter().cloned() {
                    let h = hub.clone();
                    thread::spawn(move || {
                        sleep_until(t_on + off as f64 / RATE as f64);
                        h.send1(&line);
                    });
                }
            }
            Edge::Off => hub.send1("PTT OFF"),
        });
        let (t0, t1) = (self.output.on_air(s), self.output.on_air(e));
        let behind = now() - t1;
        log::debug!("transmit: samples {s}..{e} on the air {:+.3}..{:+.3} s from now (late starts {})",
                    t0 - now(), -behind, self.output.late());
        // PTT OFF comes PTT_OFF_LAG after the burst's end on the output's clock: an end further
        // back means that clock is behind the device (the writer fell behind and the device
        // played silence), and the PTT lines went out before the audio did
        if behind > OUTPUT_BEHIND && !self.behind_told.swap(true, std::sync::atomic::Ordering::Relaxed) {
            log::warn!("the output's clock is {behind:.1} s behind the sound device (its writer fell behind): \
                        PTT ON / OFF went out before the audio; this computer is too slow for the modem");
        }
        (t0, t1)
    }

    /// The link has ended: DISCONNECTED (unless the sound card's loss already said it), a
    /// deferred MYCALL applied, the unsent queue dropped, BUSY as `busy_after` says.
    pub fn end_link(&self, tell: bool, busy_after: BusyAfter) {
        let told = {
            let mut s = self.st();
            let t = s.audio_told;
            s.audio_told = false;
            t
        };
        if tell && !told {
            self.hub.send1("DISCONNECTED");
        }
        {
            let mut s = self.st();
            s.linked = false;
            s.want_drop = false;
            s.want_disc = false;
            s.stream.clear();
            s.busy_taken();
        }
        {
            let mut out = HubOut(self.hub.clone());
            self.hub.host().link_ended(&mut out);
        }
        let after = match busy_after {
            BusyAfter::Detector => return,
            BusyAfter::Now => 0.0,
            BusyAfter::After(s) => s,
        };
        let mut s = self.st();
        if !s.busy {
            return;
        }
        if after <= 0.0 {
            s.busy = false;
            drop(s);
            self.hub.send1("BUSY OFF");
            return;
        }
        s.busy_gen += 1;
        let generation = s.busy_gen;
        drop(s);
        let hub = self.hub.clone();
        let me = self.me.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs_f64(after));
            let Some(e) = me.upgrade() else { return };
            let mut s = e.st();
            // (not when the busy detector heard a burst meanwhile: its own OFF follows)
            if s.busy && s.busy_gen == generation && !s.linked && s.req.is_none() {
                s.busy = false;
                drop(s);
                hub.send1("BUSY OFF");
            }
        });
    }

    /// After this station's disconnect + CW ID: BUSY ON when the other's own ID comes in within
    /// 1 s, BUSY OFF `BUSY_OFF_HEARD` after it ends. `announce` false (a listener after its
    /// message 3 + ID): BUSY was never cleared; BUSY OFF when the caller's ID has ended, or at
    /// once.
    pub fn busy_after_id(&self, announce: bool) {
        let ear = &self.input;
        let since = ear.sample_at(now() - 0.3);
        let end = now() + 1.0;
        while ear.onset(since).is_none() {
            let (linked, req) = {
                let s = self.st();
                (s.linked, s.req.is_some())
            };
            if now() > end || linked || req {
                let mut s = self.st();
                if !announce && s.busy && !s.linked {
                    s.busy = false;
                    drop(s);
                    self.hub.send1("BUSY OFF");
                }
                return;
            }
            ear.wait(ear.n() + BLOCK as i64, 0.05);
        }
        if announce {
            {
                let mut s = self.st();
                s.busy = true;
                s.busy_taken();
            }
            self.hub.send1("BUSY ON");
        }
        loop {
            if ear.quiet_since(ear.sample_at(now() - 0.2)) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_secs_f64(BUSY_OFF_HEARD));
        let mut s = self.st();
        if s.busy && !s.linked && s.req.is_none() {
            s.busy = false;
            drop(s);
            self.hub.send1("BUSY OFF");
        }
    }

    /// The CQ / beacon burst with its sender lines: OK, PENDING, PTT ON (BUSY ON) at once,
    /// `BITRATE (1)  18 bps TX` after the lead-in (the DSP's mark), PTT OFF, CANCELPENDING 0.04 s
    /// after it, BUSY OFF 0.02 s after that.
    fn send_cq(&self, call: &str, bw: u32) {
        let b = BurstSpec::Cq { call: call.into(), bw };
        let r = lock(&self.dsp).render(&b, self.amp());
        let lit = self.tx_lights(&b, &r);
        self.st().busy_tx = true;
        self.transmit_lit(r, None, vec!["OK".into(), "PENDING".into()], lit);
        self.st().busy_tx = false;
        thread::sleep(Duration::from_secs_f64(0.04));
        self.hub.send1("CANCELPENDING");
        let busy = {
            let s = self.st();
            s.busy && !s.linked
        };
        if busy {
            thread::sleep(Duration::from_secs_f64(0.02));
            self.st().busy = false;
            self.hub.send1("BUSY OFF");
        }
    }

    /// A KISS broadcast with its sender lines: PENDING, PTT ON, BUSY ON in one write;
    /// `BITRATE (L)  N bps TX` as each frame starts (the DSP's marks); PTT OFF; CANCELPENDING
    /// 0.08 s after it; BUSY OFF 0.03 s after that.
    fn send_broadcast(&self, content: Vec<u8>) {
        let clear = self.persist();
        {
            let mut s = self.st();
            s.bcast_waits = false;
            if std::mem::take(&mut s.bcast_drop) || self.is_halted() {
                return;
            }
            if !clear {
                s.bcast_q.push_front(content);   // a link or a call came first: later
                return;
            }
        }
        let b = BurstSpec::Broadcast { content };
        let r = lock(&self.dsp).render(&b, self.amp());
        let lit = self.tx_lights(&b, &r);
        self.st().busy_tx = true;
        self.transmit_lit(r, None, vec!["PENDING".into()], lit);
        self.st().busy_tx = false;
        thread::sleep(Duration::from_secs_f64(0.08));
        self.hub.send1("CANCELPENDING");
        let busy = {
            let s = self.st();
            s.busy && !s.linked
        };
        if busy {
            thread::sleep(Duration::from_secs_f64(0.03));
            self.st().busy = false;
            self.hub.send1("BUSY OFF");
        }
    }

    /// The KISS sender's p-persistence: a 200 ms timer; at 500 Hz (unless IGNOREKISSDCD ON) the frame waits
    /// while busy and PERSIST_HOLD after the busy detector clears, then goes when a draw is <=
    /// the persistence (at a tick, or the moment the hold ends); at 2300 / 2750 Hz it goes the
    /// moment the channel is clear. False: a link or call came first.
    pub fn persist(&self) -> bool {
        let p = self.cfg.persistence;
        let mut rng = rand::thread_rng();
        let mut tick = now() + PERSIST_SLOT;
        let mut was_held = true;
        loop {
            thread::sleep(Duration::from_millis(10));
            let (linked, req, busy, cleared, drop) = {
                let s = self.st();
                (s.linked, s.req.is_some(), s.busy, s.busy_cleared, s.bcast_drop)
            };
            if linked || req || drop || self.is_halted() {
                return false;
            }
            let (ignore, bw) = {
                let h = self.hub.host();
                (h.ignore_dcd, h.bw)
            };
            let t = now();
            let at_tick = t >= tick;
            if at_tick {
                tick += PERSIST_SLOT * (((t - tick) / PERSIST_SLOT) as i64 + 1).max(1) as f64;
            }
            if ignore {
                if at_tick {
                    return true;
                }
                continue;
            }
            if bw != 500 {
                if !busy {
                    return true;
                }
                continue;
            }
            let held = busy || t - cleared < PERSIST_HOLD;
            let hold_end = was_held && !held;
            was_held = held;
            if (at_tick || hold_end) && !held && rng.r#gen::<f64>() <= p {
                return true;
            }
        }
    }
}

/// What the ports (command, data, KISS, status) need of an engine, HF or FM.
pub trait HostEngine: Send + Sync + 'static {
    fn view(&self) -> EngineView;
    /// A session is under way: a call or CQ asked for, an incoming connection being answered,
    /// or a link.
    fn in_session(&self) -> bool {
        let v = self.view();
        v.linked || v.request
    }
    /// Bytes from the data port.
    fn write(&self, data: &[u8]);
    /// A KISS frame's content from a KISS client.
    fn broadcast(&self, content: Vec<u8>);
    /// The command port's handle on the engine.
    fn control(&self) -> Box<dyn EngineControl>;
    fn input(&self) -> &Arc<Input>;
    /// The transmit stream (with the hardware PTT).
    fn output(&self) -> &Arc<Output>;
    /// The tune tone's peak amplitude now (HF: the transmit amplitude; FM: from the drive
    /// level).
    fn tune_amp(&self) -> f32;
    /// Set the transmit amplitude live (HF; FM's level is the drive level: false).
    fn set_amp(&self, _amp: f32) -> bool {
        false
    }
    /// End the engine's threads (the engine is not used again).
    fn halt(&self) {}
    /// The transmit amplitude (HF; None on FM).
    fn amp(&self) -> Option<f32> {
        None
    }
    /// Each of the engine's short-held locks and whether it is free now.
    fn lock_probe(&self) -> Vec<(&'static str, bool)> {
        Vec::new()
    }
    /// How far the receiver runs behind the input (None: no receiver).
    fn rx_lag(&self) -> Option<&crate::system::RxLag> {
        None
    }
    /// FM: the busy detection setting and what the channel sense sees now (HF: None).
    fn fm_busy(&self) -> Option<(verityrf_fm::rx::sense::Sensitivity, verityrf_fm::rx::sense::SenseView)> {
        None
    }
    /// FM: set the busy detection live (HF: false).
    fn set_fm_busy(&self, _s: verityrf_fm::rx::sense::Sensitivity) -> bool {
        false
    }
    /// Drop the link data queued after the frames in flight and `keep` bytes more, up to the
    /// last `tail` bytes; the bytes dropped (None: the engine cannot).
    fn drop_unsent(&self, _keep: usize, _tail: usize) -> Option<usize> {
        None
    }
}

impl HostEngine for Engine {
    fn view(&self) -> EngineView {
        Engine::view(self)
    }
    fn in_session(&self) -> bool {
        let s = self.st();
        s.linked || s.req.is_some() || (s.listening && !s.machine_at_rest)
    }
    fn rx_lag(&self) -> Option<&crate::system::RxLag> {
        Some(&self.lag)
    }
    fn halt(&self) {
        self.halted.store(true, std::sync::atomic::Ordering::SeqCst);
        self.wake_all();
    }
    fn write(&self, data: &[u8]) {
        Engine::write(self, data)
    }
    fn broadcast(&self, content: Vec<u8>) {
        Engine::broadcast(self, content)
    }
    fn control(&self) -> Box<dyn EngineControl> {
        Box::new(EngineRef(self.me.upgrade().expect("engine alive")))
    }
    fn input(&self) -> &Arc<Input> {
        &self.input
    }
    fn output(&self) -> &Arc<Output> {
        &self.output
    }
    fn tune_amp(&self) -> f32 {
        Engine::amp(self)
    }
    fn set_amp(&self, amp: f32) -> bool {
        Engine::set_amp(self, amp);
        true
    }
    fn amp(&self) -> Option<f32> {
        Some(Engine::amp(self))
    }
    fn lock_probe(&self) -> Vec<(&'static str, bool)> {
        use crate::stuck::free;
        vec![("engine state", free(&self.st)), ("link machine", free(&self.machine))]
    }
}

/// `EngineControl` for the command port.
pub struct EngineRef(pub Arc<Engine>);

impl EngineControl for EngineRef {
    fn view(&self) -> EngineView {
        self.0.view()
    }
    fn connect(&mut self, src: &str, dst: &str) {
        self.0.connect(src, dst)
    }
    fn cq(&mut self, call: &str, bw: u32) {
        self.0.cq(call, bw)
    }
    fn disconnect(&mut self) {
        self.0.disconnect()
    }
    fn abort(&mut self) {
        self.0.abort()
    }
    fn drop_link(&mut self) {
        self.0.drop_link()
    }
    fn wake(&mut self) {
        self.0.wake_all()
    }
    fn clean_tx_buffer(&mut self) -> Clean {
        self.0.clean_tx_buffer()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_calls() {
        // Probes for a prefix or length that N0CALL..N2CALL and the AA-AL 2x3 forms lack are
        // built from them by the one change the property needs.
        let with_first = |first: &str, call: &str| format!("{first}{}", &call[1..]);
        // US format, 4-6 characters, the SSID and case not counted: K, N or W with a digit and
        // 1-4 letters (N1CALL, K and W in place of its N); K, N or W and a second letter before
        // the digit (N in place of AA0AAA's first A); A with A-L then a digit (AA0AAA-5,
        // AL0AAA); the 4-character shortest (N2CALL cut to 4)
        let us = [
            "N1CALL".to_string(), "N0CALL".into(), "N2CALL-3".into(), "n1call".into(),
            with_first("K", "N1CALL"), with_first("W", "N1CALL"), with_first("N", "AA0AAA"),
            "AA0AAA-5".into(), "AL0AAA".into(), "N2CALL"[..4].to_string(),
        ];
        for c in &us {
            assert!(is_us_call(c), "{c}");
        }
        // not: another prefix (Q0CALL); A with a letter past L (AL0AAA with M for L); 7
        // characters (N1CALLS); a digit first (1ABC); 3 characters (N1CALL cut to 3); three
        // letters before the digit (NNN1C)
        let not = [
            "Q0CALL".to_string(), "AL0AAA".replacen('L', "M", 1), "N1CALLS".into(), "1ABC".into(),
            "N1CALL"[..3].to_string(), "NNN1C".into(),
        ];
        for c in &not {
            assert!(!is_us_call(c), "{c}");
        }
    }

    fn listening_busy() -> St {
        let mut s = St { listening: true, machine_at_rest: true, ..St::default() };
        assert!(s.detector_on());
        s
    }

    #[test]
    fn busy_off_while_the_listener_is_busy_comes_once_it_rests() {
        let mut s = listening_busy();
        s.machine_at_rest = false;
        assert!(!s.detector_off(1.0));
        assert!(s.busy);
        assert!(!s.settle_busy(1.1), "the listener still holds BUSY");
        s.machine_at_rest = true;
        assert!(s.settle_busy(1.2));
        assert!(!s.busy);
        assert_eq!(s.busy_cleared, 1.2);
        assert!(!s.settle_busy(1.3), "one BUSY OFF");
    }

    #[test]
    fn busy_off_held_by_a_pending_call_or_own_burst_comes_after_it() {
        let mut s = listening_busy();
        s.req = Some(Req::Connect(String::new(), String::new()));
        assert!(!s.detector_off(1.0));
        s.req = None;
        assert!(s.settle_busy(1.1));

        let mut s = listening_busy();
        s.busy_tx = true;
        assert!(!s.detector_off(1.0));
        s.busy_tx = false;
        assert!(s.settle_busy(1.1));
    }

    #[test]
    fn busy_off_after_listen_off() {
        let mut s = listening_busy();
        s.machine_at_rest = false;
        assert!(!s.detector_off(1.0));
        s.listening = false;
        assert!(s.settle_busy(1.1));
    }

    #[test]
    fn a_new_burst_or_a_link_takes_over_an_owed_off() {
        let mut s = listening_busy();
        s.machine_at_rest = false;
        assert!(!s.detector_off(1.0));
        assert!(!s.detector_on(), "BUSY is already on");
        s.machine_at_rest = true;
        assert!(!s.settle_busy(1.1), "the new burst's own OFF clears it");
        assert!(s.detector_off(1.2));

        let mut s = listening_busy();
        s.machine_at_rest = false;
        assert!(!s.detector_off(1.0));
        s.linked = true;
        s.busy_taken();
        s.linked = false;
        s.machine_at_rest = true;
        assert!(!s.settle_busy(1.1), "the link's end rule clears it");
        assert!(s.busy);
    }

    #[test]
    fn busy_off_at_once_when_nothing_holds_it() {
        let mut s = listening_busy();
        assert!(s.detector_off(1.0));
        assert!(!s.busy);
    }
}
