//! Hamlib, the rig control library, linked statically (see build.rs), with a small safe wrapper.
//!
//! The declarations below are written by hand and touch no Hamlib struct: a rig is an opaque
//! pointer, every setting goes through `rig_set_conf` by token name, and capabilities are read
//! through `rig_get_caps_int` / `rig_get_caps_cptr`. These functions keep the same signatures
//! from Hamlib 4.5 to 5.0. When Hamlib is not built in (`available()` is false) every call
//! returns `Error::NotBuilt`.
//!
//! Hamlib's rig handles are not shared between threads: a `Rig` is `Send` (moved to the thread
//! that owns it) but not `Sync`.

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::fmt;

pub type Vfo = u32;
pub const VFO_NONE: Vfo = 0;
pub const VFO_A: Vfo = 1 << 0;
pub const VFO_B: Vfo = 1 << 1;
pub const VFO_SUB: Vfo = 1 << 25;
pub const VFO_MAIN: Vfo = 1 << 26;
pub const VFO_CURR: Vfo = 1 << 29;
pub const VFO_TX_FLAG: Vfo = 1 << 30;
/// The transmit VFO of the current one.
pub const VFO_TX: Vfo = VFO_CURR | VFO_TX_FLAG;

/// `ptt_t`: the PTT states `rig_set_ptt` takes.
pub const PTT_OFF: i32 = 0;
pub const PTT_ON: i32 = 1;
pub const PTT_ON_MIC: i32 = 2;
pub const PTT_ON_DATA: i32 = 3;

/// `ptt_type_t`: how a model (or the configured `ptt_type`) keys the transmitter.
pub const PTT_TYPE_NONE: i64 = 0;
pub const PTT_TYPE_RIG: i64 = 1;
pub const PTT_TYPE_DTR: i64 = 2;
pub const PTT_TYPE_RTS: i64 = 3;
pub const PTT_TYPE_RIG_MICDATA: i64 = 5;
/// A model whose PTT type Hamlib did not give.
pub const PTT_TYPE_UNKNOWN: i64 = -1;

/// Hamlib's `ptt_type` setting value for a `ptt_type_t`.
pub fn ptt_type_name(t: i64) -> Option<&'static str> {
    Some(match t {
        0 => "None",
        1 => "RIG",
        2 => "DTR",
        3 => "RTS",
        4 => "Parallel",
        5 => "RIGMICDATA",
        6 => "CM108",
        7 => "GPIO",
        8 => "GPION",
        _ => return None,
    })
}

/// The `ptt_type_t` of a `ptt_type` setting value.
pub fn ptt_type_parse(name: &str) -> Option<i64> {
    (0..=8).find(|&t| ptt_type_name(t) == Some(name.trim()))
}

/// `rig_port_t` values a model's port type can take.
pub const PORT_NONE: i64 = 0;
pub const PORT_SERIAL: i64 = 1;
pub const PORT_NETWORK: i64 = 2;
pub const PORT_USB: i64 = 9;
pub const PORT_UDP_NETWORK: i64 = 10;

/// `RIG_PASSBAND_NORMAL`: the radio's normal filter for the mode.
pub const PASSBAND_NORMAL: i64 = 0;
/// `RIG_PASSBAND_NOCHANGE`: keep the current filter.
pub const PASSBAND_NOCHANGE: i64 = -1;

/// Hamlib's debug levels (`rig_debug_level_e`).
pub const DEBUG_NONE: i32 = 0;
pub const DEBUG_BUG: i32 = 1;
pub const DEBUG_ERR: i32 = 2;
pub const DEBUG_WARN: i32 = 3;
pub const DEBUG_VERBOSE: i32 = 4;
pub const DEBUG_TRACE: i32 = 5;

