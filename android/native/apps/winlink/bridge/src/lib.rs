//! VerityRF's HF modem inside droidHPSDR. What `verityrf::run` puts together, with the radio's own sound and transmit
//! switch in place of a sound card's: the receiver's sound comes in by [`dv_feed`], the transmitter takes its sound with
//! [`dv_render`], and `ptt` is called when it wants to key. Pat (or any VARA program) talks to the ports, on this machine
//! only. GPL v3 or later, as VerityRF.

use std::ffi::{c_char, c_int, c_void};
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use verityrf_audio::output::{OutputShared, CHUNK};
use verityrf_audio::ptt::{Guarded, Ptt};
use verityrf_audio::{now, Input, Output};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::{Hub, HubEvent};
use verityrf_host::modem_dsp::{ModemDsp, ModemMonitor};
use verityrf_host::runner::RealLinks;
use verityrf_host::server::{self, Halt, Ports};
use verityrf_host::{status, Host};
use verityrf_host::kiss;
use verityrf_modem::{kiss_bcast, rx::FrameRx};

/// Asked to key (1) or let go (0); 0 = done, anything else = it wasn't allowed.
pub type PttFn = extern "C" fn(ctx: *mut c_void, on: c_int) -> c_int;

/// What the modem is started with.
#[repr(C)]
pub struct DvConfig {
    pub bandwidth: c_int,
    pub cmd_port: c_int,
    /// sound asked for this long before it is on the air, s
    pub ahead: f64,
    /// keyed this long before the sound, let go this long after, s
    pub lead: f64,
    pub tail: f64,
    /// the longest it may stay keyed, s
    pub max_key: f64,
    pub amp: f64,
    pub ptt: Option<PttFn>,
    pub ctx: *mut c_void,
    /// packets without a link (KISS; APRS): 0 no; -1 by [`dv_kiss`] and the news only, and then nobody gets a port;
    /// anything else: that port as well
    pub kiss: c_int,
}

struct Key {
    f: PttFn,
    ctx: usize,
    lead: f64,
    tail: f64,
}

impl Ptt for Key {
    fn set(&mut self, on: bool) -> std::io::Result<()> {
        match (self.f)(self.ctx as *mut c_void, on as c_int) {
            0 => Ok(()),
            n => Err(std::io::Error::other(format!("not allowed ({n})"))),
        }
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn describe(&self) -> String {
        "the radio".into()
    }
}

/// A running modem.
pub struct Dv {
    hub: Arc<Hub>,
    input: Arc<Input>,
    shared: Arc<OutputShared>,
    output: Arc<Output>,
    engine: Arc<Engine>,
    halt: Arc<Halt>,
    view: Arc<View>,
}

/// What the screen shows of a link, as lines of words with tabs between them ([`dv_news`], [`dv_state`]).
#[derive(Default)]
struct View {
    news: Mutex<VecDeque<String>>,
    sent: AtomicU64,
    got: AtomicU64,
    since: Mutex<Option<f64>>,
    /// S/N, the speed sent, the speed received: said since the last link ended (the hub keeps the old ones)
    fresh: [AtomicBool; 3],
    /// the S/N the hub said last: a packet's comes just before it
    sn: Mutex<String>,
}

/// More than this waiting: nobody looks, the oldest goes.
const NEWS: usize = 400;

impl View {
    fn say(&self, l: String) {
        let mut q = self.news.lock().unwrap();
        if q.len() >= NEWS {
            q.pop_front();
        }
        q.push_back(l);
    }

