//! The Digirig (and interfaces built like it): a CM108-family USB sound card and a Silicon
//! Labs CP210x USB serial port behind one USB hub of its own. The serial port's RTS line keys
//! the radio (the same port can carry the radio's CAT); the sound card's HID GPIO is there as
//! well.
//!
//! [`find`] lists the ones on this host, numbered from 1 in a stable order (by where they
//! sit on the USB tree): Linux from sysfs (the sound card's ALSA card, or its PulseAudio
//! source and sink when the sound server has them), Windows from the configuration manager's
//! device tree (the audio endpoints by container ID, the COM port of the CP210x), macOS from
//! the I/O Registry (`ioreg`: locations; CoreAudio names the card by its USB product name),
//! Android from the USB host and the platform's USB audio devices. A sound card and a serial
//! port pair when they hang from the same USB parent; where the topology is unknown (Android)
//! when there is one of each.

use serde::Serialize;

/// A CM108-family sound card found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Card {
    /// The USB parent it hangs from (pairs it with a serial port).
    pub parent: String,
    /// Its own place on the USB tree (orders what is found).
    pub location: String,
    pub vid: u16,
    pub pid: u16,
    pub product: String,
    /// The audio backend `input` and `output` name devices of: "cpal" or "pulse".
    pub backend: String,
    pub input: String,
    pub output: String,
    /// What a `ptt.cm108_device` setting takes for its GPIO ("" : none found).
    pub hid: String,
    /// Other names it goes by (e.g. `ALSA card 3 "Device"`).
    pub note: String,
    /// Its mixer (`crate::digirig_levels`): Linux the ALSA control device (hw:CARD=ID);
    /// Windows the output then the input endpoint ID; elsewhere none.
    pub mixer: Vec<String>,
}

/// A CP210x serial port found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uart {
    pub parent: String,
    pub location: String,
    pub vid: u16,
    pub pid: u16,
    pub product: String,
    /// The port a setting takes (/dev/serial/by-id/..., COM5, /dev/cu.*, usb:VVVV:PPPP/SERIAL).
    pub port: String,
}

/// A Digirig: its sound card and serial port, as settings take them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Digirig {
    /// Its number, from 1.
    pub n: usize,
    /// `audio.backend` for `input` and `output`.
    pub backend: String,
    pub input: String,
    pub output: String,
    /// `ptt.serial_port`: its RTS keys the radio.
    pub serial_port: String,
    /// `ptt.cm108_device` for its GPIO ("" : not found).
    pub cm108_device: String,
    /// The sound card: USB id, product, other names.
    pub sound_card: String,
    /// The serial chip: USB id, product.
    pub serial: String,
    /// The USB parent both hang from.
    pub location: String,
    /// The sound card's mixer, as [`Card::mixer`].
    #[serde(skip)]
    pub mixer: Vec<String>,
}

impl Digirig {
    /// One line naming its parts.
    pub fn describe(&self) -> String {
        let hid = if self.cm108_device.is_empty() { String::new() } else { format!(", CM108 GPIO {}", self.cm108_device) };
        format!("Digirig {}: sound card {} ({} in {:?}, out {:?}), serial {} on {} (RTS PTT){hid}",
                self.n, self.sound_card, self.backend, self.input, self.output, self.serial, self.serial_port)
    }
}

/// A sort key that orders numbers inside names by value ("1-1.10" after "1-1.2").
pub fn natural(s: &str) -> Vec<(u64, String)> {
    let mut v = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            if !txt.is_empty() {
                v.push((u64::MAX, std::mem::take(&mut txt)));
            }
            num.push(ch);
        } else {
            if !num.is_empty() {
                v.push((num.parse().unwrap_or(u64::MAX - 1), String::new()));
                num.clear();
            }
            txt.push(ch);
        }
    }
    if !num.is_empty() {
        v.push((num.parse().unwrap_or(u64::MAX - 1), String::new()));
    }
    if !txt.is_empty() {
        v.push((u64::MAX, txt));
    }
    v
}

/// The Digirigs among `cards` and `uarts`: one card and one serial port on the same parent,
/// numbered by the card's place on the USB tree.
pub fn pair(mut cards: Vec<Card>, uarts: Vec<Uart>) -> Vec<Digirig> {
    cards.sort_by_key(|c| (natural(&c.parent), natural(&c.location)));
    let mut out = Vec::new();
    for c in &cards {
        if cards.iter().filter(|x| x.parent == c.parent).count() != 1 {
            continue;
        }
        let mut on: Vec<&Uart> = uarts.iter().filter(|u| u.parent == c.parent).collect();
        if on.len() != 1 {
            continue;
        }
        let u = on.remove(0);
        let what = |vid: u16, pid: u16, p: &str| format!("{vid:04x}:{pid:04x}{}{p}", if p.is_empty() { "" } else { " " });
        let mut card = what(c.vid, c.pid, &c.product);
        if !c.note.is_empty() {
            card.push_str(&format!(" ({})", c.note));
        }
        out.push(Digirig {
            n: out.len() + 1,
            backend: c.backend.clone(),
            input: c.input.clone(),
            output: c.output.clone(),
            serial_port: u.port.clone(),
            cm108_device: c.hid.clone(),
            sound_card: card,
            serial: what(u.vid, u.pid, &u.product),
            location: c.parent.clone(),
            mixer: c.mixer.clone(),
        });
    }
    out
}