#[cfg(hamlib)]
mod ffi {
    use super::*;
    pub type RigPtr = *mut c_void;
    unsafe extern "C" {
        pub fn rig_set_debug(level: c_int);
        pub fn rig_load_all_backends() -> c_int;
        pub fn rig_list_foreach_model(cb: extern "C" fn(u32, *mut c_void) -> c_int, data: *mut c_void) -> c_int;
        pub fn rig_get_caps_cptr(model: u32, which: c_int) -> *const c_char;
        pub fn rig_get_caps_int(model: u32, which: c_int) -> u64;
        pub fn rig_init(model: u32) -> RigPtr;
        pub fn rig_token_lookup(rig: RigPtr, name: *const c_char) -> c_long;
        pub fn rig_set_conf(rig: RigPtr, token: c_long, val: *const c_char) -> c_int;
        pub fn rig_get_conf2(rig: RigPtr, token: c_long, val: *mut c_char, len: c_int) -> c_int;
        pub fn rig_open(rig: RigPtr) -> c_int;
        pub fn rig_close(rig: RigPtr) -> c_int;
        pub fn rig_cleanup(rig: RigPtr) -> c_int;
        pub fn rig_set_ptt(rig: RigPtr, vfo: u32, ptt: c_int) -> c_int;
        pub fn rig_get_ptt(rig: RigPtr, vfo: u32, ptt: *mut c_int) -> c_int;
        pub fn rig_set_freq(rig: RigPtr, vfo: u32, f: f64) -> c_int;
        pub fn rig_get_freq(rig: RigPtr, vfo: u32, f: *mut f64) -> c_int;
        pub fn rig_set_mode(rig: RigPtr, vfo: u32, mode: u64, width: c_long) -> c_int;
        pub fn rig_get_mode(rig: RigPtr, vfo: u32, mode: *mut u64, width: *mut c_long) -> c_int;
        pub fn rig_set_vfo(rig: RigPtr, vfo: u32) -> c_int;
        pub fn rig_get_vfo(rig: RigPtr, vfo: *mut u32) -> c_int;
        pub fn rig_set_split_vfo(rig: RigPtr, rx_vfo: u32, split: c_int, tx_vfo: u32) -> c_int;
        pub fn rig_get_split_vfo(rig: RigPtr, vfo: u32, split: *mut c_int, tx_vfo: *mut u32) -> c_int;
        pub fn rig_set_split_freq(rig: RigPtr, vfo: u32, f: f64) -> c_int;
        pub fn rig_get_split_freq(rig: RigPtr, vfo: u32, f: *mut f64) -> c_int;
        pub fn rig_set_split_mode(rig: RigPtr, vfo: u32, mode: u64, width: c_long) -> c_int;
        pub fn rig_get_split_mode(rig: RigPtr, vfo: u32, mode: *mut u64, width: *mut c_long) -> c_int;
        pub fn rig_get_powerstat(rig: RigPtr, status: *mut c_int) -> c_int;
        pub fn rig_set_cache_timeout_ms(rig: RigPtr, selection: c_int, ms: c_int) -> c_int;
        pub fn rig_parse_mode(s: *const c_char) -> u64;
        pub fn rig_strrmode(m: u64) -> *const c_char;
        pub fn rigerror2(code: c_int) -> *const c_char;
        pub fn rig_version() -> *const c_char;
        pub fn verityrf_hamlib_route_log();
        pub fn verityrf_hamlib_tx_range(model: u32, i: c_int, start: *mut f64, end: *mut f64, modes: *mut u64) -> c_int;
        pub fn verityrf_hamlib_has(rig: RigPtr, which: c_int) -> u64;
        pub fn verityrf_hamlib_level_gran(rig: RigPtr, level: u64, min: *mut f64, max: *mut f64, step: *mut f64) -> c_int;
        pub fn verityrf_hamlib_list(rig: RigPtr, which: c_int, out: *mut c_int, n: c_int) -> c_int;
        pub fn verityrf_hamlib_max_offset(rig: RigPtr, which: c_int) -> c_long;
        pub fn verityrf_hamlib_tuning_steps(rig: RigPtr, out: *mut c_long, n: c_int) -> c_int;
        pub fn verityrf_hamlib_vfo_list(rig: RigPtr) -> u32;
        pub fn verityrf_hamlib_get_level(rig: RigPtr, vfo: u32, level: u64, out: *mut f64) -> c_int;
        pub fn verityrf_hamlib_set_level(rig: RigPtr, vfo: u32, level: u64, v: f64) -> c_int;
        pub fn verityrf_hamlib_get_func(rig: RigPtr, vfo: u32, func: u64, on: *mut c_int) -> c_int;
        pub fn verityrf_hamlib_set_func(rig: RigPtr, vfo: u32, func: u64, on: c_int) -> c_int;
        pub fn verityrf_hamlib_get_offset(rig: RigPtr, vfo: u32, which: c_int, hz: *mut c_long) -> c_int;
        pub fn verityrf_hamlib_set_offset(rig: RigPtr, vfo: u32, which: c_int, hz: c_long) -> c_int;
        pub fn verityrf_hamlib_setting_name(which: c_int, bit: u64) -> *const c_char;
        pub fn verityrf_hamlib_agc_name(level: c_int) -> *const c_char;
        pub fn verityrf_hamlib_can(rig: RigPtr, which: c_int) -> c_int;
        pub fn verityrf_hamlib_vfo_toggle(rig: RigPtr) -> c_int;
        pub fn verityrf_hamlib_mode_list(rig: RigPtr) -> u64;
        pub fn verityrf_rigctl_init();
        pub fn verityrf_rigctl_line(rig: RigPtr, cmd: *const c_char, len: usize, vfo_mode: *mut c_int,
                                    ext_resp: *mut c_int, resp_sep: *mut c_char, out: *mut *mut c_char,
                                    out_len: *mut usize) -> c_int;
        pub fn verityrf_rigctl_free(p: *mut c_char);
    }
}

/// What a Hamlib call failed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Hamlib is not linked into this build.
    NotBuilt,
    /// A Hamlib error code (negative `RIG_E*`) and its message.
    Rig { code: i32, what: String, msg: String },
    /// Something refused before reaching Hamlib.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotBuilt => write!(f, "Hamlib rig control is not built into this program"),
            Error::Rig { what, msg, code } => write!(f, "{what}: {msg} ({code})"),
            Error::Other(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// A timeout or I/O error: the rig did not answer (as opposed to a refused command).
    pub fn is_io(&self) -> bool {
        // RIG_EIO 6, RIG_ETIMEOUT 5, RIG_EPROTO 8, RIG_ECONF 1 is not one
        matches!(self, Error::Rig { code, .. } if [-5, -6, -8].contains(code))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Whether Hamlib is linked into this build.
pub fn available() -> bool {
    cfg!(hamlib)
}

#[cfg(hamlib)]
fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().trim().to_string()
    }
}

#[cfg(hamlib)]
fn check(code: c_int, what: &str) -> Result<()> {
    if code >= 0 {
        Ok(())
    } else {
        Err(Error::Rig { code, what: what.to_string(), msg: cstr(unsafe { ffi::rigerror2(code) }) })
    }
}

#[cfg(hamlib)]
static GLOBAL: std::sync::Mutex<bool> = std::sync::Mutex::new(false);

/// Each model's PTT type as its backend declares it, read once before any rig exists. Hamlib's
/// `rig_set_conf(ptt_type)` writes the value into the model's shared caps as well as the rig's
/// own PTT port, and `rig_init` copies the caps' value into each new rig: `Rig::new` sets every
/// rig's PTT type to this declared one and `Rig::set_conf` puts the declared value back into
/// the caps, so one rig's PTT type never reaches another rig or a model query.
#[cfg(hamlib)]
static PTT_TYPES: std::sync::OnceLock<std::collections::HashMap<u32, i64>> = std::sync::OnceLock::new();

/// Hamlib's global set-up, once: every backend loaded, debug messages into `log` at `level`.
#[cfg(hamlib)]
fn global() -> std::sync::MutexGuard<'static, bool> {
    let mut g = GLOBAL.lock().unwrap_or_else(|e| e.into_inner());
    if !*g {
        unsafe {
            ffi::verityrf_hamlib_route_log();
            ffi::rig_set_debug(DEBUG_WARN);
            ffi::rig_load_all_backends();
        }
        let mut ids: Vec<u32> = Vec::new();
        unsafe { ffi::rig_list_foreach_model(each_model, &mut ids as *mut _ as *mut c_void) };
        let _ = PTT_TYPES.set(ids.into_iter().map(|id| (id, unsafe { ffi::rig_get_caps_int(id, 3) } as i64)).collect());
        *g = true;
    }
    g
}

#[cfg(hamlib)]
#[unsafe(no_mangle)]
extern "C" fn verityrf_hamlib_log(level: c_int, msg: *const c_char) {
    let s = cstr(msg);
    if s.is_empty() {
        return;
    }
    match level {
        // `Rig::new` turns Hamlib's poll thread off; it names that as an error at every open
        _ if s.contains("rig poll routine disabled") => log::debug!(target: "hamlib", "{s}"),
        DEBUG_BUG | DEBUG_ERR => log::warn!(target: "hamlib", "{s}"),
        DEBUG_WARN => log::info!(target: "hamlib", "{s}"),
        DEBUG_VERBOSE => log::debug!(target: "hamlib", "{s}"),
        _ => log::trace!(target: "hamlib", "{s}"),
    }
}