    fn follow(self: &Arc<Self>, hub: &Hub) {
        let v = self.clone();
        hub.subscribe(move |l| {
            let len = || l.text.split(' ').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
            match l.dir.as_str() {
                "D>" => {
                    v.sent.fetch_add(len(), Ordering::Relaxed);
                }
                "D<" => {
                    v.got.fetch_add(len(), Ordering::Relaxed);
                }
                "<" if l.text.starts_with("CONNECTED ") => {
                    v.sent.store(0, Ordering::Relaxed);
                    v.got.store(0, Ordering::Relaxed);
                    *v.since.lock().unwrap() = Some(l.t);
                }
                "<" if l.text == "DISCONNECTED" => {
                    *v.since.lock().unwrap() = None;
                    v.fresh.iter().for_each(|f| f.store(false, Ordering::Relaxed));
                }
                "<" if l.text.starts_with("SN ") => {
                    v.fresh[0].store(true, Ordering::Relaxed);
                    *v.sn.lock().unwrap() = l.text[3..].trim().to_string();
                }
                // a packet heard: its length and the KISS frame, in hex
                "K<" => {
                    let sn = std::mem::take(&mut *v.sn.lock().unwrap());
                    if let Some(c) = l.text.split(' ').nth(1).and_then(unhex).and_then(|b| kiss::KissReader::default().feed(&b).pop()) {
                        v.say(format!("k\t{:.2}\t{}\t{}", l.t, sn, hex(&c)));
                    }
                }
                // a packet's turn is over; whether it went out, the transmitter knows
                "<" if l.text == "CANCELPENDING" => v.say("z".into()),
                "<" if l.text.starts_with("BITRATE ") => v.fresh[if l.text.ends_with("TX") { 1 } else { 2 }].store(true, Ordering::Relaxed),
                _ => {}
            }
        });
        let v = self.clone();
        hub.subscribe_events(move |e| match e {
            HubEvent::Light(l) => v.say(format!("l\t{:.2}\t{}\t{}\t{:.2}\t{}", l.t + l.lit.at, l.tx as u8, l.lit.light, l.lit.secs, l.lit.red as u8)),
            HubEvent::Activity(a) => v.say(format!("a\t{:.0}\t{}\t{}", a.t, a.kind, a.text.replace(['\t', '\n', '\r'], " "))),
            HubEvent::Constellation(c) => {
                // up to 200 points, two numbers of two hex digits each: 128 = 0, 1/64 a step
                let mut s = format!("g\t{}\t{}\t{}\t", c.level, c.family, c.bits);
                for p in c.points.iter().step_by(c.points.len().div_ceil(200).max(1)) {
                    for x in p {
                        let _ = write!(s, "{:02x}", (x * 64.0 + 128.0).round().clamp(0.0, 255.0) as u8);
                    }
                }
                v.say(s);
            }
            _ => {}
        });
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok())).collect()
}

fn words(s: &Option<String>) -> &str {
    s.as_deref().unwrap_or("")
}

/// The line of now: v, the time, idle | connecting | linked, with whom, PTT, BUSY, the level and speed sent and received as VARA says
/// them, S/N (or nothing), bytes waiting, sent, received, the link's start (0: none), width, compression, listening, level, noise, peak (dB).
fn state(d: &Dv) -> String {
    let st = d.hub.status();
    let (listen, bw, comp) = {
        let h = d.hub.host();
        (h.listen, h.bw, h.compression.clone())
    };
    let (level, floor) = {
        let g = d.input.lock();
        (g.level_db(), 20.0 * g.floor.max(1e-10).log10())
    };
    let fresh = |i: usize| d.view.fresh[i].load(Ordering::Relaxed);
    let t0 = d.view.since.lock().unwrap().unwrap_or(0.0);
    format!("v\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{}\t{}\t{}\t{:.0}\t{:.0}\t{:.0}",
            now(), st.state, words(&st.peer), st.ptt as u8, st.busy as u8, if fresh(1) { words(&st.bitrate_tx) } else { "" }, if fresh(2) { words(&st.bitrate_rx) } else { "" },
            st.snr.filter(|_| fresh(0)).map(|x| format!("{x:.1}")).unwrap_or_default(), st.buffer.unwrap_or(0),
            d.view.sent.load(Ordering::Relaxed), d.view.got.load(Ordering::Relaxed), t0, bw, comp, listen as u8,
            level, floor, status::peak_db(&d.input, 0.25))
}