/// Whether `(vid, pid)` is a CP210x serial chip.
pub fn is_cp210x(vid: u16, pid: u16) -> bool {
    crate::usb::serial::Chip::detect(vid, pid, &[]) == Some(crate::usb::serial::Chip::Cp210x)
}

/// The Digirigs on this host.
pub fn find() -> Vec<Digirig> {
    let (cards, uarts) = scan();
    pair(cards, uarts)
}

/// The Digirig `sel` names among `found`: "" or "auto" (the only one), its number (1, 2, ...)
/// or its serial port.
pub fn select(sel: &str, found: &[Digirig]) -> Result<Digirig, String> {
    let sel = sel.trim();
    let list = || found.iter().map(|d| d.describe()).collect::<Vec<_>>().join("; ");
    if found.is_empty() {
        return Err("no Digirig found (a CM108-family USB sound card and a CP210x USB serial port on one USB hub); \
                    verityrf --list-devices lists the devices here".into());
    }
    if sel.is_empty() || sel.eq_ignore_ascii_case("auto") {
        return match found {
            [d] => Ok(d.clone()),
            _ => Err(format!("{} Digirigs found: name one by number (1-{}) or serial port: {}", found.len(), found.len(), list())),
        };
    }
    if let Ok(n) = sel.parse::<usize>() {
        return found.iter().find(|d| d.n == n).cloned()
            .ok_or_else(|| format!("no Digirig {n} ({} found: {})", found.len(), list()));
    }
    found.iter().find(|d| same_port(&d.serial_port, sel)).cloned()
        .ok_or_else(|| format!("no Digirig on serial port {sel} (found: {})", list()))
}

