//! PTT on a CM108 / CM119 family USB sound card's GPIO pin, through the chip's HID interface.
//!
//! The chip takes a 4-byte HID output report (sent with report id 0 in front): byte 0 is 0,
//! byte 1 the GPIO output levels, byte 2 the mask of pins driven as outputs, byte 3 is 0. GPIO
//! pin `n` (1-8) is bit `n - 1`. Keying sets the pin's bit in bytes 1 and 2; releasing clears
//! it in byte 1 and keeps it in byte 2 (the pin is driven low). Most interface boards wire PTT
//! to GPIO 3.
//!
//! Devices: Linux uses `/dev/hidrawN` (the USB id read from sysfs); Windows and macOS use the
//! platform HID API (`hidapi`, feature `cm108`); a `usb:VVVV:PPPP` name is the device driven
//! directly (the report sent as SET_REPORT, `crate::usb::hid`), the only way on Android, whose
//! USB devices the app's registered host lists. A device is named by its path, by its USB id
//! `VID:PID` (4-digit hex each), or left empty for the first CM108-family device found.

use std::io;

use serde::Serialize;

use crate::ptt::Ptt;

/// The GPIO pin used when none is named.
pub const DEFAULT_GPIO: u8 = 3;

/// USB ids (vendor, product) of CM108 / CM119 family chips and boards that copy their HID GPIO
/// interface.
pub const KNOWN_IDS: &[(u16, u16)] = &[
    (0x0d8c, 0x0008), (0x0d8c, 0x0009), (0x0d8c, 0x000a), (0x0d8c, 0x000b),
    (0x0d8c, 0x000c), (0x0d8c, 0x000d), (0x0d8c, 0x000e), (0x0d8c, 0x000f),
    (0x0d8c, 0x0012), (0x0d8c, 0x0013), (0x0d8c, 0x0139), (0x0d8c, 0x013a),
    (0x0d8c, 0x013c),
    (0x0c76, 0x1605), (0x0c76, 0x1607), (0x0c76, 0x160b),
    (0x1209, 0x7388),
];

/// Whether `(vid, pid)` is a CM108-family id.
pub fn is_known(vid: u16, pid: u16) -> bool {
    KNOWN_IDS.contains(&(vid, pid))
}

/// The output report (report id 0 first) that sets GPIO pin `gpio` (1-8) keyed or released.
pub fn report(gpio: u8, on: bool) -> [u8; 5] {
    let bit = 1u8 << (gpio.clamp(1, 8) - 1);
    [0, 0, if on { bit } else { 0 }, bit, 0]
}

/// How the device is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceSpec {
    /// The first CM108-family device found.
    First,
    /// A device path (`/dev/hidrawN`; on Windows and macOS the path the device list shows).
    Path(String),
    /// A USB id.
    Usb { vid: u16, pid: u16 },
}

fn hex4(s: &str) -> Option<u16> {
    (s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u16::from_str_radix(s, 16).ok())?
}

impl DeviceSpec {
    /// "" → First; `VID:PID` (hex) → Usb; anything else → Path. Text of the form `X:Y` where
    /// both parts are hex digits but not 4 each is refused.
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s.is_empty() {
            return Ok(Self::First);
        }
        if let Some((a, b)) = s.split_once(':') {
            let hexish = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_hexdigit());
            if hexish(a) && hexish(b) {
                return match (hex4(a), hex4(b)) {
                    (Some(vid), Some(pid)) => Ok(Self::Usb { vid, pid }),
                    _ => Err(format!("{s:?}: a USB id is VID:PID, 4 hex digits each (e.g. 0d8c:0012)")),
                };
            }
        }
        Ok(Self::Path(s.to_string()))
    }
}

/// Check a GPIO pin number.
pub fn check_gpio(gpio: u8) -> Result<(), String> {
    if (1..=8).contains(&gpio) { Ok(()) } else { Err(format!("GPIO {gpio} (1-8)")) }
}

/// A HID device seen on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HidDevice {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    /// The product name the device reports ("" when unknown).
    pub name: String,
    /// A CM108-family USB id.
    pub cm108: bool,
}