/// Hamlib's debug level (`DEBUG_*`); its messages go to the `log` crate under target `hamlib`.
pub fn set_debug(level: i32) {
    #[cfg(hamlib)]
    {
        let _g = global();
        unsafe { ffi::rig_set_debug(level) };
    }
    #[cfg(not(hamlib))]
    let _ = level;
}

/// Hamlib's version line ("Hamlib 4.7.2 2026-06-21T13:07:37Z SHA=40f6348 64-bit").
pub fn version() -> String {
    #[cfg(hamlib)]
    {
        cstr(unsafe { ffi::rig_version() })
    }
    #[cfg(not(hamlib))]
    String::new()
}

/// Hamlib's licence texts (LICENSE, then COPYING.LIB: the LGPL 2.1 of the library, then
/// COPYING: the GPL 2 of rigctld's command parser), as linked into this program; empty when
/// Hamlib is not built in.
pub fn licences() -> &'static str {
    #[cfg(hamlib)]
    {
        concat!(include_str!(concat!(env!("OUT_DIR"), "/hamlib-LICENSE")), "\n\n",
                include_str!(concat!(env!("OUT_DIR"), "/hamlib-COPYING.LIB")), "\n\n",
                include_str!(concat!(env!("OUT_DIR"), "/hamlib-COPYING")))
    }
    #[cfg(not(hamlib))]
    ""
}

/// One radio model Hamlib knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: u32,
    pub mfg: String,
    pub name: String,
    /// Stable, Beta, Alpha, Untested, Buggy.
    pub status: String,
    /// Hamlib's backend version string.
    pub version: String,
    pub port_type: i64,
    pub ptt_type: i64,
    pub targetable_vfo: i64,
}

impl Model {
    /// It has a CAT PTT command: Some(true / false), None when Hamlib does not say (then CAT
    /// is allowed and the open or a PTT test reports).
    pub fn cat_ptt(&self) -> Option<bool> {
        match self.ptt_type {
            PTT_TYPE_RIG | PTT_TYPE_RIG_MICDATA => Some(true),
            t if t < 0 => None,
            _ => Some(false),
        }
    }
}

#[cfg(hamlib)]
extern "C" fn each_model(m: u32, d: *mut c_void) -> c_int {
    unsafe { (*(d as *mut Vec<u32>)).push(m) };
    1
}

/// Every model Hamlib knows, by id.
pub fn models() -> Vec<Model> {
    #[cfg(hamlib)]
    {
        let _g = global();
        let mut ids: Vec<u32> = Vec::new();
        unsafe { ffi::rig_list_foreach_model(each_model, &mut ids as *mut _ as *mut c_void) };
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().filter_map(model_unlocked).collect()
    }
    #[cfg(not(hamlib))]
    Vec::new()
}

#[cfg(hamlib)]
fn model_unlocked(id: u32) -> Option<Model> {
    unsafe {
        let name = cstr(ffi::rig_get_caps_cptr(id, 2));
        if name.is_empty() {
            return None;
        }
        Some(Model {
            id,
            version: cstr(ffi::rig_get_caps_cptr(id, 0)),
            mfg: cstr(ffi::rig_get_caps_cptr(id, 1)),
            name,
            status: cstr(ffi::rig_get_caps_cptr(id, 3)),
            targetable_vfo: ffi::rig_get_caps_int(id, 0) as i64,
            port_type: ffi::rig_get_caps_int(id, 2) as i64,
            ptt_type: PTT_TYPES.get().and_then(|t| t.get(&id).copied())
                .unwrap_or_else(|| ffi::rig_get_caps_int(id, 3) as i64),
        })
    }
}

/// The model's declared PTT type as a `ptt_type` setting value.
#[cfg(hamlib)]
fn declared_ptt_name(model: u32) -> Option<&'static str> {
    PTT_TYPES.get().and_then(|t| t.get(&model).copied()).and_then(ptt_type_name)
}

/// Write the model's declared PTT type back into its shared caps, through a rig set up for
/// that alone (`rig_set_conf(ptt_type)` writes the caps). Called with the global lock held.
#[cfg(hamlib)]
fn restore_caps_ptt(model: u32, declared: &str) {
    unsafe {
        let ptr = ffi::rig_init(model);
        if ptr.is_null() {
            return;
        }
        let t = ffi::rig_token_lookup(ptr, c"ptt_type".as_ptr());
        let v = CString::new(declared).unwrap_or_default();
        if t != 0 {
            ffi::rig_set_conf(ptr, t, v.as_ptr());
        }
        ffi::rig_cleanup(ptr);
    }
}

/// One model by id.
pub fn model(id: u32) -> Option<Model> {
    #[cfg(hamlib)]
    {
        let _g = global();
        model_unlocked(id)
    }
    #[cfg(not(hamlib))]
    {
        let _ = id;
        None
    }
}

/// A transmit range of a model: its frequencies, Hz, and Hamlib's mode bits.
#[derive(Debug, Clone, PartialEq)]
pub struct TxRange {
    pub start_hz: f64,
    pub end_hz: f64,
    pub modes: u64,
}

/// The transmit ranges of `model` (its caps' lists 1 and 2); empty for an unknown model.
pub fn tx_ranges(model: u32) -> Vec<TxRange> {
    #[cfg(hamlib)]
    {
        let _g = global();
        let mut out = Vec::new();
        for i in 0..256 {
            let (mut s, mut e, mut m) = (0.0, 0.0, 0u64);
            if unsafe { ffi::verityrf_hamlib_tx_range(model, i, &mut s, &mut e, &mut m) } == 0 {
                break;
            }
            out.push(TxRange { start_hz: s, end_hz: e, modes: m });
        }
        out
    }
    #[cfg(not(hamlib))]
    {
        let _ = model;
        Vec::new()
    }
}

/// Hamlib's mode number for a name ("PKTUSB"); 0 for an unknown name.
pub fn parse_mode(name: &str) -> u64 {
    #[cfg(hamlib)]
    {
        let Ok(c) = CString::new(name) else { return 0 };
        unsafe { ffi::rig_parse_mode(c.as_ptr()) }
    }
    #[cfg(not(hamlib))]
    {
        let _ = name;
        0
    }
}

/// Hamlib's name of a mode number ("PKTUSB"); the data modes by their PKT names (Hamlib's
/// first names for PKTFM and PKTAM are "FM-D" and "AM-D").
pub fn mode_name(mode: u64) -> String {
    #[cfg(hamlib)]
    {
        let n = cstr(unsafe { ffi::rig_strrmode(mode) });
        match n.as_str() {
            "FM-D" => "PKTFM".into(),
            "AM-D" => "PKTAM".into(),
            "USB-D" => "PKTUSB".into(),
            "LSB-D" => "PKTLSB".into(),
            _ => n,
        }
    }
    #[cfg(not(hamlib))]
    {
        let _ = mode;
        String::new()
    }
}

