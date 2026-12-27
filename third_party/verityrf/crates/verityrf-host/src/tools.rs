//! Settings support, for the apps and the status port's `/api` endpoints: the config file (as
//! TOML text or as the parsed structure), audio device, serial port, USB and HID device lists,
//! PTT tests (rigctld, serial RTS/DTR, CM108 GPIO), the (tr)uSDX's tests (a CAT query, a key
//! test) and the PulseAudio source volume.

use std::time::{Duration, Instant};

use serde::Serialize;
use verityrf_audio::ptt::{Ptt, Rigctld, SerialLine, SerialPtt};
use crate::config::Config;

/// The app's own config directory (mobile: set at start; the default config file lives there).
static APP_CONFIG_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Set the app's config directory (mobile, at start).
pub fn set_app_config_dir(dir: Option<std::path::PathBuf>) {
    if let Some(d) = dir {
        let _ = APP_CONFIG_DIR.set(d);
    }
}

/// The default config file: `verityrf.toml` in the app's config directory when one is set
/// (mobile), else `Config::default_path` (the one the engine reads when it is given none).
pub fn default_config_path() -> String {
    if let Some(d) = APP_CONFIG_DIR.get() {
        return d.join("verityrf.toml").display().to_string();
    }
    Config::default_path().map(|p| p.display().to_string()).unwrap_or_default()
}

/// The config at `path` (a missing file: the defaults) as TOML text.
pub fn load_text(path: &str) -> Result<String, String> {
    if path.trim().is_empty() {
        return Ok(Config::default().to_toml());
    }
    match std::fs::read_to_string(path.trim()) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default().to_toml()),
        Err(e) => Err(format!("{path}: {e}")),
    }
}

/// The config at `path` (a missing file: the defaults), whether the file exists, and what
/// reading it found: a key this version does not know is ignored, a known key whose value
/// has the wrong type or fails the check is at its default (as the engine runs it).
pub fn load(path: &str) -> Result<(Config, bool, Vec<crate::config::Note>), String> {
    let exists = !path.trim().is_empty() && std::path::Path::new(path.trim()).is_file();
    let r = Config::read(&load_text(path)?).map_err(|e| format!("{path}: {e}"))?;
    let mut c = r.config;
    let mut notes = r.notes;
    notes.extend(c.repair(&r.keys).map_err(|e| format!("{path}: {e}"))?);
    let notes = notes.into_iter().map(|n| n.from(path.trim())).collect();
    Ok((c, exists, notes))
}

/// A config given as JSON (the status API's `config` argument): a key this version does not
/// know is left out with a warning in the log and returned with its value; a known key with a
/// value of the wrong type is an error.
pub fn config_json(v: &serde_json::Value) -> Result<(Config, toml::Table), String> {
    let r = Config::read_json(v).map_err(|e| format!("config: {e}"))?;
    if let Some(n) = r.first_error() {
        return Err(format!("config: {}", n.text));
    }
    for n in &r.notes {
        n.clone().from("config").log();
    }
    Ok((r.config, r.unknown))
}

/// Check `c` and, with a path, write it there as TOML (creating the directory). A status
/// port beyond this machine without a token gets a generated one. Keys this version does not
/// know are kept: those of the file at `path` and `unknown` (which wins).
pub fn save(path: &str, c: &Config, unknown: &toml::Table) -> Result<String, String> {
    c.check()?;
    let mut c = c.clone();
    if c.host.needs_token() {
        c.host.status_token = crate::config::new_token();
    }
    let mut keep = std::fs::read_to_string(path.trim()).ok().filter(|_| !path.trim().is_empty())
        .and_then(|t| Config::read(&t).ok()).map(|r| r.unknown).unwrap_or_default();
    merge(&mut keep, unknown);
    let text = crate::config::with_unknown(&c.to_toml(), &keep);
    write(path, &text)?;
    Ok(text)
}