impl HidDevice {
    pub fn usb_id(&self) -> String {
        format!("{:04x}:{:04x}", self.vid, self.pid)
    }
}

/// Parse a sysfs uevent's `HID_ID=BUS:VVVVVVVV:PPPPPPPP` (hex) and `HID_NAME=` lines.
pub fn parse_uevent(text: &str) -> Option<(u16, u16, String)> {
    let mut id = None;
    let mut name = String::new();
    for l in text.lines() {
        if let Some(v) = l.strip_prefix("HID_ID=") {
            let mut f = v.split(':').skip(1).map(|h| u32::from_str_radix(h, 16).ok().and_then(|x| u16::try_from(x).ok()));
            id = match (f.next().flatten(), f.next().flatten()) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            };
        } else if let Some(v) = l.strip_prefix("HID_NAME=") {
            name = v.trim().to_string();
        }
    }
    id.map(|(a, b)| (a, b, name))
}

/// The hidraw devices under the sysfs root `sys` (normally `/sys`), with their nodes in `dev`
/// (normally `/dev`), in node order. Nodes whose uevent cannot be read are left out.
pub fn list_hidraw(sys: &std::path::Path, dev: &std::path::Path) -> Vec<HidDevice> {
    let Ok(rd) = std::fs::read_dir(sys.join("class/hidraw")) else { return Vec::new() };
    let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| n.starts_with("hidraw")).collect();
    let num = |n: &str| n["hidraw".len()..].parse::<u32>().unwrap_or(u32::MAX);
    names.sort_by(|a, b| num(a).cmp(&num(b)).then(a.cmp(b)));
    names.into_iter().filter_map(|n| {
        let t = std::fs::read_to_string(sys.join("class/hidraw").join(&n).join("device/uevent")).ok()?;
        let (vid, pid, name) = parse_uevent(&t)?;
        Some(HidDevice { path: dev.join(&n).display().to_string(), vid, pid, name, cm108: is_known(vid, pid) })
    }).collect()
}

/// The device path `spec` names among `devices`.
pub fn resolve(spec: &DeviceSpec, devices: &[HidDevice]) -> io::Result<String> {
    match spec {
        DeviceSpec::Path(p) => Ok(p.clone()),
        DeviceSpec::First => devices.iter().find(|d| d.cm108).map(|d| d.path.clone()).ok_or_else(|| {
            let seen = if devices.is_empty() {
                "no HID devices visible".to_string()
            } else {
                format!("HID devices seen: {}", devices.iter().map(|d| format!("{} {}", d.path, d.usb_id()))
                    .collect::<Vec<_>>().join(", "))
            };
            io::Error::new(io::ErrorKind::NotFound,
                           format!("no CM108/CM119 USB sound card found ({seen}); name one with ptt.cm108_device"))
        }),
        DeviceSpec::Usb { vid, pid } => {
            let m: Vec<&HidDevice> = devices.iter().filter(|d| d.vid == *vid && d.pid == *pid).collect();
            let id = format!("{vid:04x}:{pid:04x}");
            match m.len() {
                0 => Err(io::Error::new(io::ErrorKind::NotFound, format!("no HID device has USB id {id}"))),
                1 => Ok(m[0].path.clone()),
                _ => Err(io::Error::other(format!(
                    "USB id {id} matches {}; name one by its path in ptt.cm108_device",
                    m.iter().map(|d| d.path.as_str()).collect::<Vec<_>>().join(", ")))),
            }
        }
    }
}

/// The HID devices on this machine (CM108-family ones first); with a registered USB host
/// (Android) the USB devices with a HID interface, named `usb:...`.
pub fn devices() -> Vec<HidDevice> {
    let mut v = sys::list();
    if crate::usb::host_registered() {
        v.extend(crate::usb::list().into_iter().filter(|d| d.has_hid()).map(|d| HidDevice {
            path: d.name(), vid: d.vid, pid: d.pid,
            name: if d.product.is_empty() { d.manufacturer.clone() } else { d.product.clone() },
            cm108: is_known(d.vid, d.pid),
        }));
    }
    v.sort_by_key(|d| !d.cm108);
    v
}