/// An initialised (and, after `open`, connected) rig.
pub struct Rig {
    #[cfg(hamlib)]
    ptr: *mut c_void,
    #[cfg(hamlib)]
    opened: bool,
    model: u32,
    /// Hz added to every frequency set and taken off every frequency read through
    /// `set_freq` / `get_freq` / `set_split_freq` / `get_split_freq` (not `rigctl_line`).
    freq_offset: f64,
}

// The handle is used by one thread at a time (`&mut self` everywhere); it may move between them.
unsafe impl Send for Rig {}

impl Rig {
    /// `rig_init(model)`: the rig is set up but not opened; configure it with `set_conf`.
    pub fn new(model: u32) -> Result<Rig> {
        #[cfg(hamlib)]
        {
            let _g = global();
            let ptr = unsafe { ffi::rig_init(model) };
            if ptr.is_null() {
                return Err(Error::Other(format!("Hamlib has no rig model {model}")));
            }
            let rig = Rig { ptr, opened: false, model, freq_offset: 0.0 };
            // the rig's PTT port gets the model's declared type, whatever the caps hold now
            if let Some(name) = declared_ptt_name(model) {
                rig.set_conf_raw("ptt_type", name)?;
            }
            // no poll thread of Hamlib's own: `rig_open` starts one while `poll_interval` is
            // set, and that thread sets the frontend cache timeout to the interval (1 s by
            // default), and a read within that time of a set returns the value asked for, not
            // the radio's
            rig.set_conf_raw("poll_interval", "0")?;
            Ok(rig)
        }
        #[cfg(not(hamlib))]
        {
            let _ = model;
            Err(Error::NotBuilt)
        }
    }

    pub fn model(&self) -> u32 {
        self.model
    }

    /// The frequency offset, Hz: the radio is set to the frequency asked plus this, and a
    /// frequency read is the radio's minus this.
    pub fn set_freq_offset(&mut self, hz: f64) {
        self.freq_offset = hz;
    }

    pub fn freq_offset(&self) -> f64 {
        self.freq_offset
    }

    #[cfg(hamlib)]
    fn token(&self, name: &str) -> Result<c_long> {
        let c = CString::new(name).map_err(|_| Error::Other(format!("bad setting name {name:?}")))?;
        let t = unsafe { ffi::rig_token_lookup(self.ptr, c.as_ptr()) };
        if t == 0 {
            return Err(Error::Other(format!("Hamlib has no setting {name:?} for this rig")));
        }
        Ok(t)
    }

    #[cfg(hamlib)]
    fn set_conf_raw(&self, name: &str, value: &str) -> Result<()> {
        let t = self.token(name)?;
        let v = CString::new(value).map_err(|_| Error::Other(format!("bad value {value:?}")))?;
        check(unsafe { ffi::rig_set_conf(self.ptr, t, v.as_ptr()) }, &format!("set {name}={value}"))
    }

    /// Set a configuration token by name ("rig_pathname", "serial_speed", "civaddr", ...).
    /// `ptt_type` applies to this rig only: the model's shared caps keep their declared value.
    pub fn set_conf(&mut self, name: &str, value: &str) -> Result<()> {
        #[cfg(hamlib)]
        {
            if name != "ptt_type" {
                return self.set_conf_raw(name, value);
            }
            let _g = global();
            let r = self.set_conf_raw(name, value);
            if let Some(d) = declared_ptt_name(self.model) {
                restore_caps_ptt(self.model, d);
            }
            r
        }
        #[cfg(not(hamlib))]
        {
            let _ = (name, value);
            Err(Error::NotBuilt)
        }
    }

    /// The PTT type this rig keys by (`PTT_TYPE_*`), from its own PTT port.
    pub fn ptt_type(&mut self) -> Result<i64> {
        let v = self.get_conf("ptt_type")?;
        ptt_type_parse(&v).ok_or_else(|| Error::Other(format!("unknown ptt_type {v:?}")))
    }

    /// A configuration token's value by name.
    pub fn get_conf(&mut self, name: &str) -> Result<String> {
        #[cfg(hamlib)]
        {
            let t = self.token(name)?;
            let mut buf = [0 as c_char; 256];
            check(unsafe { ffi::rig_get_conf2(self.ptr, t, buf.as_mut_ptr(), buf.len() as c_int) },
                  &format!("get {name}"))?;
            Ok(cstr(buf.as_ptr()))
        }
        #[cfg(not(hamlib))]
        {
            let _ = name;
            Err(Error::NotBuilt)
        }
    }

    /// Whether the rig has a configuration token of this name.
    pub fn has_conf(&self, name: &str) -> bool {
        #[cfg(hamlib)]
        {
            self.token(name).is_ok()
        }
        #[cfg(not(hamlib))]
        {
            let _ = name;
            false
        }
    }