/// Whether two serial port names name the same port (Windows: case aside; elsewhere also
/// through symbolic links such as /dev/serial/by-id).
fn same_port(a: &str, b: &str) -> bool {
    if a == b || (cfg!(windows) && a.eq_ignore_ascii_case(b)) {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

#[cfg(all(target_os = "linux", not(target_os = "android")))]
fn scan() -> (Vec<Card>, Vec<Uart>) {
    let (mut cards, uarts) = sysfs::scan(std::path::Path::new("/sys/bus/usb/devices"),
                                         std::path::Path::new("/dev/serial/by-id"));
    #[cfg(feature = "pulse")]
    for c in &mut cards {
        if let Some(n) = c.note.split_whitespace().nth(2).and_then(|n| n.parse::<u32>().ok()) {
            if let (Some(i), Some(o)) = (pactl_names("sources", n), pactl_names("sinks", n)) {
                c.backend = "pulse".into();
                c.note.push_str(&format!(", PulseAudio {i} / {o}"));
                c.input = i;
                c.output = o;
            }
        }
    }
    (cards, uarts)
}

/// The PulseAudio source or sink (`kind`: "sources", "sinks") of ALSA card `card`, when the
/// sound server has exactly one.
#[cfg(all(target_os = "linux", feature = "pulse"))]
fn pactl_names(kind: &str, card: u32) -> Option<String> {
    let o = std::process::Command::new("pactl").env("LC_ALL", "C").args(["list", kind])
        .stderr(std::process::Stdio::null()).output().ok()?;
    let v = pactl_card(&String::from_utf8_lossy(&o.stdout), card);
    (v.len() == 1).then(|| v[0].clone())
}

/// The names in `pactl list sources|sinks` output whose `alsa.card` is `card` (monitors left
/// out).
#[cfg_attr(not(all(target_os = "linux", feature = "pulse")), allow(dead_code))]
fn pactl_card(text: &str, card: u32) -> Vec<String> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    let want = format!("alsa.card = \"{card}\"");
    for line in text.lines() {
        let t = line.trim();
        if let Some(n) = t.strip_prefix("Name:") {
            name = Some(n.trim().to_string());
        } else if t == want {
            if let Some(n) = name.take().filter(|n| !n.ends_with(".monitor")) {
                out.push(n);
            }
        }
    }
    out
}

/// Linux: the sound cards and serial ports in sysfs.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod sysfs {
    use super::{is_cp210x, Card, Uart};
    use std::path::{Path, PathBuf};

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
    }

    fn entries(p: &Path) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(p).map(|rd| rd.flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect()).unwrap_or_default();
        v.sort();
        v
    }

    /// The USB parent of the device named `name` in sysfs ("1-1.2" → "1-1"; "1-1" → "usb1").
    pub fn parent(name: &str) -> String {
        match name.rsplit_once('.') {
            Some((p, _)) => p.to_string(),
            None => format!("usb{}", name.split('-').next().unwrap_or(name)),
        }
    }

    /// The CM108-family sound cards and CP210x ports among the devices under `sys` (normally
    /// /sys/bus/usb/devices); a port named by its link in `by_id` (/dev/serial/by-id) when it
    /// has one.
    pub fn scan(sys: &Path, by_id: &Path) -> (Vec<Card>, Vec<Uart>) {
        let (mut cards, mut uarts) = (Vec::new(), Vec::new());
        for (name, p) in entries(sys) {
            if name.contains(':') {
                continue;
            }
            let (Ok(vid), Ok(pid)) = (u16::from_str_radix(&read(&p.join("idVendor")), 16),
                                      u16::from_str_radix(&read(&p.join("idProduct")), 16)) else { continue };
            let ifaces: Vec<PathBuf> = entries(&p).into_iter()
                .filter(|(n, _)| n.starts_with(&format!("{name}:"))).map(|(_, q)| q).collect();
            let product = read(&p.join("product"));
            if crate::cm108::is_known(vid, pid) {
                let mut card: Option<(String, String)> = None;
                let mut hid = String::new();
                for i in &ifaces {
                    for (n, q) in entries(&i.join("sound")) {
                        if let Some(num) = n.strip_prefix("card") {
                            card = Some((num.to_string(), read(&q.join("id"))));
                        }
                    }
                    for (_, q) in entries(i) {
                        if let Some((h, _)) = entries(&q.join("hidraw")).into_iter().next() {
                            hid = format!("/dev/{h}");
                        }
                    }
                }
                if let Some((num, id)) = card {
                    let alsa = format!("plughw:CARD={id},DEV=0");
                    cards.push(Card {
                        parent: parent(&name), location: name.clone(), vid, pid, product,
                        backend: "cpal".into(), input: alsa.clone(), output: alsa, hid,
                        note: format!("ALSA card {num} \"{id}\""),
                        mixer: vec![format!("hw:CARD={id}")],
                    });
                }
            } else if is_cp210x(vid, pid) {
                let tty = ifaces.iter().find_map(|i| entries(i).into_iter().find_map(|(n, q)| {
                    if n.starts_with("ttyUSB") {
                        Some(n)
                    } else if n == "tty" {
                        entries(&q).into_iter().next().map(|(t, _)| t)
                    } else {
                        None
                    }
                }));
                let Some(tty) = tty else { continue };
                let link = entries(by_id).into_iter().find(|(_, l)| std::fs::read_link(l).ok()
                    .and_then(|t| t.file_name().map(|f| f.to_string_lossy() == tty.as_str())).unwrap_or(false));
                let port = link.map(|(_, l)| l.display().to_string()).unwrap_or_else(|| format!("/dev/{tty}"));
                uarts.push(Uart { parent: parent(&name), location: name.clone(), vid, pid, product, port });
            }
        }
        (cards, uarts)
    }
}

/// Windows: the device tree through the configuration manager. The sound card's USB device
/// shares its container ID with its audio endpoints (named as WASAPI and cpal name them); the
/// CP210x's device (or its child) is named "... (COMn)".
#[cfg(windows)]
fn scan() -> (Vec<Card>, Vec<Uart>) {
    win::scan()
}

/// `USB\VID_0D8C&PID_013C\...` → (vid, pid); None for an interface of a composite device
/// (`&MI_nn`) or any other kind of id.
#[cfg_attr(not(windows), allow(dead_code))]
fn win_usb_id(id: &str) -> Option<(u16, u16)> {
    let u = id.to_ascii_uppercase();
    let rest = u.strip_prefix("USB\\VID_")?;
    let first = rest.split('\\').next()?;
    if first.contains("&MI_") {
        return None;
    }
    let (v, p) = first.split_once("&PID_")?;
    Some((u16::from_str_radix(v, 16).ok()?, u16::from_str_radix(p.get(..4)?, 16).ok()?))
}

/// "Silicon Labs CP210x USB to UART Bridge (COM5)" → "COM5".
#[cfg_attr(not(windows), allow(dead_code))]
fn win_com(friendly: &str) -> Option<String> {
    let i = friendly.rfind("(COM")?;
    let r = &friendly[i + 1..];
    let end = r.find(')')?;
    let c = &r[..end];
    (c.len() > 3 && c[3..].chars().all(|ch| ch.is_ascii_digit())).then(|| c.to_string())
}