/// A CM108 GPIO PTT. It releases the pin when opened and when dropped.
enum Dev {
    Sys(sys::Handle),
    Usb(crate::usb::hid::HidOut),
}

pub struct Cm108Ptt {
    dev: Dev,
    path: String,
    gpio: u8,
    pub lead: f64,
    pub tail: f64,
    keyed: bool,
}

impl Cm108Ptt {
    /// Open the device `device` (see `DeviceSpec::parse`) and release GPIO `gpio`.
    pub fn open(device: &str, gpio: u8, lead: f64, tail: f64) -> io::Result<Self> {
        check_gpio(gpio).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let spec = DeviceSpec::parse(device).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let path = match &spec {
            DeviceSpec::Path(p) => p.clone(),
            _ => resolve(&spec, &devices())?,
        };
        let dev = if crate::usb::is_usb_name(&path) {
            Dev::Usb(crate::usb::hid::HidOut::open(&path)?)
        } else {
            Dev::Sys(sys::Handle::open(&path)?)
        };
        let mut p = Self { dev, path, gpio, lead, tail, keyed: false };
        p.set(false)?;
        Ok(p)
    }

    pub fn path(&self) -> &str {
        &self.path
    }
}

impl Ptt for Cm108Ptt {
    fn set(&mut self, on: bool) -> io::Result<()> {
        match &mut self.dev {
            Dev::Sys(h) => h.write(&report(self.gpio, on))?,
            Dev::Usb(h) => h.send(&report(self.gpio, on))?,
        }
        self.keyed = on;
        Ok(())
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn describe(&self) -> String {
        format!("CM108 GPIO{} on {} (lead {:.3} s, tail {:.3} s)", self.gpio, self.path, self.lead, self.tail)
    }
    /// Unkeyed: the release report written again (the device took it); keyed: left alone.
    fn check(&mut self) -> io::Result<String> {
        if self.keyed {
            return Ok(format!("{}: GPIO{} keyed now (not touched)", self.path, self.gpio));
        }
        self.set(false)?;
        Ok(format!("{}: GPIO{} released (the device took the report)", self.path, self.gpio))
    }
}

impl Drop for Cm108Ptt {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

#[cfg(target_os = "linux")]
mod sys {
    use std::fs::{File, OpenOptions};
    use std::io::{self, Write};
    use std::path::Path;

    pub fn list() -> Vec<super::HidDevice> {
        super::list_hidraw(Path::new("/sys"), Path::new("/dev"))
    }

    pub struct Handle(File);

    impl Handle {
        pub fn open(path: &str) -> io::Result<Self> {
            match OpenOptions::new().write(true).open(path) {
                Ok(f) => Ok(Self(f)),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Err(io::Error::new(
                    e.kind(),
                    format!("{path}: permission denied (writing a hidraw node needs a udev rule \
                             giving your user access; see the README's PTT section)"))),
                Err(e) => Err(io::Error::new(e.kind(), format!("{path}: {e}"))),
            }
        }

        pub fn write(&mut self, report: &[u8]) -> io::Result<()> {
            let n = self.0.write(report)?;
            if n != report.len() {
                return Err(io::Error::other(format!("HID report: {n} of {} bytes written", report.len())));
            }
            Ok(())
        }
    }
}

#[cfg(all(not(target_os = "linux"), feature = "cm108", any(windows, target_os = "macos")))]
mod sys {
    use std::io;

    pub fn list() -> Vec<super::HidDevice> {
        let Ok(api) = hidapi::HidApi::new() else { return Vec::new() };
        let mut seen = std::collections::HashSet::new();
        api.device_list()
            .filter(|d| seen.insert(d.path().to_owned()))
            .map(|d| super::HidDevice {
                path: d.path().to_string_lossy().into_owned(),
                vid: d.vendor_id(),
                pid: d.product_id(),
                name: d.product_string().unwrap_or("").to_string(),
                cm108: super::is_known(d.vendor_id(), d.product_id()),
            })
            .collect()
    }

    pub struct Handle(hidapi::HidDevice);