    pub fn open(&mut self) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_open(self.ptr) }, "open")?;
            self.opened = true;
            Ok(())
        }
        #[cfg(not(hamlib))]
        Err(Error::NotBuilt)
    }

    pub fn is_open(&self) -> bool {
        #[cfg(hamlib)]
        {
            self.opened
        }
        #[cfg(not(hamlib))]
        false
    }

    pub fn close(&mut self) -> Result<()> {
        #[cfg(hamlib)]
        {
            if self.opened {
                self.opened = false;
                check(unsafe { ffi::rig_close(self.ptr) }, "close")?;
            }
            Ok(())
        }
        #[cfg(not(hamlib))]
        Ok(())
    }

    pub fn set_ptt(&mut self, vfo: Vfo, ptt: i32) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_set_ptt(self.ptr, vfo, ptt) }, "set PTT")
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, ptt);
            Err(Error::NotBuilt)
        }
    }

    pub fn get_ptt(&mut self, vfo: Vfo) -> Result<i32> {
        #[cfg(hamlib)]
        {
            let mut p: c_int = 0;
            check(unsafe { ffi::rig_get_ptt(self.ptr, vfo, &mut p) }, "get PTT")?;
            Ok(p)
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    pub fn set_freq(&mut self, vfo: Vfo, hz: f64) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_set_freq(self.ptr, vfo, hz + self.freq_offset) }, "set frequency")
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, hz);
            Err(Error::NotBuilt)
        }
    }

    pub fn get_freq(&mut self, vfo: Vfo) -> Result<f64> {
        #[cfg(hamlib)]
        {
            let mut f = 0.0;
            check(unsafe { ffi::rig_get_freq(self.ptr, vfo, &mut f) }, "get frequency")?;
            Ok(f - self.freq_offset)
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    /// Set the mode by Hamlib name ("PKTUSB") and passband (Hz, or `PASSBAND_*`).
    pub fn set_mode(&mut self, vfo: Vfo, mode: &str, width: i64) -> Result<()> {
        #[cfg(hamlib)]
        {
            let m = parse_mode(mode);
            if m == 0 {
                return Err(Error::Other(format!("Hamlib has no mode {mode:?}")));
            }
            check(unsafe { ffi::rig_set_mode(self.ptr, vfo, m, width as c_long) }, &format!("set mode {mode}"))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, mode, width);
            Err(Error::NotBuilt)
        }
    }

    /// The mode's Hamlib name and passband, Hz.
    pub fn get_mode(&mut self, vfo: Vfo) -> Result<(String, i64)> {
        #[cfg(hamlib)]
        {
            let (mut m, mut w) = (0u64, 0 as c_long);
            check(unsafe { ffi::rig_get_mode(self.ptr, vfo, &mut m, &mut w) }, "get mode")?;
            Ok((mode_name(m), w as i64))
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    pub fn set_vfo(&mut self, vfo: Vfo) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_set_vfo(self.ptr, vfo) }, "set VFO")
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    pub fn get_vfo(&mut self) -> Result<Vfo> {
        #[cfg(hamlib)]
        {
            let mut v = 0u32;
            check(unsafe { ffi::rig_get_vfo(self.ptr, &mut v) }, "get VFO")?;
            Ok(v)
        }
        #[cfg(not(hamlib))]
        Err(Error::NotBuilt)
    }

    /// Split on or off, receiving on `rx_vfo` and transmitting on `tx_vfo`.
    pub fn set_split_vfo(&mut self, rx_vfo: Vfo, on: bool, tx_vfo: Vfo) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_set_split_vfo(self.ptr, rx_vfo, on as c_int, tx_vfo) }, "set split")
        }
        #[cfg(not(hamlib))]
        {
            let _ = (rx_vfo, on, tx_vfo);
            Err(Error::NotBuilt)
        }
    }

    /// Whether split is on, and the transmit VFO.
    pub fn get_split_vfo(&mut self, vfo: Vfo) -> Result<(bool, Vfo)> {
        #[cfg(hamlib)]
        {
            let (mut s, mut tx) = (0 as c_int, 0u32);
            check(unsafe { ffi::rig_get_split_vfo(self.ptr, vfo, &mut s, &mut tx) }, "get split")?;
            Ok((s != 0, tx))
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    pub fn set_split_freq(&mut self, vfo: Vfo, hz: f64) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::rig_set_split_freq(self.ptr, vfo, hz + self.freq_offset) }, "set split frequency")
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, hz);
            Err(Error::NotBuilt)
        }
    }

    pub fn get_split_freq(&mut self, vfo: Vfo) -> Result<f64> {
        #[cfg(hamlib)]
        {
            let mut f = 0.0;
            check(unsafe { ffi::rig_get_split_freq(self.ptr, vfo, &mut f) }, "get split frequency")?;
            Ok(f - self.freq_offset)
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    pub fn set_split_mode(&mut self, vfo: Vfo, mode: &str, width: i64) -> Result<()> {
        #[cfg(hamlib)]
        {
            let m = parse_mode(mode);
            if m == 0 {
                return Err(Error::Other(format!("Hamlib has no mode {mode:?}")));
            }
            check(unsafe { ffi::rig_set_split_mode(self.ptr, vfo, m, width as c_long) },
                  &format!("set split mode {mode}"))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, mode, width);
            Err(Error::NotBuilt)
        }
    }

    pub fn get_split_mode(&mut self, vfo: Vfo) -> Result<(String, i64)> {
        #[cfg(hamlib)]
        {
            let (mut m, mut w) = (0u64, 0 as c_long);
            check(unsafe { ffi::rig_get_split_mode(self.ptr, vfo, &mut m, &mut w) }, "get split mode")?;
            Ok((mode_name(m), w as i64))
        }
        #[cfg(not(hamlib))]
        {
            let _ = vfo;
            Err(Error::NotBuilt)
        }
    }

    /// The power state (`RIG_POWER_*`: 0 off, 1 on, 2 standby, 4 operate, 8 unknown).
    pub fn get_powerstat(&mut self) -> Result<i32> {
        #[cfg(hamlib)]
        {
            let mut s: c_int = 0;
            check(unsafe { ffi::rig_get_powerstat(self.ptr, &mut s) }, "get power state")?;
            Ok(s)
        }
        #[cfg(not(hamlib))]
        Err(Error::NotBuilt)
    }

    /// How long Hamlib answers reads from its own cache, ms (0: always ask the rig).
    pub fn set_cache_timeout_ms(&mut self, ms: i32) -> Result<()> {
        #[cfg(hamlib)]
        {
            // HAMLIB_CACHE_ALL = 0
            check(unsafe { ffi::rig_set_cache_timeout_ms(self.ptr, 0, ms) }, "set cache timeout")
        }
        #[cfg(not(hamlib))]
        {
            let _ = ms;
            Err(Error::NotBuilt)
        }
    }
}

/// What rigctld keeps for each client connection: the VFO mode (`\set_vfo_opt`, every
/// command then takes a VFO), and the extended answer and its separator asked for by the
/// command's prefix (`+`, or another punctuation character).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RigctlState {
    pub vfo_mode: i32,
    pub ext_resp: i32,
    pub resp_sep: u8,
}

impl Default for RigctlState {
    fn default() -> RigctlState {
        RigctlState { vfo_mode: 0, ext_resp: 0, resp_sep: b'\n' }
    }
}

/// rigctld's answer code to a command that failed with Hamlib's I/O error (rigctld itself
/// closes the connection's rig then and writes no code).
const RIG_EIO: c_int = -6;
/// rigctl_parse's return when it could not read the command's arguments.
#[cfg(hamlib)]
const RIGCTL_PARSE_ERROR: c_int = 2;

/// rigctl_parse keeps state in statics: one call at a time in the process.
#[cfg(hamlib)]
static RIGCTL: std::sync::Mutex<bool> = std::sync::Mutex::new(false);