#[cfg(windows)]
mod win {
    use super::{is_cp210x, win_com, win_usb_id, Card, Uart};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Child, CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
        CM_Get_Parent, CM_Get_Sibling, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName};
    use windows_sys::Win32::Foundation::DEVPROPKEY;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn utf16(b: &[u16]) -> String {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(&b[..end])
    }

    /// The instance IDs of every device present.
    fn ids() -> Vec<String> {
        let mut len = 0u32;
        // SAFETY: the size query writes `len`; the list call fills a buffer of that many
        // UTF-16 units
        unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut len, std::ptr::null(), CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS {
                return Vec::new();
            }
            let mut buf = vec![0u16; len as usize + 1];
            if CM_Get_Device_ID_ListW(std::ptr::null(), buf.as_mut_ptr(), len, CM_GETIDLIST_FILTER_PRESENT) != CR_SUCCESS {
                return Vec::new();
            }
            buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
        }
    }

    fn locate(id: &str) -> Option<u32> {
        let w = wide(id);
        let mut inst = 0u32;
        // SAFETY: `w` is a NUL-terminated instance ID; `inst` receives the node
        (unsafe { CM_Locate_DevNodeW(&mut inst, w.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(inst)
    }

    fn prop(inst: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
        let (mut ty, mut size) = (0u32, 0u32);
        // SAFETY: the first call asks the size (no buffer), the second fills `size` bytes
        unsafe {
            CM_Get_DevNode_PropertyW(inst, key, &mut ty, std::ptr::null_mut(), &mut size, 0);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            (CM_Get_DevNode_PropertyW(inst, key, &mut ty, buf.as_mut_ptr(), &mut size, 0) == CR_SUCCESS).then(|| {
                buf.truncate(size as usize);
                buf
            })
        }
    }

    fn prop_str(inst: u32, key: &DEVPROPKEY) -> Option<String> {
        let b = prop(inst, key)?;
        let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(utf16(&w))
    }

    fn id_of(inst: u32) -> Option<String> {
        let mut buf = [0u16; 512];
        // SAFETY: the buffer's length is passed
        (unsafe { CM_Get_Device_IDW(inst, buf.as_mut_ptr(), buf.len() as u32, 0) } == CR_SUCCESS).then(|| utf16(&buf))
    }

    fn parent(inst: u32) -> Option<String> {
        let mut p = 0u32;
        // SAFETY: `p` receives the parent node
        if unsafe { CM_Get_Parent(&mut p, inst, 0) } != CR_SUCCESS {
            return None;
        }
        id_of(p)
    }

    fn children(inst: u32) -> Vec<u32> {
        let mut v = Vec::new();
        let mut c = 0u32;
        // SAFETY: each call writes one node handle
        if unsafe { CM_Get_Child(&mut c, inst, 0) } != CR_SUCCESS {
            return v;
        }
        v.push(c);
        let mut s = c;
        while unsafe { CM_Get_Sibling(&mut s, s, 0) } == CR_SUCCESS {
            v.push(s);
        }
        v
    }

    pub fn scan() -> (Vec<Card>, Vec<Uart>) {
        let all = ids();
        // audio endpoints: (container, name, capture, endpoint ID)
        let eps: Vec<(Vec<u8>, String, bool, String)> = all.iter().filter_map(|id| {
            let u = id.to_ascii_uppercase();
            let capture = if u.starts_with("SWD\\MMDEVAPI\\{0.0.1.") {
                true
            } else if u.starts_with("SWD\\MMDEVAPI\\{0.0.0.") {
                false
            } else {
                return None;
            };
            let inst = locate(id)?;
            let ep = id[r"SWD\MMDEVAPI\".len()..].to_string();
            Some((prop(inst, &DEVPKEY_Device_ContainerId)?, prop_str(inst, &DEVPKEY_Device_FriendlyName)?, capture, ep))
        }).collect();
        let (mut cards, mut uarts) = (Vec::new(), Vec::new());
        for id in &all {
            let Some((vid, pid)) = win_usb_id(id) else { continue };
            let Some(inst) = locate(id) else { continue };
            let par = parent(inst).unwrap_or_default();
            let product = prop_str(inst, &DEVPKEY_Device_FriendlyName).unwrap_or_default();
            if crate::cm108::is_known(vid, pid) {
                let Some(cont) = prop(inst, &DEVPKEY_Device_ContainerId) else { continue };
                let pick = |cap: bool| {
                    let mut v: Vec<(&String, &String)> = eps.iter().filter(|e| e.0 == cont && e.2 == cap).map(|e| (&e.1, &e.3)).collect();
                    v.sort();
                    v.first().map(|(n, ep)| (n.to_string(), ep.to_string()))
                };
                if let (Some((i, ie)), Some((o, oe))) = (pick(true), pick(false)) {
                    cards.push(Card { parent: par, location: id.clone(), vid, pid, product, backend: "cpal".into(),
                                      input: i, output: o, hid: format!("{vid:04x}:{pid:04x}"), note: String::new(),
                                      mixer: vec![oe, ie] });
                }
            } else if is_cp210x(vid, pid) {
                let port = std::iter::once(inst).chain(children(inst))
                    .find_map(|n| prop_str(n, &DEVPKEY_Device_FriendlyName).and_then(|f| win_com(&f)));
                if let Some(port) = port {
                    uarts.push(Uart { parent: par, location: id.clone(), vid, pid, product, port });
                }
            }
        }
        (cards, uarts)
    }
}

/// macOS: the USB devices from `ioreg -p IOUSB -l -w0` (vendor, product, location, serial
/// number). A device's parent is its location with the last port digit cleared; CoreAudio
/// names a USB sound card by its product name; the CP210x's port is the /dev/cu.* the serial
/// port list gives for its serial number.
#[cfg(target_os = "macos")]
fn scan() -> (Vec<Card>, Vec<Uart>) {
    let Ok(o) = std::process::Command::new("ioreg").args(["-p", "IOUSB", "-l", "-w0"]).output() else {
        return (Vec::new(), Vec::new());
    };
    let devs = ioreg_parse(&String::from_utf8_lossy(&o.stdout));
    #[cfg(feature = "cpal")]
    let audio = crate::cpal_backend::list_devices();
    #[cfg(not(feature = "cpal"))]
    let audio: Vec<(String, String)> = Vec::new();
    #[cfg(feature = "serial")]
    let ports: Vec<(String, String)> = serialport::available_ports().unwrap_or_default().into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) if is_cp210x(u.vid, u.pid) =>
                Some((p.port_name, u.serial_number.unwrap_or_default())),
            _ => None,
        }).collect();
    #[cfg(not(feature = "serial"))]
    let ports: Vec<(String, String)> = Vec::new();
    mac_parts(&devs, &audio, &ports)
}

