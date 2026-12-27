//! VerityRF's HF modem inside droidHPSDR. What `verityrf::run` puts together, with the radio's own sound and transmit
//! switch in place of a sound card's: the receiver's sound comes in by [`dv_feed`], the transmitter takes its sound with
//! [`dv_render`], and `ptt` is called when it wants to key. Pat (or any VARA program) talks to the ports, on this machine
//! only. GPL v3 or later, as VerityRF.

use std::ffi::{c_char, c_int, c_void};
use std::sync::Arc;

use verityrf_audio::output::{OutputShared, CHUNK};
use verityrf_audio::ptt::{Guarded, Ptt};
use verityrf_audio::{now, Input, Output};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::Hub;
use verityrf_host::modem_dsp::{ModemDsp, ModemMonitor};
use verityrf_host::runner::RealLinks;
use verityrf_host::server::{self, Halt, Ports};
use verityrf_host::{status, Host};
use verityrf_modem::rx::FrameRx;

/// Asked to key (1) or let go (0); 0 = done, anything else = it wasn't allowed.
pub type PttFn = extern "C" fn(ctx: *mut c_void, on: c_int) -> c_int;

/// What the modem is started with.
#[repr(C)]
pub struct DvConfig {
    pub bandwidth: c_int,
    pub cmd_port: c_int,
    /// readings as JSON, on this machine only; 0 = none
    pub status_port: c_int,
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
    status: Option<status::StatusServer>,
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
    input.lock().factor = 1.25;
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
    let cfg = EngineConfig { amp: c.amp as f32, turnaround: Some(0.115), kiss: false, ..EngineConfig::default() };
    use verityrf_host::iface::Dsp;
    let engine = Engine::new(hub.clone(), input.clone(), output.clone(), cfg, Box::new(d),
                             Box::new(ModemMonitor::new(frx, false, set)), Box::new(RealLinks));
    engine.start();
    let e: Arc<dyn HostEngine> = engine.clone();
    let halt = Arc::new(Halt::default());
    let ports = Ports { bind: "127.0.0.1".into(), cmd: c.cmd_port as u16, kiss: None };
    let (ca, _, _) = server::serve(&ports, hub.clone(), e.clone(), halt.clone()).map_err(|e| e.to_string())?;
    hub.start_activity(ca.port(), None);
    let status = if c.status_port > 0 {
        let so = status::StatusOptions { bind: "127.0.0.1".into(), port: c.status_port as u16, token: None, config_path: String::new(),
                                         cmd_port: ca.port(), restart: None, recording: None,
                                         logs: Arc::new(verityrf_host::logfiles::LogFiles::new(Vec::new(), true)), kiss: false };
        Some(status::serve(&so, hub.clone(), e.clone())?)
    } else {
        None
    };
    Ok(Box::new(Dv { hub, input, shared, output, engine, halt, status }))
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
    if let Some(s) = &d.status {
        s.stop();
    }
    d.output.stop();
    d.output.close_ptt();
}