impl Rig {
    /// One rigctld command (`f`, `+\get_level RFPOWER`, `L AF 0.5`: a command, its prefix and
    /// its arguments, as rigctld reads it from a client) run by Hamlib's rigctld parser on this
    /// open rig, with the session's parser state `st`: the bytes rigctld writes back. A command
    /// whose arguments are missing answers `RPRT -1`, an I/O error `RPRT -6` (where rigctld
    /// writes no code and reopens the rig).
    pub fn rigctl_line(&mut self, line: &str, st: &mut RigctlState) -> Result<Vec<u8>> {
        #[cfg(hamlib)]
        {
            if !self.opened {
                return Err(Error::Other("the rig is not open".into()));
            }
            if line.is_empty() {
                return Err(Error::Other("no command".into()));
            }
            let mut init = RIGCTL.lock().unwrap_or_else(|e| e.into_inner());
            if !*init {
                unsafe { ffi::verityrf_rigctl_init() };
                *init = true;
            }
            let (mut vfo_mode, mut ext, mut sep) = (st.vfo_mode as c_int, st.ext_resp as c_int, st.resp_sep as c_char);
            let mut out: *mut c_char = std::ptr::null_mut();
            let mut n: usize = 0;
            let r = unsafe {
                ffi::verityrf_rigctl_line(self.ptr, line.as_ptr() as *const c_char, line.len(), &mut vfo_mode, &mut ext,
                                          &mut sep, &mut out, &mut n)
            };
            drop(init);
            let mut bytes = if out.is_null() {
                Vec::new()
            } else {
                let v = unsafe { std::slice::from_raw_parts(out as *const u8, n) }.to_vec();
                unsafe { ffi::verityrf_rigctl_free(out) };
                v
            };
            if out.is_null() && r == -7 {
                return Err(Error::Other("no memory stream for rigctld's parser".into()));
            }
            if r == RIG_EIO || r == RIGCTL_PARSE_ERROR {
                bytes.extend_from_slice(format!("RPRT {}\n", if r == RIG_EIO { RIG_EIO } else { -1 }).as_bytes());
                ext = 0;
                sep = b'\n' as c_char;
            }
            *st = RigctlState { vfo_mode, ext_resp: ext, resp_sep: sep as u8 };
            Ok(bytes)
        }
        #[cfg(not(hamlib))]
        {
            let _ = (line, st, RIG_EIO);
            Err(Error::NotBuilt)
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        #[cfg(hamlib)]
        unsafe {
            if self.opened {
                ffi::rig_close(self.ptr);
            }
            let _g = global();
            ffi::rig_cleanup(self.ptr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_and_dummy_rig() {
        if !available() {
            return;
        }
        assert!(version().starts_with("Hamlib 4.7.2"), "{}", version());
        let all = models();
        assert!(all.len() > 200, "{}", all.len());
        let ic = all.iter().find(|m| m.id == 3081).unwrap();
        assert_eq!((ic.mfg.as_str(), ic.name.as_str()), ("Icom", "IC-9700"));
        assert_eq!(ic.ptt_type, PTT_TYPE_RIG);
        // a rig set up with ptt_type RTS / None keeps it; the model, Hamlib's caps and every
        // other rig of the model keep the declared CAT PTT
        for v in ["RTS", "None", "DTR"] {
            let mut r = Rig::new(1023).unwrap();
            r.set_conf("ptt_type", v).unwrap();
            assert_eq!(r.ptt_type().unwrap(), ptt_type_parse(v).unwrap());
            assert_eq!(unsafe { ffi::rig_get_caps_int(1023, 3) } as i64, PTT_TYPE_RIG, "caps after ptt_type {v}");
            let mut other = Rig::new(1023).unwrap();
            assert_eq!(other.ptt_type().unwrap(), PTT_TYPE_RIG, "a new rig after ptt_type {v}");
            assert_eq!(r.ptt_type().unwrap(), ptt_type_parse(v).unwrap());
            drop(r);
            drop(other);
            assert_eq!(model(1023).unwrap().ptt_type, PTT_TYPE_RIG, "after ptt_type {v}");
            assert_eq!(model(1023).unwrap().cat_ptt(), Some(true));
        }
        for t in 0..=8 {
            assert_eq!(ptt_type_parse(ptt_type_name(t).unwrap()), Some(t));
        }
        assert_eq!(Model { ptt_type: PTT_TYPE_UNKNOWN, ..model(1).unwrap() }.cat_ptt(), None);
        assert_eq!(Model { ptt_type: PTT_TYPE_NONE, ..model(1).unwrap() }.cat_ptt(), Some(false));
        let ft = model(1023).unwrap();
        assert_eq!(ft.name, "FT-897");
        assert_eq!(ft.port_type, PORT_SERIAL);
        assert_eq!(mode_name(parse_mode("PKTUSB")), "PKTUSB");
        assert_eq!(mode_name(parse_mode("PKTFM")), "PKTFM");
        assert_eq!(parse_mode("NOSUCHMODE"), 0);

        // the dummy rig (model 1) works with no hardware
        let mut r = Rig::new(1).unwrap();
        assert!(r.set_conf("no_such_token", "1").is_err());
        r.open().unwrap();
        r.set_freq(VFO_CURR, 14_105_000.0).unwrap();
        assert_eq!(r.get_freq(VFO_CURR).unwrap(), 14_105_000.0);
        // an offset: the radio is set to the frequency asked plus it, reads come back without it
        r.set_freq_offset(-66.0);
        r.set_freq(VFO_CURR, 7_105_000.0).unwrap();
        assert_eq!(r.get_freq(VFO_CURR).unwrap(), 7_105_000.0);
        r.set_freq_offset(0.0);
        assert_eq!(r.get_freq(VFO_CURR).unwrap(), 7_104_934.0, "the radio's own frequency");
        r.set_freq(VFO_CURR, 14_105_000.0).unwrap();
        r.set_mode(VFO_CURR, "PKTUSB", PASSBAND_NORMAL).unwrap();
        assert_eq!(r.get_mode(VFO_CURR).unwrap().0, "PKTUSB");
        r.set_ptt(VFO_CURR, PTT_ON).unwrap();
        assert_eq!(r.get_ptt(VFO_CURR).unwrap(), PTT_ON);
        r.set_ptt(VFO_CURR, PTT_OFF).unwrap();
        assert!(r.set_mode(VFO_CURR, "NOSUCHMODE", 0).is_err());
        r.close().unwrap();
    }

    #[test]
    fn rigctld_parser_on_the_dummy_rig() {
        if !available() {
            return;
        }
        let mut r = Rig::new(1).unwrap();
        let mut st = RigctlState::default();
        assert!(r.rigctl_line("f", &mut st).is_err(), "not open");
        r.open().unwrap();
        let mut run = |l: &str, st: &mut RigctlState| String::from_utf8(r.rigctl_line(l, st).unwrap()).unwrap();
        assert_eq!(run("F 14105000", &mut st), "RPRT 0\n");
        assert_eq!(run("f", &mut st), "14105000\n");
        assert_eq!(run("\\get_freq", &mut st), "14105000\n");
        assert_eq!(run("+f", &mut st), "get_freq:\nFrequency: 14105000\nRPRT 0\n");
        assert_eq!(st, RigctlState::default(), "the extended answer is for one command");
        assert_eq!(run(";f", &mut st), "get_freq:;Frequency: 14105000;RPRT 0\n");
        assert_eq!(run("+F 7074000", &mut st), "set_freq: 7074000\nRPRT 0\n");
        assert_eq!(st, RigctlState::default());
        // levels and functions
        assert_eq!(run("L RFPOWER 0.5", &mut st), "RPRT 0\n");
        let p: f64 = run("l RFPOWER", &mut st).trim().parse().unwrap();
        assert!((p - 0.5).abs() < 0.01, "{p}");
        let p: f64 = run("\\get_level RFPOWER", &mut st).trim().parse().unwrap();
        assert!((p - 0.5).abs() < 0.01, "{p}");
        assert_eq!(run("U NB 1", &mut st), "RPRT 0\n");
        assert_eq!(run("u NB", &mut st), "1\n");
        assert_eq!(run("+u NB", &mut st), "get_func: NB\n1\nRPRT 0\n");
        // a missing argument, an unknown level
        assert_eq!(run("F", &mut st), "RPRT -1\n");
        assert!(run("l NOSUCHLEVEL", &mut st).starts_with("RPRT -"));
        // Hamlib's capabilities and state of the model
        let caps = run("\\dump_caps", &mut st);
        assert!(caps.contains("Model name:") && caps.contains("Dummy") && caps.ends_with("RPRT 0\n"), "{caps}");
        assert_eq!(run("\\chk_vfo", &mut st), "0\n");
        let ds = run("\\dump_state", &mut st);
        assert!(ds.starts_with("1\n1\n0\n") && ds.contains("\ndone\n"), "{ds}");
        r.close().unwrap();
    }

    #[test]
    fn serial_defaults_by_token() {
        if !available() {
            return;
        }
        let mut r = Rig::new(1023).unwrap();
        assert_eq!(r.get_conf("stop_bits").unwrap(), "2");
        assert_eq!(r.get_conf("data_bits").unwrap(), "8");
        let mut ic = Rig::new(3081).unwrap();
        assert!(ic.has_conf("civaddr"));
        assert!(!r.has_conf("civaddr"));
        let addr = ic.get_conf("civaddr").unwrap();
        assert!(!addr.is_empty(), "{addr}");
    }

    #[test]
    fn the_dummy_rigs_controls() {
        if !available() {
            return;
        }
        let mut r = Rig::new(1).unwrap();
        r.open().unwrap();
        const AF: u64 = 1 << 3;
        const PREAMP: u64 = 1 << 0;
        const STRENGTH: u64 = 1 << 30;
        const NB: u64 = 1 << 1;
        assert_eq!(setting_name(false, AF), "AF");
        assert_eq!(setting_name(true, NB), "NB");
        assert!(r.has(Has::GetLevel) & AF != 0 && r.has(Has::SetLevel) & AF != 0);
        assert!(r.has(Has::GetLevel) & STRENGTH != 0 && r.has(Has::SetLevel) & STRENGTH == 0);
        assert!(r.has(Has::SetFunc) & NB != 0);
        let g = r.level_gran(AF).unwrap();
        assert!(g.float, "{g:?}");
        assert!(!r.level_gran(PREAMP).unwrap().float);
        assert!(!r.list(List::Preamp).is_empty() && !r.list(List::Attenuator).is_empty());
        r.set_level(VFO_CURR, AF, 0.25).unwrap();
        assert!((r.get_level(VFO_CURR, AF).unwrap() - 0.25).abs() < 1e-6);
        let p = r.list(List::Preamp)[0] as f64;
        r.set_level(VFO_CURR, PREAMP, p).unwrap();
        assert_eq!(r.get_level(VFO_CURR, PREAMP).unwrap(), p);
        r.get_level(VFO_CURR, STRENGTH).unwrap();
        r.set_func(VFO_CURR, NB, true).unwrap();
        assert!(r.get_func(VFO_CURR, NB).unwrap());
        assert!(r.max_offset(Offset::Rit) > 0);
        r.set_offset(VFO_CURR, Offset::Rit, 120).unwrap();
        assert_eq!(r.get_offset(VFO_CURR, Offset::Rit).unwrap(), 120);
        assert!(!r.tuning_steps().is_empty());
        assert!(r.vfo_list() & VFO_A != 0);
        println!("agc {:?} {:?}", r.list(List::Agc), r.list(List::Agc).iter().map(|&a| agc_name(a)).collect::<Vec<_>>());
    }
}

/// Which of an open rig's masks [`Rig::has`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    GetLevel = 0,
    SetLevel = 1,
    GetFunc = 2,
    SetFunc = 3,
}

/// A list of an open rig's choices ([`Rig::list`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// Preamp steps, dB.
    Preamp = 0,
    /// Attenuator steps, dB.
    Attenuator = 1,
    /// AGC settings (Hamlib's `agc_level_e` numbers; [`agc_name`]).
    Agc = 2,
}

/// An offset [`Rig::get_offset`] reads and [`Rig::set_offset`] sets, Hz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offset {
    Rit = 0,
    Xit = 1,
    /// The tuning step.
    Step = 2,
}

/// A call a rig's backend may lack ([`Rig::can`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    SetVfo = 0,
    GetVfo = 1,
    SetRit = 2,
    GetRit = 3,
    SetXit = 4,
    GetXit = 5,
    SetStep = 6,
    GetStep = 7,
    /// The VFO toggle (A/B).
    VfoToggle = 8,
    GetPtt = 9,
}