fn start(c: &DvConfig) -> Result<Box<Dv>, String> {
    let bw = c.bandwidth as u32;
    let mut host = Host::new();
    host.bw = bw;
    let set = verityrf_host::config::Config::default().modem.table_set_now();
    host.table_set = set.to_string();
    let hub = Hub::new(host, None);
    // the receivers of every bandwidth, warmed before any sound comes
    let mut frx = FrameRx::new(500, 8, set)?;
    frx.monitor = true;
    verityrf_host::hearing::warm_rx_levels(&mut frx, &[verityrf_modem::cq::CQ_LEVEL]);
    let mut d = ModemDsp::with_set(set);
    d.hearing.points = true;
    for b in [500, 2300, 2750].into_iter().filter(|&b| b != bw).chain([bw]) {
        d.set_mode(b);
    }
    let input = Arc::new(Input::link());
    // a signal starts where the level is this many times the noise. VerityRF's 1.7 (4.6 dB) misses weak ones; ours can be nearer
    // the noise because wl_radio.c lets through no more than the signal's own width. Noise alone never passed it (tools/winlink/two.c, IDLE)
    // 1.45, not 1.25 (until 2026-12-30): a band whose noise swings and crackles (40 m) was a signal nearly all the time then, so the
    // calls came unevenly and a link in the roughest noise carried nothing; from 3 dB up it's as fast, at 0 dB about half, 500 Hz is
    // better throughout (APPS-PLAN). Packets keep 1.25: tested with that, and nothing waits for an answer there
    input.lock().factor = if c.kiss != 0 { 1.25 } else { 1.45 };
    if c.kiss != 0 {
        input.lock().steady_up = 4000; // 40 s: a packet lasts up to 32 and would be taken for the noise
    }
    let shared = OutputShared::new(c.ahead, CHUNK, Some(input.clone()));
    let ptt: Option<Box<dyn Ptt>> = c.ptt.map(|f| {
        let h = Arc::downgrade(&hub);
        let k = Key { f, ctx: c.ctx as usize, lead: c.lead, tail: c.tail };
        Box::new(Guarded::new(Box::new(k), c.max_key, Some(Box::new(move |m| {
            if let Some(h) = h.upgrade() {
                h.ptt_max_released(m);
            }
        })))) as Box<dyn Ptt>
    });
    let output = Arc::new(Output::new(shared.clone(), ptt));
    let cfg = EngineConfig { amp: c.amp as f32, turnaround: Some(0.115), kiss: c.kiss != 0, ..EngineConfig::default() };
    use verityrf_host::iface::Dsp;
    let engine = Engine::new(hub.clone(), input.clone(), output.clone(), cfg, Box::new(d),
                             Box::new(ModemMonitor::new(frx, c.kiss != 0, set)), Box::new(RealLinks));
    engine.start();
    let e: Arc<dyn HostEngine> = engine.clone();
    let halt = Arc::new(Halt::default());
    let mut port = 0;
    if c.kiss >= 0 {
        let ports = Ports { bind: "127.0.0.1".into(), cmd: c.cmd_port as u16, kiss: Some(c.kiss as u16).filter(|&p| p > 0) };
        port = server::serve(&ports, hub.clone(), e.clone(), halt.clone()).map_err(|e| e.to_string())?.0.port();
    }
    let view = Arc::new(View::default());
    view.follow(&hub);
    hub.start_activity(port, None);
    Ok(Box::new(Dv { hub, input, shared, output, engine, halt, view }))
}

/// Start; NULL when it can't (why goes to `err`, up to `len` bytes).
///
/// # Safety
/// `c` points to a config; `err` to `len` bytes or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_start(c: *const DvConfig, err: *mut c_char, len: usize) -> *mut Dv {
    let r = std::panic::catch_unwind(|| start(unsafe { &*c })).unwrap_or_else(|_| Err("the modem failed to start".into()));
    match r {
        Ok(d) => Box::into_raw(d),
        Err(e) => {
            if !err.is_null() && len > 0 {
                let b = e.as_bytes();
                let n = b.len().min(len - 1);
                unsafe {
                    std::ptr::copy_nonoverlapping(b.as_ptr(), err as *mut u8, n);
                    *err.add(n) = 0;
                }
            }
            std::ptr::null_mut()
        }
    }
}