/// A USB device as `ioreg` lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IoregDevice {
    pub vid: u16,
    pub pid: u16,
    pub location: u32,
    pub product: String,
    pub serial: String,
}

/// The devices in `ioreg -p IOUSB -l -w0` output.
pub fn ioreg_parse(text: &str) -> Vec<IoregDevice> {
    let mut out: Vec<IoregDevice> = Vec::new();
    let mut cur: Option<IoregDevice> = None;
    for line in text.lines() {
        let t = line.trim_start_matches([' ', '|', '\t']);
        if t.starts_with("+-o ") {
            out.extend(cur.take().filter(|d| d.vid != 0 || d.pid != 0));
            cur = Some(IoregDevice::default());
            continue;
        }
        let Some(d) = cur.as_mut() else { continue };
        let Some((k, v)) = t.split_once(" = ") else { continue };
        let k = k.trim().trim_matches('"');
        let v = v.trim();
        let s = || v.trim_matches('"').to_string();
        let n = || v.parse::<u64>().ok();
        match k {
            "idVendor" => d.vid = n().unwrap_or(0) as u16,
            "idProduct" => d.pid = n().unwrap_or(0) as u16,
            "locationID" => d.location = n().unwrap_or(0) as u32,
            "USB Product Name" | "kUSBProductString" => d.product = s(),
            "USB Serial Number" | "kUSBSerialNumberString" => d.serial = s(),
            _ => {}
        }
    }
    out.extend(cur.filter(|d| d.vid != 0 || d.pid != 0));
    out
}

/// A macOS USB location's parent: the last port digit (nibble) cleared.
pub fn mac_parent(loc: u32) -> u32 {
    for i in 0..6 {
        let shift = 4 * i;
        if (loc >> shift) & 0xf != 0 {
            return loc & !(0xf << shift);
        }
    }
    loc
}

/// The cards and serial ports among `devs` (ioreg), with `audio` the cpal (kind, name) list and
/// `ports` the CP210x ports (name, USB serial number).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_parts(devs: &[IoregDevice], audio: &[(String, String)], ports: &[(String, String)]) -> (Vec<Card>, Vec<Uart>) {
    let (mut cards, mut uarts) = (Vec::new(), Vec::new());
    let named = |kind: &str, p: &str| audio.iter().find(|(k, n)| k == kind && n == p)
        .or_else(|| audio.iter().find(|(k, n)| k == kind && !p.is_empty() && n.contains(p))).map(|(_, n)| n.clone());
    let cp: Vec<&IoregDevice> = devs.iter().filter(|d| is_cp210x(d.vid, d.pid)).collect();
    // the callout devices (/dev/cu.*) first
    let mut ports: Vec<&(String, String)> = ports.iter().collect();
    ports.sort_by_key(|(n, _)| (!n.starts_with("/dev/cu."), n.clone()));
    for d in devs {
        let parent = format!("{:08x}", mac_parent(d.location));
        let location = format!("{:08x}", d.location);
        if crate::cm108::is_known(d.vid, d.pid) {
            let (Some(i), Some(o)) = (named("source", &d.product), named("sink", &d.product)) else { continue };
            cards.push(Card { parent, location, vid: d.vid, pid: d.pid, product: d.product.clone(), backend: "cpal".into(),
                              input: i, output: o, hid: format!("{:04x}:{:04x}", d.vid, d.pid), note: String::new(), mixer: Vec::new() });
        } else if is_cp210x(d.vid, d.pid) {
            let port = ports.iter().find(|(_, s)| !d.serial.is_empty() && *s == d.serial)
                .or_else(|| (cp.len() == 1).then(|| ports.first()).flatten())
                .map(|(n, _)| n.clone());
            if let Some(port) = port {
                uarts.push(Uart { parent, location, vid: d.vid, pid: d.pid, product: d.product.clone(), port });
            }
        }
    }
    (cards, uarts)
}