/// `from` merged into `into`, section by section (`from` wins).
fn merge(into: &mut toml::Table, from: &toml::Table) {
    for (k, v) in from {
        match (into.get_mut(k), v) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The TOML an export writes for `c` (what Save writes), after checking it.
pub fn export_text(c: &Config) -> Result<String, String> {
    c.check()?;
    Ok(c.to_toml())
}

/// Read the config file at `path` for an import: parsed and checked (not applied anywhere).
pub fn import_file(path: &str) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    import_text(&text).map_err(|e| format!("{path}: {e}"))
}

/// TOML `text` parsed and checked.
pub fn import_text(text: &str) -> Result<Config, String> {
    let c = Config::parse(text)?;
    c.check()?;
    Ok(c)
}

/// Check TOML `text` and, with a path, write it there unchanged. Returns the normalised TOML.
pub fn save_text(path: &str, text: &str) -> Result<String, String> {
    let c = Config::parse(text)?;
    write(path, text)?;
    Ok(c.to_toml())
}

fn write(path: &str, text: &str) -> Result<(), String> {
    let p = path.trim();
    if p.is_empty() {
        return Ok(());
    }
    if let Some(d) = std::path::Path::new(p).parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{p}: {e}"))
}

#[derive(Serialize)]
pub struct Device {
    /// "source" (input), "sink" (output) or "digirig" (a Digirig found: `digirig` has its
    /// settings, whatever the backend asked for).
    pub kind: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digirig: Option<verityrf_audio::digirig::Digirig>,
}

/// The audio devices of `backend` (pulse, cpal), then the Digirigs found.
pub fn devices(backend: &str) -> Vec<Device> {
    let list: Vec<(String, String)> = match backend {
        #[cfg(all(target_os = "linux", feature = "pulse"))]
        "pulse" => verityrf_audio::pulse::list_devices(),
        #[cfg(feature = "cpal")]
        "cpal" => verityrf_audio::cpal_backend::list_devices(),
        _ => Vec::new(),
    };
    list.into_iter().map(|(kind, name)| Device { kind, name, digirig: None })
        .chain(verityrf_audio::digirig::find().into_iter()
            .map(|d| Device { kind: "digirig".into(), name: format!("Digirig {}", d.n), digirig: Some(d) }))
        .collect()
}

/// The serial ports present with what they are: a registered USB host's devices first, then
/// the system's USB serial ports, then the rest (each group by name, numbers by value).
pub fn serial_ports_described() -> Vec<(String, String)> {
    let mut v = verityrf_audio::trusdx::list_ports();
    let rank = |(n, d): &(String, String)| if verityrf_audio::usb::is_usb_name(n) { 0 } else if d.starts_with("USB") { 1 } else { 2 };
    v.sort_by_cached_key(|p| (rank(p), verityrf_audio::digirig::natural(&p.0)));
    v
}

/// The serial ports present (USB ones first, as [`serial_ports_described`]).
pub fn serial_ports() -> Vec<String> {
    serial_ports_described().into_iter().map(|p| p.0).collect()
}

#[derive(Serialize)]
pub struct UsbDevice {
    #[serde(flatten)]
    pub info: verityrf_audio::usb::DeviceInfo,
    /// The `usb:` name a setting takes.
    pub name: String,
    pub describe: String,
    /// What drives it: serial chip names, "CM108 GPIO".
    pub kinds: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct UsbList {
    /// Changes when devices come and go or a permission is answered (Android).
    pub generation: i64,
    pub devices: Vec<UsbDevice>,
}

/// The USB devices a registered host (Android) sees; empty elsewhere.
pub fn usb_devices() -> UsbList {
    let devices = if verityrf_audio::usb::host_registered() { verityrf_audio::usb::list() } else { Vec::new() };
    let generation = USB_GENERATION.get().map_or(0, |f| f());
    UsbList {
        generation,
        devices: devices.into_iter().map(|d| UsbDevice { name: d.name(), describe: d.describe(), kinds: d.kinds(), info: d })
            .collect(),
    }
}

/// What counts USB device changes (Android: the app's attach/detach and permission answers).
static USB_GENERATION: std::sync::OnceLock<fn() -> i64> = std::sync::OnceLock::new();

/// Set the counter of USB device changes (Android, at start).
pub fn set_usb_generation(f: fn() -> i64) {
    let _ = USB_GENERATION.set(f);
}

/// Reach rigctld at `addr`: its frequency and round trip; with `key`, key the transmitter
/// for one second.
pub fn test_rigctld(addr: &str, key: bool) -> Result<String, String> {
    let mut r = Rigctld::connect(addr, 0.0, 0.0).map_err(|e| format!("{addr}: {e}"))?;
    let t = Instant::now();
    let f = r.command("f", true).map_err(|e| format!("{addr}: {e}"))?;
    let rt = t.elapsed().as_secs_f64() * 1e3;
    let mut msg = format!("rigctld answered: frequency {} Hz, round trip {rt:.1} ms", f.trim());
    if key {
        r.set(true).map_err(|e| format!("key: {e}"))?;
        std::thread::sleep(Duration::from_secs(1));
        r.set(false).map_err(|e| format!("unkey: {e}"))?;
        msg += "; keyed for 1 s";
    }
    Ok(msg)
}

/// The radio models Hamlib knows, for Settings' radio picker.
#[derive(Serialize)]
pub struct RigList {
    /// Hamlib is built into this engine.
    pub available: bool,
    /// Hamlib's version line.
    pub version: String,
    pub models: Vec<RigModel>,
}

#[derive(Serialize)]
pub struct RigModel {
    pub id: u32,
    pub mfg: String,
    pub name: String,
    /// Stable, Beta, Alpha, Untested, Buggy.
    pub status: String,
}

/// Every model Hamlib knows (by manufacturer, then name).
pub fn list_rigs() -> RigList {
    use verityrf_audio::hamlib_sys as h;
    let mut models: Vec<RigModel> = h::models().into_iter()
        .map(|m| RigModel { id: m.id, mfg: m.mfg, name: m.name, status: m.status })
        .collect();
    models.sort_by(|a, b| (a.mfg.to_lowercase(), a.name.to_lowercase()).cmp(&(b.mfg.to_lowercase(), b.name.to_lowercase())));
    RigList { available: h::available(), version: h::version(), models }
}

/// One model's defaults and what it can do: the settings Settings fills in when it is chosen.
#[derive(Serialize, Default)]
pub struct RigInfo {
    pub id: u32,
    pub mfg: String,
    pub name: String,
    pub status: String,
    /// "serial", "network", "usb", "none", "other".
    pub port: String,
    /// The model's default serial speed (Hamlib's), baud; 0: not a serial rig.
    pub baud: u32,
    /// "8N2" etc.
    pub framing: String,
    /// It takes a CI-V address (Icom); its default, hex ("0xA2").
    pub civaddr: Option<String>,
    /// It has a CAT PTT command.
    pub cat_ptt: bool,
    /// Its CAT PTT chooses the data or mic input.
    pub ptt_source: bool,
    /// Its VFO can be set without switching to it (split without retuning).
    pub targetable_vfo: bool,
    /// The modes suggested for VARA HF and VARA FM (Hamlib names).
    pub hf_mode: String,
    pub fm_mode: String,
    /// The modes it transmits in, of those `rig.hf_mode` / `rig.fm_mode` take (empty: Hamlib
    /// does not say).
    pub modes: Vec<String>,
    /// Its transmit frequency ranges, Hz (empty: Hamlib does not say).
    pub tx_ranges: Vec<(f64, f64)>,
}

/// The defaults of `model` (Hamlib's), without opening any port.
pub fn rig_info(model: u32) -> Result<RigInfo, String> {
    use verityrf_audio::hamlib_sys as h;
    if !h::available() {
        return Err(h::Error::NotBuilt.to_string());
    }
    let m = h::model(model).ok_or_else(|| format!("Hamlib has no rig model {model}"))?;
    let mut r = h::Rig::new(model).map_err(|e| e.to_string())?;
    let num = |r: &mut h::Rig, k: &str| r.get_conf(k).ok().and_then(|v| v.trim().parse::<u32>().ok());
    let serial = m.port_type == h::PORT_SERIAL;
    let framing = if serial {
        let p = r.get_conf("serial_parity").unwrap_or_default();
        format!("{}{}{}", num(&mut r, "data_bits").unwrap_or(8),
                p.chars().next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase()).unwrap_or('N'),
                num(&mut r, "stop_bits").unwrap_or(1))
    } else {
        String::new()
    };
    let civaddr = if r.has_conf("civaddr") {
        r.get_conf("civaddr").ok().and_then(|v| v.trim().parse::<u32>().ok()).map(|a| format!("0x{a:02X}"))
    } else {
        None
    };
    let modes = verityrf_audio::hamlib::model_modes(model);
    let (hf_mode, fm_mode) = verityrf_audio::hamlib::suggested_modes(&modes);
    Ok(RigInfo {
        id: m.id,
        port: match m.port_type {
            h::PORT_SERIAL => "serial",
            h::PORT_NETWORK | h::PORT_UDP_NETWORK => "network",
            h::PORT_USB => "usb",
            h::PORT_NONE => "none",
            _ => "other",
        }.into(),
        baud: if serial { num(&mut r, "serial_speed").unwrap_or(0) } else { 0 },
        framing,
        civaddr,
        cat_ptt: m.cat_ptt() != Some(false),
        ptt_source: m.ptt_type == h::PTT_TYPE_RIG_MICDATA,
        targetable_vfo: m.targetable_vfo != 0,
        hf_mode,
        fm_mode,
        modes,
        tx_ranges: verityrf_audio::hamlib::model_tx_ranges(model),
        mfg: m.mfg,
        name: m.name,
        status: m.status,
    })
}

/// Settings' radio Check: open the radio of `c`'s `[rig]` (or use the engine's when it runs on
/// it), read its frequency and mode, time the round trip; never keys.
pub fn test_rig(c: &Config) -> Result<String, String> {
    if c.rig.model == 0 {
        return Err("choose the radio's model first".into());
    }
    let s = c.rig_settings();
    if s.port.is_empty() && rig_info(s.model).is_ok_and(|i| i.port == "serial") {
        return Err("choose the radio's CAT port first".into());
    }
    verityrf_audio::hamlib::check(&s)
}

/// Settings' Set mode now / Set frequency now / Test split without the engine: open the radio
/// of `c` and apply `what` ("mode", "freq", "split"; `fm`: for FM or HF, None: `modem.mode`),
/// read back. Refused when the running engine holds this radio (its own commands do it).
pub fn rig_apply(c: &Config, what: &str, fm: Option<bool>) -> Result<String, String> {
    let s = c.rig_settings();
    if verityrf_audio::hamlib::current().is_some_and(|r| { let st = r.state(); st.model == s.model && st.port == s.port }) {
        return Err("the running engine holds the radio: its own test does this".into());
    }
    let rig = verityrf_audio::hamlib::RigHandle::open(s, Duration::from_secs(20))?;
    let w = what.to_string();
    rig.call(false, Duration::from_secs(30), move |o| match w.as_str() {
        "mode" => o.apply_mode(fm),
        "freq" => o.apply_freq(fm),
        "split" => o.split_test(),
        x => Err(format!("rig_apply: {x}?")),
    })
}

/// Key `line` (rts / dtr) of serial `port` for one second; the other line is held low.
pub fn test_serial(port: &str, line: &str, invert: bool) -> Result<String, String> {
    let l = if line == "dtr" { SerialLine::Dtr } else { SerialLine::Rts };
    let mut p = SerialPtt::open(port, l, invert, 0.0, 0.0).map_err(|e| format!("{port}: {e}"))?;
    p.set_other(false).map_err(|e| format!("{port}: the line that does not key: {e}"))?;
    p.set(true).map_err(|e| format!("key: {e}"))?;
    std::thread::sleep(Duration::from_secs(1));
    p.set(false).map_err(|e| format!("unkey: {e}"))?;
    Ok(format!("{port}: {} keyed for 1 s", line.to_uppercase()))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    /// What it is (USB VID:PID and product), when known.
    pub desc: String,
    /// The app may open it (false: a USB device Android has not been allowed to use yet).
    pub allowed: bool,
    /// A USB device's handle for the permission request (`usb_allow`); empty for others.
    pub usb_path: String,
    /// One line for a picker: "usb:0403:6001 — FT232R USB UART (FTDI serial)", with
    /// "needs permission — tap to allow" while not allowed.
    pub label: String,
}

/// The picker's line for port `name` described by `desc`.
pub fn port_label(name: &str, desc: &str, allowed: bool) -> String {
    let mut s = name.to_string();
    if !desc.is_empty() {
        s += " — ";
        s += desc;
    }
    if !allowed {
        s += " — needs permission, tap to allow";
    }
    s
}

/// The serial ports present with what they are and whether the app may open them (the
/// (tr)uSDX's, the serial PTT's and Hamlib's port pickers; USB ones first).
pub fn trusdx_ports() -> Vec<Port> {
    let usb = if verityrf_audio::usb::host_registered() { verityrf_audio::usb::list() } else { Vec::new() };
    serial_ports_described().into_iter().map(|(name, desc)| {
        let d = usb.iter().find(|d| d.name() == name);
        let allowed = d.is_none_or(|d| d.permission);
        let desc = desc.replace(" [not yet allowed]", "");
        Port { label: port_label(&name, &desc, allowed), usb_path: d.map(|d| d.path.clone()).unwrap_or_default(),
               name, desc, allowed }
    }).collect()
}

/// Open the (tr)uSDX on `port` and ask for its ID, frequency and mode; with `key`, key it for
/// one second with silence instead.
pub fn test_trusdx(port: &str, key: bool) -> Result<String, String> {
    if port.trim().is_empty() {
        return Err("no serial port chosen".into());
    }
    let r = if key { verityrf_audio::trusdx::key_test(port.trim(), 1.0) } else { verityrf_audio::trusdx::query(port.trim()) };
    r.map_err(|e| e.to_string())
}

/// The HID devices present (CM108 / CM119 family first).
pub fn hid_devices() -> Vec<verityrf_audio::cm108::HidDevice> {
    verityrf_audio::cm108::devices()
}

/// Open CM108 `device` ("" : the first found) and release GPIO `gpio`; with `key`, key it for
/// one second.
pub fn test_cm108(device: &str, gpio: u8, key: bool) -> Result<String, String> {
    let mut p = verityrf_audio::cm108::Cm108Ptt::open(device, gpio, 0.0, 0.0).map_err(|e| e.to_string())?;
    let mut msg = format!("{}: GPIO{gpio} released", p.path());
    if key {
        p.set(true).map_err(|e| format!("key: {e}"))?;
        std::thread::sleep(Duration::from_secs(1));
        p.set(false).map_err(|e| format!("unkey: {e}"))?;
        msg = format!("{}: GPIO{gpio} keyed for 1 s", p.path());
    }
    Ok(msg)
}

/// Write `text` (the activity lines) to `verityrf-activity-STAMP.log` in the app's config
/// directory when one is set (mobile), else the user's Downloads folder (else the home folder,
/// else the working folder); returns the path.
pub fn save_activity(text: &str) -> Result<String, String> {
    use std::path::PathBuf;
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let dir = match (APP_CONFIG_DIR.get(), home) {
        (Some(d), _) => {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            d.clone()
        }
        (None, Some(h)) if h.join("Downloads").is_dir() => h.join("Downloads"),
        (None, Some(h)) => h,
        (None, None) => PathBuf::from("."),
    };
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let p = dir.join(format!("verityrf-activity-{}.log", crate::activity::file_stamp(t)));
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p.display().to_string())
}