    impl Handle {
        pub fn open(path: &str) -> io::Result<Self> {
            let api = hidapi::HidApi::new().map_err(|e| io::Error::other(format!("HID: {e}")))?;
            let c = std::ffi::CString::new(path).map_err(|_| io::Error::other("device path holds a NUL"))?;
            api.open_path(&c).map(Self).map_err(|e| io::Error::other(format!("{path}: {e}")))
        }

        pub fn write(&mut self, report: &[u8]) -> io::Result<()> {
            self.0.write(report).map(|_| ()).map_err(|e| io::Error::other(format!("HID report: {e}")))
        }
    }
}

#[cfg(not(any(target_os = "linux", all(feature = "cm108", any(windows, target_os = "macos")))))]
mod sys {
    use std::io;

    pub fn list() -> Vec<super::HidDevice> {
        Vec::new()
    }

    pub struct Handle;

    impl Handle {
        pub fn open(_: &str) -> io::Result<Self> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "CM108 GPIO PTT is not available in this build"))
        }

        pub fn write(&mut self, _: &[u8]) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "CM108 GPIO PTT is not available in this build"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn reports() {
        assert_eq!(report(3, true), [0, 0, 0x04, 0x04, 0]);
        assert_eq!(report(3, false), [0, 0, 0x00, 0x04, 0]);
        assert_eq!(report(1, true), [0, 0, 0x01, 0x01, 0]);
        assert_eq!(report(8, true), [0, 0, 0x80, 0x80, 0]);
        assert_eq!(report(8, false), [0, 0, 0, 0x80, 0]);
        for g in 1..=8u8 {
            let r = report(g, true);
            assert_eq!(r[2].count_ones(), 1);
            assert_eq!(r[2], r[3]);
        }
        assert!(check_gpio(0).is_err() && check_gpio(9).is_err() && check_gpio(1).is_ok() && check_gpio(8).is_ok());
    }