/// Android: the USB host's devices (the CM108's and the CP210x's `usb:` names) and the
/// platform's USB audio devices (named "USB: PRODUCT" by `crate::devnames`). No topology: a
/// card and a serial port pair when there is one of each.
#[cfg(target_os = "android")]
fn scan() -> (Vec<Card>, Vec<Uart>) {
    if !crate::usb::host_registered() {
        return (Vec::new(), Vec::new());
    }
    #[cfg(feature = "cpal")]
    let (ins, outs) = crate::cpal_backend::usb_audio_names();
    #[cfg(not(feature = "cpal"))]
    let (ins, outs): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    usb_parts(&crate::usb::list(), &ins, &outs)
}

/// The cards and serial ports among a USB host's devices: a CM108-family device with an
/// audio interface takes the USB audio input and output naming its product (or the only
/// ones); a CP210x is named by its `usb:` name.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn usb_parts(devs: &[crate::usb::DeviceInfo], ins: &[String], outs: &[String]) -> (Vec<Card>, Vec<Uart>) {
    let (mut cards, mut uarts) = (Vec::new(), Vec::new());
    let n_cards = devs.iter().filter(|d| crate::cm108::is_known(d.vid, d.pid)).count();
    let pick = |names: &[String], product: &str| -> Option<String> {
        let mine: Vec<&String> = names.iter().filter(|n| !product.is_empty() && n.contains(product)).collect();
        match (mine.as_slice(), names) {
            ([one], _) => Some(one.to_string()),
            (_, [one]) if n_cards == 1 => Some(one.clone()),
            _ => None,
        }
    };
    for d in devs {
        if crate::cm108::is_known(d.vid, d.pid) {
            let (Some(i), Some(o)) = (pick(ins, &d.product), pick(outs, &d.product)) else { continue };
            let hid = if d.has_hid() { d.name() } else { String::new() };
            let note = if d.permission { String::new() } else { "GPIO not yet allowed".into() };
            cards.push(Card { parent: String::new(), location: d.path.clone(), vid: d.vid, pid: d.pid,
                              product: d.product.clone(), backend: "cpal".into(), input: i, output: o, hid, note, mixer: Vec::new() });
        } else if is_cp210x(d.vid, d.pid) {
            let product = if d.permission { d.product.clone() } else { format!("{} [not yet allowed]", d.product) };
            uarts.push(Uart { parent: String::new(), location: d.path.clone(), vid: d.vid, pid: d.pid, product,
                              port: d.name() });
        }
    }
    (cards, uarts)
}