/// The volume of PulseAudio source `device` ("" : the default), percent.
#[cfg_attr(not(all(target_os = "linux", feature = "pulse")), allow(unused_variables))]
pub fn input_volume(backend: &str, device: &str) -> Result<u32, String> {
    match backend {
        #[cfg(all(target_os = "linux", feature = "pulse"))]
        "pulse" => verityrf_audio::pulse::source_volume(device.trim()).map_err(|e| e.to_string()),
        b => {
            Err(format!("the {b} backend has no device volume here"))
        }
    }
}

/// Set the volume of PulseAudio source `device` ("" : the default), percent (0-150); returns
/// the volume read back.
#[cfg_attr(not(all(target_os = "linux", feature = "pulse")), allow(unused_variables))]
pub fn set_input_volume(backend: &str, device: &str, pct: u32) -> Result<u32, String> {
    match backend {
        #[cfg(all(target_os = "linux", feature = "pulse"))]
        "pulse" => {
            verityrf_audio::pulse::set_source_volume(device.trim(), pct).map_err(|e| e.to_string())?;
            verityrf_audio::pulse::source_volume(device.trim()).map_err(|e| e.to_string())
        }
        b => {
            Err(format!("the {b} backend has no device volume here"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_generates_a_token() {
        let text = save("", &Config::default(), &toml::Table::new()).unwrap();
        let t = Config::parse(&text).unwrap().host.status_token;
        assert_eq!(t.len(), 32);
        // a token set, or a status port on this machine only: kept as it is
        let mut c = Config::default();
        c.host.status_token = "t0k".into();
        assert_eq!(Config::parse(&save("", &c, &toml::Table::new()).unwrap()).unwrap().host.status_token, "t0k");
        c.host.status_token.clear();
        c.host.status_bind = "127.0.0.1".into();
        assert_eq!(Config::parse(&save("", &c, &toml::Table::new()).unwrap()).unwrap().host.status_token, "");
    }

    #[test]
    fn export_import_round_trip() {
        let mut c = Config::default();
        c.station.mycalls = vec!["N0CALL".into(), "N0CALL-1".into()];
        c.modem.amp = 0.31;
        c.modem.bandwidth = 500;
        c.audio.input_gain_db = -4.5;
        c.audio.output = "rig_out".into();
        c.ptt.method = "rigctld".into();
        c.ptt.rigctld = "127.0.0.1:4532".into();
        c.host.status_port = 8320;
        c.host.status_token = "t0k".into();
        c.log.level = "off".into();
        c.log.host_file = "/var/log/verityrf-host.log".into();
        c.log.activity_file = "off".into();
        c.log.max_mb = 7;
        c.log.keep = 4;
        let text = export_text(&c).unwrap();
        assert_eq!(import_text(&text).unwrap(), c);
        let dir = std::env::temp_dir().join(format!("verityrf-gui-export-{}", std::process::id()));
        let p = dir.join("verityrf.toml");
        save(&p.display().to_string(), &c, &toml::Table::new()).unwrap();
        assert_eq!(import_file(&p.display().to_string()).unwrap(), c);
        std::fs::write(&p, text.replace("bandwidth = 500", "bandwidth = 600")).unwrap();
        let e = import_file(&p.display().to_string()).unwrap_err();
        assert!(e.contains("modem.bandwidth"), "{e}");
        // a key this version does not know (an export of a newer version) is left out
        assert_eq!(import_text("[station]\nnope = 1\n").unwrap(), Config::default());
        assert!(import_text("[station]\ncw_id = 1\n").unwrap_err().contains("station.cw_id"));
        let _ = std::fs::remove_dir_all(&dir);
        // an invalid config is not exported
        c.ptt.max = 0.5;
        assert!(export_text(&c).unwrap_err().contains("ptt.max"));
    }

    #[test]
    fn unknown_keys_load_and_save() {
        let dir = std::env::temp_dir().join(format!("verityrf-unknown-keys-{}", std::process::id()));
        let p = dir.join("verityrf.toml");
        let path = p.display().to_string();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, "[modem]\nbandwidth = 600\nretries = \"many\"\nfuture_key = 1\nfm_drive = -7\n[future]\na = \"b\"\n").unwrap();
        // loaded as the engine runs it: unknown keys ignored, bad values at their defaults
        let (c, exists, notes) = load(&path).unwrap();
        assert!(exists);
        assert_eq!((c.modem.bandwidth, c.modem.retries, c.modem.fm_drive), (2300, 15, -7));
        let keys: Vec<(&str, bool)> = notes.iter().map(|n| (n.key.as_str(), n.error)).collect();
        assert_eq!(keys, vec![("future.a", false), ("modem.future_key", false), ("modem.retries", true),
                              ("modem.bandwidth", true)]);
        assert!(notes.iter().all(|n| n.text.starts_with(&format!("{path}: "))));
        // a config from a newer interface: its unknown keys kept with the file's
        let (c, unknown) = config_json(&serde_json::json!({"modem": {"bandwidth": 500, "newer": true},
                                                           "newer_section": {"x": 1}})).unwrap();
        assert_eq!(c.modem.bandwidth, 500);
        assert!(config_json(&serde_json::json!({"modem": {"bandwidth": "wide"}})).unwrap_err().contains("modem.bandwidth"));
        let text = save(&path, &c, &unknown).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
        let r = Config::read(&text).unwrap();
        assert_eq!(r.config.modem.bandwidth, 500);
        let mut kept: Vec<&str> = r.notes.iter().map(|n| n.key.as_str()).collect();
        kept.sort();
        assert_eq!(kept, vec!["future.a", "modem.future_key", "modem.newer", "newer_section.x"]);
        assert!(r.notes.iter().all(|n| !n.error));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trusdx_tests_name_the_port() {
        let _ = trusdx_ports();
        assert_eq!(test_trusdx(" ", false).unwrap_err(), "no serial port chosen");
        let e = test_trusdx("/dev/verityrf-no-such-port", true).unwrap_err();
        assert!(e.contains("/dev/verityrf-no-such-port"), "{e}");
    }

    /// The USB host is one per process: one test at a time.
    static USB: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A USB host (Android's) with an FTDI FT232R not yet allowed and a CP2102 allowed.
    struct TwoAdapters;

    impl verityrf_audio::usb::Host for TwoAdapters {
        fn list(&self) -> Vec<verityrf_audio::usb::DeviceInfo> {
            let d = |vid, pid, product: &str, serial: &str, path: &str, permission| verityrf_audio::usb::DeviceInfo {
                vid, pid, path: path.into(), product: product.into(), manufacturer: String::new(),
                serial: serial.into(), class: 0, interfaces: vec![(0xff, 0xff, 0xff)], permission,
            };
            vec![d(0x0403, 0x6001, "FT232R USB UART", "FT0001", "/dev/bus/usb/001/004", false),
                 d(0x10c4, 0xea60, "CP2102 USB to UART Bridge Controller", "", "/dev/bus/usb/001/005", true)]
        }
        fn open(&self, _: &verityrf_audio::usb::DeviceInfo) -> std::io::Result<std::sync::Arc<dyn verityrf_audio::usb::Transport>> {
            Err(std::io::Error::other("not in this test"))
        }
    }

    #[test]
    fn usb_serial_ports_listed_with_their_permission() {
        let _one = USB.lock().unwrap_or_else(|e| e.into_inner());
        verityrf_audio::usb::set_host(std::sync::Arc::new(TwoAdapters));
        let ports = trusdx_ports();
        let usb: Vec<&Port> = ports.iter().filter(|p| p.name.starts_with("usb:")).collect();
        verityrf_audio::usb::clear_host();
        assert_eq!(usb.len(), 2, "{ports:?}");
        let ftdi = usb.iter().find(|p| p.name == "usb:0403:6001/FT0001").unwrap();
        assert!(!ftdi.allowed);
        assert_eq!(ftdi.usb_path, "/dev/bus/usb/001/004");
        assert_eq!(ftdi.label, "usb:0403:6001/FT0001 — USB 0403:6001 FT232R USB UART (FTDI serial) — needs permission, tap to allow");
        let cp = usb.iter().find(|p| p.name == "usb:10c4:ea60").unwrap();
        assert!(cp.allowed);
        assert_eq!(cp.label, "usb:10c4:ea60 — USB 10c4:ea60 CP2102 USB to UART Bridge Controller (CP210x serial)");
        assert_eq!(port_label("/dev/ttyS0", "", true), "/dev/ttyS0");
    }

    #[test]
    fn usb_ports_present_only_when_attached_and_allowed() {
        use std::io::ErrorKind;
        use verityrf_audio::present::serial_port;
        let _one = USB.lock().unwrap_or_else(|e| e.into_inner());
        verityrf_audio::usb::set_host(std::sync::Arc::new(TwoAdapters));
        let ftdi = serial_port("usb:0403:6001").map_err(|e| e.kind());
        let cp = serial_port("usb:10c4:ea60").map_err(|e| e.kind());
        let ch = serial_port("usb:1a86:7523").map_err(|e| e.kind());
        verityrf_audio::usb::clear_host();
        assert_eq!(ftdi, Err(ErrorKind::PermissionDenied));
        assert_eq!(cp, Ok(()));
        assert_eq!(ch, Err(ErrorKind::NotFound));
    }
}