    #[test]
    fn device_specs() {
        assert_eq!(DeviceSpec::parse("").unwrap(), DeviceSpec::First);
        assert_eq!(DeviceSpec::parse("  ").unwrap(), DeviceSpec::First);
        assert_eq!(DeviceSpec::parse("/dev/hidraw2").unwrap(), DeviceSpec::Path("/dev/hidraw2".into()));
        assert_eq!(DeviceSpec::parse("0d8c:0012").unwrap(), DeviceSpec::Usb { vid: 0x0d8c, pid: 0x0012 });
        assert_eq!(DeviceSpec::parse("0D8C:013A").unwrap(), DeviceSpec::Usb { vid: 0x0d8c, pid: 0x013a });
        assert_eq!(DeviceSpec::parse("1209:7388").unwrap(), DeviceSpec::Usb { vid: 0x1209, pid: 0x7388 });
        for bad in ["d8c:0012", "0d8c:12", "00d8c:0012", "0d8c:00012"] {
            assert!(DeviceSpec::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(DeviceSpec::parse(r"\\?\hid#vid_0d8c&pid_0012#7&1").unwrap(),
                   DeviceSpec::Path(r"\\?\hid#vid_0d8c&pid_0012#7&1".into()));
        assert_eq!(DeviceSpec::parse("DevSrvsID:4294971234").unwrap(),
                   DeviceSpec::Path("DevSrvsID:4294971234".into()));
    }

    #[test]
    fn uevents() {
        let t = "DRIVER=hid-generic\nHID_ID=0003:00000D8C:00000012\nHID_NAME=C-Media Electronics Inc. USB Audio Device\n";
        assert_eq!(parse_uevent(t), Some((0x0d8c, 0x0012, "C-Media Electronics Inc. USB Audio Device".into())));
        assert_eq!(parse_uevent("HID_ID=0003:00001209:00007388\n"), Some((0x1209, 0x7388, String::new())));
        assert_eq!(parse_uevent("HID_ID=0003:00001209\n"), None);
        assert_eq!(parse_uevent("HID_ID=0003:0001FFFF:00007388\n"), None);
        assert_eq!(parse_uevent("DRIVER=x\n"), None);
    }

    /// A sysfs tree with hidraw nodes `(name, uevent)`.
    fn fake_sys(nodes: &[(&str, &str)]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("verityrf-cm108-{}-{}", std::process::id(),
                                                     N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&root);
        for (n, ev) in nodes {
            let d = root.join("class/hidraw").join(n).join("device");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("uevent"), ev).unwrap();
        }
        std::fs::create_dir_all(root.join("class/hidraw")).unwrap();
        root
    }

    fn ev(vid: u16, pid: u16, name: &str) -> String {
        format!("HID_ID=0003:{:08X}:{:08X}\nHID_NAME={name}\n", vid, pid)
    }

    #[test]
    fn lookup_in_a_fake_sysfs() {
        let kb = ev(0x046d, 0xc31c, "Keyboard");
        let cm = ev(0x0d8c, 0x0012, "USB Audio Device");
        let aioc = ev(0x1209, 0x7388, "All-In-One-Cable");
        let root = fake_sys(&[("hidraw10", &aioc), ("hidraw0", &kb), ("hidraw2", &cm), ("hidraw1", "DRIVER=x\n")]);
        let devs = list_hidraw(&root, Path::new("/dev"));
        let paths: Vec<&str> = devs.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(paths, ["/dev/hidraw0", "/dev/hidraw2", "/dev/hidraw10"]);
        assert_eq!(devs.iter().map(|d| d.cm108).collect::<Vec<_>>(), [false, true, true]);
        assert_eq!(devs[1].usb_id(), "0d8c:0012");
        assert_eq!(devs[1].name, "USB Audio Device");

        assert_eq!(resolve(&DeviceSpec::First, &devs).unwrap(), "/dev/hidraw2");
        assert_eq!(resolve(&DeviceSpec::Usb { vid: 0x1209, pid: 0x7388 }, &devs).unwrap(), "/dev/hidraw10");
        assert_eq!(resolve(&DeviceSpec::Path("/dev/hidraw7".into()), &devs).unwrap(), "/dev/hidraw7");
        let e = resolve(&DeviceSpec::Usb { vid: 0xffff, pid: 0xfffe }, &devs).unwrap_err();
        assert_eq!((e.kind(), e.to_string().as_str()), (io::ErrorKind::NotFound, "no HID device has USB id ffff:fffe"));

        let two = fake_sys(&[("hidraw3", &cm), ("hidraw5", &cm)]);
        let devs2 = list_hidraw(&two, Path::new("/dev"));
        let e = resolve(&DeviceSpec::Usb { vid: 0x0d8c, pid: 0x0012 }, &devs2).unwrap_err().to_string();
        assert_eq!(e, "USB id 0d8c:0012 matches /dev/hidraw3, /dev/hidraw5; name one by its path in ptt.cm108_device");
        assert_eq!(resolve(&DeviceSpec::First, &devs2).unwrap(), "/dev/hidraw3");

        let none = fake_sys(&[("hidraw0", &kb)]);
        let e = resolve(&DeviceSpec::First, &list_hidraw(&none, Path::new("/dev"))).unwrap_err().to_string();
        assert!(e.starts_with("no CM108/CM119 USB sound card found (HID devices seen: /dev/hidraw0 046d:c31c)"), "{e}");
        let empty = fake_sys(&[]);
        assert!(list_hidraw(&empty, Path::new("/dev")).is_empty());
        assert!(list_hidraw(&empty.join("absent"), Path::new("/dev")).is_empty());
        for r in [root, two, none, empty] {
            let _ = std::fs::remove_dir_all(r);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn writes_reports_to_the_node() {
        let p = std::env::temp_dir().join(format!("verityrf-cm108-node-{}", std::process::id()));
        std::fs::write(&p, b"").unwrap();
        let path = p.display().to_string();
        {
            let mut c = Cm108Ptt::open(&path, 4, 0.05, 0.02).unwrap();
            c.set(true).unwrap();
            c.set(false).unwrap();
            c.set(true).unwrap();
            assert!(c.describe().contains("GPIO4"));
        }
        let b = std::fs::read(&p).unwrap();
        let on = report(4, true);
        let off = report(4, false);
        assert_eq!(b, [off, on, off, on, off].concat(), "open releases, drop releases");
        assert!(Cm108Ptt::open(&path, 9, 0.0, 0.0).is_err());
        let _ = std::fs::remove_file(&p);
    }
}