/// A level's range: float (a fraction, a ratio or watts) or int (dB, a setting), and its step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gran {
    pub float: bool,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

/// A level's (`func`: false) or function's name for its bit ("AF", "NB"; "" for none).
pub fn setting_name(func: bool, bit: u64) -> String {
    #[cfg(hamlib)]
    {
        cstr(unsafe { ffi::verityrf_hamlib_setting_name(func as c_int, bit) })
    }
    #[cfg(not(hamlib))]
    {
        let _ = (func, bit);
        String::new()
    }
}

/// An AGC setting's name ("FAST").
pub fn agc_name(level: i32) -> String {
    #[cfg(hamlib)]
    {
        cstr(unsafe { ffi::verityrf_hamlib_agc_name(level) })
    }
    #[cfg(not(hamlib))]
    {
        let _ = level;
        String::new()
    }
}

// `c_long` is 32 bits on Windows: the conversions to i64 are needed there
#[allow(clippy::useless_conversion)]
impl Rig {
    /// One of the rig's capability masks (for NET rigctl: what rigctld reported at open).
    pub fn has(&self, which: Has) -> u64 {
        #[cfg(hamlib)]
        {
            unsafe { ffi::verityrf_hamlib_has(self.ptr, which as c_int) }
        }
        #[cfg(not(hamlib))]
        {
            let _ = which;
            0
        }
    }