/// The receiver's sound, 48 kHz mono, as it comes (silence while transmitting: the clock must go on).
///
/// # Safety
/// `d` from [`dv_start`]; `x` points to `n` samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_feed(d: *const Dv, x: *const f32, n: usize) {
    unsafe { (*d).input.feed(std::slice::from_raw_parts(x, n)) }
}

/// The next `n` samples for the transmitter, 48 kHz mono; asked for steadily, also in receive (silence then).
/// `queued`: how long until the last of them is on the air, s.
///
/// # Safety
/// `d` from [`dv_start`]; `x` points to room for `n` samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_render(d: *const Dv, x: *mut f32, n: usize, queued: f64) {
    let (d, out) = unsafe { (&*d, std::slice::from_raw_parts_mut(x, n)) };
    d.shared.render(out);
    d.shared.report(d.shared.rendered(), now(), queued);
}

/// The receiver went to another frequency: the modem learns the noise there afresh. `again`: the same move, a little later.
///
/// # Safety
/// `d` from [`dv_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_retuned(d: *const Dv, again: c_int) {
    unsafe { (*d).input.retuned(again != 0) }
}

fn give(s: &str, buf: *mut c_char, len: usize) -> usize {
    let n = s.len().min(len.saturating_sub(1));
    unsafe {
        std::ptr::copy_nonoverlapping(s.as_ptr(), buf as *mut u8, n);
        *buf.add(n) = 0;
    }
    n
}

/// The next thing that happened, as a line: its length, 0 = nothing (more). l: a signal began (time, ours, which, seconds, red);
/// a: an event (time, kind, text); g: how the last frame's points lay (level, FSK | PSK | OFDM, bits, the points).
///
/// # Safety
/// `d` from [`dv_start`]; `buf` has room for `len` bytes, `len` > 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_news(d: *const Dv, buf: *mut c_char, len: usize) -> usize {
    let d = unsafe { &*d };
    let l = d.view.news.lock().unwrap().pop_front();
    l.map_or(0, |l| give(&l, buf, len))
}

/// How things are now, as a line ([`state`]).
///
/// # Safety
/// As [`dv_news`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_state(d: *const Dv, buf: *mut c_char, len: usize) -> usize {
    give(&state(unsafe { &*d }), buf, len)
}

/// A packet to send, as a KISS client gives it (its type, then the frame): it goes when the channel is clear, and "z" is the news
/// when its turn is over. 1 = it waits; 0 = it can't be sent.
///
/// # Safety
/// `d` from [`dv_start`]; `x` points to `n` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_kiss(d: *const Dv, x: *const u8, n: usize) -> c_int {
    let (d, x) = unsafe { (&*d, std::slice::from_raw_parts(x, n)) };
    if !kiss::accepted(x) || kiss_bcast::plan(x).is_err() {
        return 0;
    }
    d.engine.broadcast(x.to_vec());
    1
}

/// The packets that still wait for a clear channel are dropped, without a "z". 1 = they were; 0 = there was none, or it's going out.
///
/// # Safety
/// `d` from [`dv_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_kiss_back(d: *const Dv) -> c_int {
    unsafe { (*d).engine.take_back() as c_int }
}

/// End the link or the call now, without a goodbye.
///
/// # Safety
/// `d` from [`dv_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_abort(d: *const Dv) {
    unsafe { (*d).engine.abort() }
}

/// Stop: lets go of the transmitter first.
///
/// # Safety
/// `d` from [`dv_start`], not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dv_stop(d: *mut Dv) {
    let d = unsafe { Box::from_raw(d) };
    d.output.release_ptt();
    d.halt.stop();
    d.hub.close_clients();
    d.engine.halt();
    d.output.stop();
    d.output.close_ptt();
}