#[cfg(not(any(target_os = "linux", target_os = "android", windows, target_os = "macos")))]
fn scan() -> (Vec<Card>, Vec<Uart>) {
    (Vec::new(), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn card(parent: &str, loc: &str, name: &str) -> Card {
        Card { parent: parent.into(), location: loc.into(), vid: 0x0d8c, pid: 0x013c, product: "USB PnP Sound Device".into(),
               backend: "cpal".into(), input: name.into(), output: name.into(), hid: String::new(), note: String::new(), mixer: Vec::new() }
    }

    fn uart(parent: &str, port: &str) -> Uart {
        Uart { parent: parent.into(), location: format!("{parent}.2"), vid: 0x10c4, pid: 0xea60, product: "CP2102N".into(),
               port: port.into() }
    }

    #[test]
    fn pairs_by_parent_in_tree_order() {
        let cards = vec![card("1-1.10", "1-1.10.1", "B"), card("1-1.2", "1-1.2.1", "A"), card("3-4", "3-4.1", "lonely")];
        let uarts = vec![uart("1-1.2", "/dev/ttyUSB3"), uart("1-1.10", "/dev/ttyUSB1"), uart("2-1", "/dev/ttyUSB0")];
        let d = pair(cards, uarts);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].n, d[0].input.as_str(), d[0].serial_port.as_str()), (1, "A", "/dev/ttyUSB3"));
        assert_eq!((d[1].n, d[1].input.as_str(), d[1].serial_port.as_str()), (2, "B", "/dev/ttyUSB1"));
        assert_eq!(d[0].sound_card, "0d8c:013c USB PnP Sound Device");
        // two serial ports on one parent: not a Digirig's layout
        let d = pair(vec![card("1-1", "1-1.1", "A")], vec![uart("1-1", "/dev/ttyUSB0"), uart("1-1", "/dev/ttyUSB1")]);
        assert!(d.is_empty());
    }

    #[test]
    fn select_by_auto_number_and_port() {
        let one = pair(vec![card("1-1", "1-1.1", "A")], vec![uart("1-1", "/dev/ttyUSB1")]);
        assert_eq!(select("auto", &one).unwrap().input, "A");
        assert_eq!(select("", &one).unwrap().input, "A");
        assert_eq!(select("1", &one).unwrap().input, "A");
        assert_eq!(select("/dev/ttyUSB1", &one).unwrap().input, "A");
        assert!(select("2", &one).unwrap_err().contains("no Digirig 2"));
        assert!(select("/dev/ttyUSB7", &one).unwrap_err().contains("no Digirig on serial port"));
        assert!(select("auto", &[]).unwrap_err().contains("no Digirig found"));
        let two = pair(vec![card("1-1", "1-1.1", "A"), card("1-2", "1-2.1", "B")],
                       vec![uart("1-1", "/dev/ttyUSB1"), uart("1-2", "/dev/ttyUSB2")]);
        let e = select("auto", &two).unwrap_err();
        assert!(e.contains("2 Digirigs found") && e.contains("Digirig 2:"), "{e}");
        assert_eq!(select("2", &two).unwrap().input, "B");
    }

    fn mk(p: &Path, files: &[(&str, &str)]) {
        for (f, v) in files {
            let q = p.join(f);
            std::fs::create_dir_all(q.parent().unwrap()).unwrap();
            std::fs::write(q, v).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn linux_sysfs_tree() {
        let root = std::env::temp_dir().join(format!("verityrf-digirig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sys = root.join("sys");
        // a hub 1-1 with the sound card on port 1 and the CP2102N on port 2
        mk(&sys.join("1-1"), &[("idVendor", "0424\n"), ("idProduct", "2412\n")]);
        mk(&sys.join("1-1.1"), &[("idVendor", "0d8c\n"), ("idProduct", "013c\n"), ("product", "USB PnP Sound Device\n"),
                                 ("1-1.1:1.0/sound/card3/id", "Device\n"),
                                 ("1-1.1:1.3/0003:0D8C:013C.000C/hidraw/hidraw4/dev", "243:4\n")]);
        mk(&sys.join("1-1.2"), &[("idVendor", "10c4\n"), ("idProduct", "ea60\n"),
                                 ("product", "CP2102N USB to UART Bridge Controller\n"),
                                 ("1-1.2:1.0/ttyUSB1/port_number", "0\n")]);
        // another serial adapter elsewhere
        mk(&sys.join("3-2"), &[("idVendor", "10c4\n"), ("idProduct", "ea60\n"), ("3-2:1.0/ttyUSB0/port_number", "0\n")]);
        let by_id = root.join("by-id");
        std::fs::create_dir_all(&by_id).unwrap();
        std::os::unix::fs::symlink("../../ttyUSB1", by_id.join("usb-Silicon_Labs_CP2102N-if00-port0")).unwrap();
        let (cards, uarts) = sysfs::scan(&sys, &by_id);
        assert_eq!(cards.len(), 1);
        assert_eq!((cards[0].parent.as_str(), cards[0].input.as_str(), cards[0].hid.as_str(), cards[0].note.as_str()),
                   ("1-1", "plughw:CARD=Device,DEV=0", "/dev/hidraw4", "ALSA card 3 \"Device\""));
        assert_eq!(uarts.len(), 2);
        let d = pair(cards, uarts);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].serial_port, by_id.join("usb-Silicon_Labs_CP2102N-if00-port0").display().to_string());
        assert_eq!(d[0].mixer, ["hw:CARD=Device"]);
        assert_eq!(d[0].location, "1-1");
        assert_eq!(sysfs::parent("2-1"), "usb2");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn pactl_names_of_a_card() {
        let text = "Source #53\n\tState: SUSPENDED\n\tName: alsa_output.usb-C-Media-00.analog-stereo.monitor\n\tProperties:\n\t\talsa.card = \"3\"\n\
                    Source #54\n\tName: alsa_input.usb-C-Media-00.mono-fallback\n\tProperties:\n\t\talsa.card = \"3\"\n\
                    Source #55\n\tName: alsa_input.pci-0000.analog-stereo\n\tProperties:\n\t\talsa.card = \"0\"\n";
        assert_eq!(pactl_card(text, 3), vec!["alsa_input.usb-C-Media-00.mono-fallback"]);
        assert!(pactl_card(text, 5).is_empty());
    }

    #[test]
    fn windows_ids_and_com_names() {
        assert_eq!(win_usb_id("USB\\VID_0D8C&PID_013C\\5&2B8D3A2&0&1"), Some((0x0d8c, 0x013c)));
        assert_eq!(win_usb_id("USB\\VID_10C4&PID_EA60\\0123ABCD"), Some((0x10c4, 0xea60)));
        assert_eq!(win_usb_id("USB\\VID_0D8C&PID_013C&MI_00\\6&1"), None);
        assert_eq!(win_usb_id("HID\\VID_0D8C&PID_013C&MI_03\\7&1"), None);
        assert_eq!(win_com("Silicon Labs CP210x USB to UART Bridge (COM5)"), Some("COM5".into()));
        assert_eq!(win_com("USB Serial Device (COM12)"), Some("COM12".into()));
        assert_eq!(win_com("CP2102N USB to UART Bridge Controller"), None);
    }

    #[test]
    fn macos_ioreg_tree() {
        let text = r#"+-o Root  <class IORegistryEntry, id 0x100000100, retain 26>
  +-o AppleT8103USBXHCI@01000000  <class AppleT8103USBXHCI, id 0x1000002a1>
    +-o USB2.0 Hub@01100000  <class IOUSBHostDevice, id 0x100000ab1>
    | {
    |   "USB Product Name" = "USB2.0 Hub"
    |   "idProduct" = 9234
    |   "idVendor" = 1060
    |   "locationID" = 17825792
    | }
    | +-o USB PnP Sound Device@01110000  <class IOUSBHostDevice, id 0x100000ab9>
    | | {
    | |   "USB Product Name" = "USB PnP Sound Device"
    | |   "idProduct" = 316
    | |   "idVendor" = 3468
    | |   "locationID" = 17891328
    | | }
    | +-o CP2102N USB to UART Bridge Controller@01120000  <class IOUSBHostDevice, id 0x100000ac2>
    |   {
    |     "USB Serial Number" = "0123abcd"
    |     "USB Product Name" = "CP2102N USB to UART Bridge Controller"
    |     "idProduct" = 60000
    |     "idVendor" = 4292
    |     "locationID" = 17956864
    |   }
"#;
        let devs = ioreg_parse(text);
        assert_eq!(devs.len(), 3);
        assert_eq!((devs[1].vid, devs[1].pid, devs[1].location), (0x0d8c, 0x013c, 0x0111_0000));
        assert_eq!(devs[2].serial, "0123abcd");
        assert_eq!(mac_parent(0x0111_0000), 0x0110_0000);
        assert_eq!(mac_parent(0x0110_0000), 0x0100_0000);
        let audio = vec![("source".to_string(), "MacBook Air Microphone".to_string()),
                         ("source".to_string(), "USB PnP Sound Device".to_string()),
                         ("sink".to_string(), "USB PnP Sound Device".to_string())];
        let ports = vec![("/dev/tty.usbserial-0123abcd".to_string(), "0123abcd".to_string()),
                         ("/dev/cu.usbserial-0123abcd".to_string(), "0123abcd".to_string())];
        let (c, u) = mac_parts(&devs, &audio, &ports);
        let d = pair(c, u);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].input.as_str(), d[0].serial_port.as_str(), d[0].cm108_device.as_str()),
                   ("USB PnP Sound Device", "/dev/cu.usbserial-0123abcd", "0d8c:013c"));
    }

    #[test]
    fn android_usb_devices() {
        use crate::usb::DeviceInfo;
        let devs = vec![
            DeviceInfo { vid: 0x0d8c, pid: 0x013c, path: "/dev/bus/usb/001/004".into(), product: "USB PnP Sound Device".into(),
                         class: 0, interfaces: vec![(1, 1, 0), (1, 2, 0), (1, 2, 0), (3, 0, 0)], permission: false, ..Default::default() },
            DeviceInfo { vid: 0x10c4, pid: 0xea60, path: "/dev/bus/usb/001/005".into(), product: "CP2102N USB to UART Bridge Controller".into(),
                         serial: "0123abcd".into(), interfaces: vec![(0xff, 0, 0)], permission: true, ..Default::default() },
        ];
        let ins = vec!["USB: USB PnP Sound Device".to_string()];
        let outs = vec!["USB: USB PnP Sound Device".to_string()];
        let (c, u) = usb_parts(&devs, &ins, &outs);
        let d = pair(c, u);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].input.as_str(), d[0].serial_port.as_str(), d[0].cm108_device.as_str()),
                   ("USB: USB PnP Sound Device", "usb:10c4:ea60/0123abcd", "usb:0d8c:013c"));
        // no USB audio device in the platform's list: no card
        let (c, _) = usb_parts(&devs, &[], &[]);
        assert!(c.is_empty());
    }
}