    /// Whether the rig's backend has call `c`.
    pub fn can(&self, c: Can) -> bool {
        #[cfg(hamlib)]
        {
            unsafe { ffi::verityrf_hamlib_can(self.ptr, c as c_int) != 0 }
        }
        #[cfg(not(hamlib))]
        {
            let _ = c;
            false
        }
    }

    /// Toggle between VFO A and B ([`Can::VfoToggle`]).
    pub fn vfo_toggle(&mut self) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::verityrf_hamlib_vfo_toggle(self.ptr) }, "VFO A/B")
        }
        #[cfg(not(hamlib))]
        Err(Error::NotBuilt)
    }

    /// Level `bit`'s range and step (None: not a level).
    pub fn level_gran(&self, bit: u64) -> Option<Gran> {
        #[cfg(hamlib)]
        {
            let (mut min, mut max, mut step) = (0.0, 0.0, 0.0);
            match unsafe { ffi::verityrf_hamlib_level_gran(self.ptr, bit, &mut min, &mut max, &mut step) } {
                r if r < 0 => None,
                r => Some(Gran { float: r == 1, min, max, step }),
            }
        }
        #[cfg(not(hamlib))]
        {
            let _ = bit;
            None
        }
    }

    pub fn list(&self, which: List) -> Vec<i32> {
        #[cfg(hamlib)]
        {
            let mut out = [0 as c_int; 16];
            let n = unsafe { ffi::verityrf_hamlib_list(self.ptr, which as c_int, out.as_mut_ptr(), out.len() as c_int) };
            out[..n.max(0) as usize].to_vec()
        }
        #[cfg(not(hamlib))]
        {
            let _ = which;
            Vec::new()
        }
    }

    /// The largest RIT or XIT, Hz (0: none; `Offset::Step`: 0).
    pub fn max_offset(&self, which: Offset) -> i64 {
        #[cfg(hamlib)]
        {
            if which == Offset::Step {
                return 0;
            }
            i64::from(unsafe { ffi::verityrf_hamlib_max_offset(self.ptr, which as c_int) })
        }
        #[cfg(not(hamlib))]
        {
            let _ = which;
            0
        }
    }

    /// The largest IF shift, Hz (0: none).
    pub fn max_ifshift(&self) -> i64 {
        #[cfg(hamlib)]
        {
            i64::from(unsafe { ffi::verityrf_hamlib_max_offset(self.ptr, 2) })
        }
        #[cfg(not(hamlib))]
        0
    }

    /// The tuning steps the rig offers, Hz, smallest first, each once.
    pub fn tuning_steps(&self) -> Vec<i64> {
        #[cfg(hamlib)]
        {
            let mut out = [0 as c_long; 32];
            let n = unsafe { ffi::verityrf_hamlib_tuning_steps(self.ptr, out.as_mut_ptr(), out.len() as c_int) };
            let mut v: Vec<i64> = out[..n.max(0) as usize].iter().map(|&x| i64::from(x)).filter(|&x| x > 0).collect();
            v.sort_unstable();
            v.dedup();
            v
        }
        #[cfg(not(hamlib))]
        Vec::new()
    }

    /// The rig's modes (a mask of Hamlib's mode bits; [`mode_name`]).
    pub fn mode_list(&self) -> u64 {
        #[cfg(hamlib)]
        {
            unsafe { ffi::verityrf_hamlib_mode_list(self.ptr) }
        }
        #[cfg(not(hamlib))]
        0
    }

    /// The rig's VFOs (a mask of `VFO_*`).
    pub fn vfo_list(&self) -> Vfo {
        #[cfg(hamlib)]
        {
            unsafe { ffi::verityrf_hamlib_vfo_list(self.ptr) }
        }
        #[cfg(not(hamlib))]
        0
    }

    pub fn get_level(&mut self, vfo: Vfo, bit: u64) -> Result<f64> {
        #[cfg(hamlib)]
        {
            let mut v = 0.0;
            check(unsafe { ffi::verityrf_hamlib_get_level(self.ptr, vfo, bit, &mut v) },
                  &format!("get level {}", setting_name(false, bit)))?;
            Ok(v)
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, bit);
            Err(Error::NotBuilt)
        }
    }

    pub fn set_level(&mut self, vfo: Vfo, bit: u64, v: f64) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::verityrf_hamlib_set_level(self.ptr, vfo, bit, v) },
                  &format!("set level {}", setting_name(false, bit)))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, bit, v);
            Err(Error::NotBuilt)
        }
    }

    pub fn get_func(&mut self, vfo: Vfo, bit: u64) -> Result<bool> {
        #[cfg(hamlib)]
        {
            let mut on: c_int = 0;
            check(unsafe { ffi::verityrf_hamlib_get_func(self.ptr, vfo, bit, &mut on) },
                  &format!("get function {}", setting_name(true, bit)))?;
            Ok(on != 0)
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, bit);
            Err(Error::NotBuilt)
        }
    }

    pub fn set_func(&mut self, vfo: Vfo, bit: u64, on: bool) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::verityrf_hamlib_set_func(self.ptr, vfo, bit, on as c_int) },
                  &format!("set function {}", setting_name(true, bit)))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, bit, on);
            Err(Error::NotBuilt)
        }
    }

    /// RIT, XIT or the tuning step, Hz.
    pub fn get_offset(&mut self, vfo: Vfo, which: Offset) -> Result<i64> {
        #[cfg(hamlib)]
        {
            let mut hz: c_long = 0;
            check(unsafe { ffi::verityrf_hamlib_get_offset(self.ptr, vfo, which as c_int, &mut hz) },
                  &format!("get {which:?}"))?;
            Ok(i64::from(hz))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, which);
            Err(Error::NotBuilt)
        }
    }

    pub fn set_offset(&mut self, vfo: Vfo, which: Offset, hz: i64) -> Result<()> {
        #[cfg(hamlib)]
        {
            check(unsafe { ffi::verityrf_hamlib_set_offset(self.ptr, vfo, which as c_int, hz as c_long) },
                  &format!("set {which:?}"))
        }
        #[cfg(not(hamlib))]
        {
            let _ = (vfo, which, hz);
            Err(Error::NotBuilt)
        }
    }
}
