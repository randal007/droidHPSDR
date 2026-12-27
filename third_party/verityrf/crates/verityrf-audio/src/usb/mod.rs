//! USB devices reached directly (no kernel driver): a host lists the devices and opens one as a
//! [`Transport`] (control, bulk and interrupt transfers on its endpoints); drivers on top turn
//! a device into a serial port ([`serial`]: CDC-ACM, FTDI, CP210x, CH34x, PL2303) or send HID
//! output reports ([`hid`], the CM108 GPIO PTT).
//!
//! A device is named `usb:VVVV:PPPP` (vendor and product id, 4 hex digits each), optionally
//! with `/SERIAL` (its serial number) and `#N` (its Nth port, from 0, for a device with more
//! than one): `usb:1a86:7523`, `usb:0403:6010#1`.
//!
//! Hosts: on Android the app registers one ([`set_host`]) that lists devices through the
//! platform's USB service and opens them as a file descriptor (usbfs, [`usbfs`]); on Linux
//! [`linux_host`] lists `/sys/bus/usb/devices` and opens `/dev/bus/usb/BBB/DDD`. Elsewhere
//! there is none and a `usb:` name is refused.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

pub mod hid;
pub mod serial;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod usbfs;
#[cfg(test)]
pub mod fake;

/// The prefix of a USB device name.
pub const PREFIX: &str = "usb:";

/// A control transfer's setup fields (the length is the data's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
}

/// Request type: host to device, vendor, device.
pub const VENDOR_OUT: u8 = 0x40;
/// Request type: device to host, vendor, device.
pub const VENDOR_IN: u8 = 0xc0;
/// Request type: host to device, class, interface.
pub const CLASS_IFACE_OUT: u8 = 0x21;
/// Request type: host to device, vendor, interface.
pub const VENDOR_IFACE_OUT: u8 = 0x41;

/// An endpoint's transfer type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EpKind {
    Control,
    Isochronous,
    Bulk,
    Interrupt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Endpoint {
    /// The address, direction bit (0x80: IN) included.
    pub address: u8,
    pub kind: EpKind,
    pub max_packet: u16,
}

impl Endpoint {
    pub fn is_in(&self) -> bool {
        self.address & 0x80 != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Interface {
    pub number: u8,
    pub alt: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub endpoints: Vec<Endpoint>,
}

impl Interface {
    /// The first endpoint of `kind` in direction `input`.
    pub fn endpoint(&self, kind: EpKind, input: bool) -> Option<&Endpoint> {
        self.endpoints.iter().find(|e| e.kind == kind && e.is_in() == input)
    }
}

/// What the device descriptor and the first configuration say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Layout {
    pub vid: u16,
    pub pid: u16,
    pub class: u8,
    /// `bcdDevice`.
    pub release: u16,
    /// `bMaxPacketSize0`.
    pub max_packet0: u8,
    pub interfaces: Vec<Interface>,
}

impl Layout {
    /// Interfaces with alternate setting 0.
    pub fn main_interfaces(&self) -> impl Iterator<Item = &Interface> {
        self.interfaces.iter().filter(|i| i.alt == 0)
    }

    pub fn interface(&self, number: u8) -> Option<&Interface> {
        self.main_interfaces().find(|i| i.number == number)
    }
}

fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

/// Parse raw descriptors: the device descriptor followed by configuration descriptors (what
/// reading a usbfs node gives). Only the first configuration's interfaces are kept.
pub fn parse_descriptors(raw: &[u8]) -> io::Result<Layout> {
    let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, format!("USB descriptors: {what}"));
    if raw.len() < 18 || raw[1] != 1 || (raw[0] as usize) < 18 {
        return Err(bad("no device descriptor"));
    }
    let mut l = Layout { vid: le16(raw, 8), pid: le16(raw, 10), class: raw[4], release: le16(raw, 12),
                         max_packet0: raw[7], interfaces: Vec::new() };
    let mut i = raw[0] as usize;
    let mut configs = 0;
    while i + 2 <= raw.len() {
        let len = raw[i] as usize;
        if len < 2 || i + len > raw.len() {
            break;
        }
        let d = &raw[i..i + len];
        match d[1] {
            2 => {
                configs += 1;
                if configs > 1 {
                    break;
                }
            }
            4 if len >= 9 => l.interfaces.push(Interface { number: d[2], alt: d[3], class: d[5], subclass: d[6],
                                                           protocol: d[7], endpoints: Vec::new() }),
            5 if len >= 7 => {
                if let Some(it) = l.interfaces.last_mut() {
                    let kind = match d[3] & 3 {
                        0 => EpKind::Control,
                        1 => EpKind::Isochronous,
                        2 => EpKind::Bulk,
                        _ => EpKind::Interrupt,
                    };
                    it.endpoints.push(Endpoint { address: d[2], kind, max_packet: le16(d, 4) & 0x7ff });
                }
            }
            _ => {}
        }
        i += len;
    }
    if configs == 0 {
        return Err(bad("no configuration descriptor"));
    }
    Ok(l)
}

/// Bytes that arrive on an IN endpoint.
pub trait InPipe: Send {
    /// Bytes that came in, waiting up to `timeout` for some; Ok(0) when none came.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
}

/// An opened device: its descriptors and transfers. Transfers block up to their timeout; a
/// read that times out returns Ok(0).
pub trait Transport: Send + Sync {
    /// The device descriptor followed by the configuration descriptors.
    fn descriptors(&self) -> io::Result<Vec<u8>>;
    /// Claim interface `n` (a kernel driver bound to it is detached first).
    fn claim(&self, n: u8) -> io::Result<()>;
    fn release(&self, n: u8) -> io::Result<()>;
    fn control_out(&self, s: Setup, data: &[u8], timeout: Duration) -> io::Result<usize>;
    fn control_in(&self, s: Setup, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
    /// A bulk or interrupt OUT transfer to endpoint `ep`.
    fn write(&self, ep: u8, data: &[u8], timeout: Duration) -> io::Result<usize>;
    /// A bulk or interrupt IN transfer from endpoint `ep`.
    fn read(&self, ep: u8, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
    /// A stream of what arrives on IN endpoint `ep` (`kind` bulk or interrupt, `packet` its
    /// transfer size), with transfers kept queued so nothing is lost between reads.
    fn in_pipe(self: Arc<Self>, ep: u8, kind: EpKind, packet: usize) -> io::Result<Box<dyn InPipe>>;
}

/// A device a host sees.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DeviceInfo {
    pub vid: u16,
    pub pid: u16,
    /// The host's handle for it (Android: the device name; Linux: the usbfs node).
    pub path: String,
    pub product: String,
    pub manufacturer: String,
    pub serial: String,
    /// The device class and its interfaces' (class, subclass, protocol).
    pub class: u8,
    pub interfaces: Vec<(u8, u8, u8)>,
    /// The app may open it (Android: the user allowed it).
    pub permission: bool,
}

impl DeviceInfo {
    /// `usb:VVVV:PPPP`, with `/SERIAL` when it has one.
    pub fn name(&self) -> String {
        let mut s = format!("{PREFIX}{:04x}:{:04x}", self.vid, self.pid);
        if !self.serial.is_empty() {
            s.push('/');
            s.push_str(&self.serial);
        }
        s
    }

    /// What it is, for a picker: product, the driver that would serve it.
    pub fn describe(&self) -> String {
        let what = if self.product.is_empty() { self.manufacturer.clone() } else { self.product.clone() };
        let mut parts = vec![format!("USB {:04x}:{:04x}", self.vid, self.pid)];
        if !what.is_empty() {
            parts.push(what);
        }
        let kinds = self.kinds();
        if !kinds.is_empty() {
            parts.push(format!("({})", kinds.join(", ")));
        }
        if !self.permission {
            parts.push("[not yet allowed]".into());
        }
        parts.join(" ")
    }

    /// The drivers that fit: serial chip names and "CM108 GPIO".
    pub fn kinds(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if let Some(c) = serial::Chip::detect(self.vid, self.pid, &self.interfaces) {
            v.push(c.name());
        }
        if crate::cm108::is_known(self.vid, self.pid) && self.interfaces.iter().any(|i| i.0 == 3) {
            v.push("CM108 GPIO");
        }
        v
    }

    pub fn is_serial(&self) -> bool {
        serial::Chip::detect(self.vid, self.pid, &self.interfaces).is_some()
    }

    pub fn has_hid(&self) -> bool {
        self.interfaces.iter().any(|i| i.0 == 3)
    }
}

/// A parsed `usb:` name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    /// The port of a device with more than one (from 0).
    pub port: usize,
}

fn hex4(s: &str) -> Option<u16> {
    (s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u16::from_str_radix(s, 16).ok())?
}

/// Whether `s` names a USB device (`usb:...`).
pub fn is_usb_name(s: &str) -> bool {
    s.trim().get(..PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
}

impl Spec {
    /// `usb:VVVV:PPPP[/SERIAL][#N]`.
    pub fn parse(s: &str) -> Result<Spec, String> {
        let t = s.trim();
        if !is_usb_name(t) {
            return Err(format!("{t:?}: a USB device is usb:VVVV:PPPP"));
        }
        let mut rest = &t[PREFIX.len()..];
        let mut port = 0;
        if let Some((a, n)) = rest.rsplit_once('#') {
            port = n.parse().map_err(|_| format!("{t:?}: the port after # is a number"))?;
            rest = a;
        }
        let (ids, serial) = match rest.split_once('/') {
            Some((a, b)) => (a, Some(b.to_string()).filter(|x| !x.is_empty())),
            None => (rest, None),
        };
        let (v, p) = ids.split_once(':').ok_or_else(|| format!("{t:?}: a USB device is usb:VVVV:PPPP"))?;
        match (hex4(v), hex4(p)) {
            (Some(vid), Some(pid)) => Ok(Spec { vid, pid, serial, port }),
            _ => Err(format!("{t:?}: the USB id is VVVV:PPPP, 4 hex digits each (e.g. usb:1a86:7523)")),
        }
    }

    pub fn matches(&self, d: &DeviceInfo) -> bool {
        d.vid == self.vid && d.pid == self.pid && self.serial.as_ref().is_none_or(|s| *s == d.serial)
    }

    /// The device this names among `devices`: the only match, else an error that says why.
    pub fn find<'a>(&self, devices: &'a [DeviceInfo]) -> io::Result<&'a DeviceInfo> {
        let m: Vec<&DeviceInfo> = devices.iter().filter(|d| self.matches(d)).collect();
        let id = format!("{:04x}:{:04x}", self.vid, self.pid);
        match m.len() {
            0 => {
                let seen = if devices.is_empty() {
                    "no USB devices attached".to_string()
                } else {
                    format!("attached: {}", devices.iter().map(|d| d.describe()).collect::<Vec<_>>().join("; "))
                };
                Err(io::Error::new(io::ErrorKind::NotFound, format!("no USB device {id} ({seen})")))
            }
            1 => Ok(m[0]),
            _ => Err(io::Error::other(format!(
                "{} USB devices are {id}: name one by its serial number ({})", m.len(),
                m.iter().map(|d| d.name()).collect::<Vec<_>>().join(", ")))),
        }
    }
}

/// Lists and opens USB devices.
pub trait Host: Send + Sync {
    fn list(&self) -> Vec<DeviceInfo>;
    fn open(&self, d: &DeviceInfo) -> io::Result<Arc<dyn Transport>>;
}

static HOST: Mutex<Option<Arc<dyn Host>>> = Mutex::new(None);

/// Make `h` the host every `usb:` name goes through (the app's, on Android).
pub fn set_host(h: Arc<dyn Host>) {
    *HOST.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
}

/// Forget the registered host.
pub fn clear_host() {
    *HOST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The registered host, else this platform's own (Linux), else None.
pub fn host() -> Option<Arc<dyn Host>> {
    if let Some(h) = HOST.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(h);
    }
    #[cfg(target_os = "linux")]
    {
        Some(Arc::new(linux_host::SysfsHost) as Arc<dyn Host>)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Whether a host was registered (the platform's USB devices are reached only this way).
pub fn host_registered() -> bool {
    HOST.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// The devices the host sees (none without a host).
pub fn list() -> Vec<DeviceInfo> {
    host().map(|h| h.list()).unwrap_or_default()
}

/// Open the device `name` (`usb:...`): its info, layout and transport.
pub fn open(name: &str) -> io::Result<(DeviceInfo, Layout, Arc<dyn Transport>)> {
    let spec = Spec::parse(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let h = host().ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported,
                                                "USB devices by usb:VVVV:PPPP are not reachable on this platform"))?;
    let all = h.list();
    let d = spec.find(&all)?.clone();
    let t = h.open(&d)?;
    let layout = parse_descriptors(&t.descriptors()?)?;
    Ok((d, layout, t))
}

/// Desktop Linux: devices from sysfs, opened through usbfs (`/dev/bus/usb`; needs write
/// access to the node, e.g. a udev rule).
#[cfg(target_os = "linux")]
pub mod linux_host {
    use super::*;
    use std::path::Path;

    pub struct SysfsHost;

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
    }

    /// The devices under `sys` (normally `/sys/bus/usb/devices`), nodes under `dev`
    /// (normally `/dev/bus/usb`).
    pub fn list_in(sys: &Path, dev: &Path) -> Vec<DeviceInfo> {
        let Ok(rd) = std::fs::read_dir(sys) else { return Vec::new() };
        let mut v: Vec<DeviceInfo> = rd.flatten().filter_map(|e| {
            let p = e.path();
            let vid = u16::from_str_radix(&read(&p.join("idVendor")), 16).ok()?;
            let pid = u16::from_str_radix(&read(&p.join("idProduct")), 16).ok()?;
            let bus: u32 = read(&p.join("busnum")).parse().ok()?;
            let num: u32 = read(&p.join("devnum")).parse().ok()?;
            let node = dev.join(format!("{bus:03}/{num:03}"));
            let name = e.file_name().to_string_lossy().into_owned();
            let mut ifs: Vec<(u8, u8, u8)> = std::fs::read_dir(&p).ok()?.flatten()
                .filter(|x| x.file_name().to_string_lossy().starts_with(&format!("{name}:")))
                .filter_map(|x| {
                    let q = x.path();
                    let h = |f: &str| u8::from_str_radix(&read(&q.join(f)), 16).ok();
                    Some((h("bInterfaceClass")?, h("bInterfaceSubClass")?, h("bInterfaceProtocol")?))
                }).collect();
            ifs.sort();
            let permission = std::fs::OpenOptions::new().read(true).write(true).open(&node).is_ok();
            Some(DeviceInfo {
                vid, pid, path: node.display().to_string(), product: read(&p.join("product")),
                manufacturer: read(&p.join("manufacturer")), serial: read(&p.join("serial")),
                class: u8::from_str_radix(&read(&p.join("bDeviceClass")), 16).unwrap_or(0),
                interfaces: ifs, permission,
            })
        }).collect();
        v.sort_by(|a, b| a.path.cmp(&b.path));
        v
    }

    impl Host for SysfsHost {
        fn list(&self) -> Vec<DeviceInfo> {
            list_in(Path::new("/sys/bus/usb/devices"), Path::new("/dev/bus/usb"))
        }
        fn open(&self, d: &DeviceInfo) -> io::Result<Arc<dyn Transport>> {
            let f = std::fs::OpenOptions::new().read(true).write(true).open(&d.path)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e} (writing a usbfs node needs a udev rule giving your user access)", d.path)))?;
            Ok(Arc::new(usbfs::UsbFs::new(std::os::fd::OwnedFd::from(f), true)))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A device descriptor and one configuration: CDC-ACM comm (interrupt IN 0x83) and data
    /// (bulk 0x02 / 0x82), then a HID interface (interrupt IN 0x84).
    pub fn sample_descriptors() -> Vec<u8> {
        let mut v = vec![18, 1, 0x00, 0x02, 0xef, 0x02, 0x01, 64, 0x09, 0x12, 0x88, 0x73, 0x00, 0x01, 1, 2, 3, 1];
        let mut c = vec![9, 2, 0, 0, 3, 1, 0, 0x80, 50];
        c.extend([9, 4, 0, 0, 1, 2, 2, 1, 0]);
        c.extend([5, 0x24, 0, 0x10, 1]);
        c.extend([7, 5, 0x83, 3, 16, 0, 10]);
        c.extend([9, 4, 1, 0, 2, 0x0a, 0, 0, 0]);
        c.extend([7, 5, 0x02, 2, 64, 0, 0]);
        c.extend([7, 5, 0x82, 2, 64, 0, 0]);
        c.extend([9, 4, 2, 0, 1, 3, 0, 0, 0]);
        c.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, 40, 0]);
        c.extend([7, 5, 0x84, 3, 8, 0, 10]);
        let n = c.len() as u16;
        c[2..4].copy_from_slice(&n.to_le_bytes());
        v.extend(c);
        v
    }

    #[test]
    fn descriptors_parse() {
        let l = parse_descriptors(&sample_descriptors()).unwrap();
        assert_eq!((l.vid, l.pid, l.class, l.release, l.max_packet0), (0x1209, 0x7388, 0xef, 0x0100, 64));
        assert_eq!(l.interfaces.len(), 3);
        let data = l.interface(1).unwrap();
        assert_eq!(data.class, 0x0a);
        assert_eq!(data.endpoint(EpKind::Bulk, true).unwrap().address, 0x82);
        assert_eq!(data.endpoint(EpKind::Bulk, false).unwrap().address, 0x02);
        assert_eq!(l.interface(0).unwrap().endpoint(EpKind::Interrupt, true).unwrap().max_packet, 16);
        assert_eq!(l.interface(2).unwrap().class, 3);
        assert!(parse_descriptors(&[1, 2, 3]).is_err());
        assert!(parse_descriptors(&sample_descriptors()[..18]).is_err());
    }

    #[test]
    fn specs() {
        assert_eq!(Spec::parse("usb:1a86:7523").unwrap(), Spec { vid: 0x1a86, pid: 0x7523, serial: None, port: 0 });
        assert_eq!(Spec::parse(" USB:0403:6010/FT12AB#1 ").unwrap(),
                   Spec { vid: 0x0403, pid: 0x6010, serial: Some("FT12AB".into()), port: 1 });
        for bad in ["usb:", "usb:1a86", "usb:1a8:7523", "usb:1a86:7523#x", "/dev/ttyUSB0", "usb:zzzz:7523"] {
            assert!(Spec::parse(bad).is_err(), "{bad}");
        }
        assert!(is_usb_name("usb:1a86:7523") && !is_usb_name("/dev/ttyUSB0") && !is_usb_name("us"));
        let d = |serial: &str| DeviceInfo { vid: 0x1a86, pid: 0x7523, serial: serial.into(), path: serial.into(),
                                            interfaces: vec![(0xff, 1, 2)], permission: true, ..Default::default() };
        let one = [d("A")];
        let two = [d("A"), d("B")];
        assert_eq!(Spec::parse("usb:1a86:7523").unwrap().find(&one).unwrap().serial, "A");
        let e = Spec::parse("usb:1a86:7523").unwrap().find(&two).unwrap_err().to_string();
        assert!(e.contains("usb:1a86:7523/A") && e.contains("usb:1a86:7523/B"), "{e}");
        assert_eq!(Spec::parse("usb:1a86:7523/B").unwrap().find(&two).unwrap().serial, "B");
        let e = Spec::parse("usb:0d8c:0012").unwrap().find(&one).unwrap_err().to_string();
        assert!(e.contains("no USB device 0d8c:0012") && e.contains("1a86:7523"), "{e}");
        assert_eq!(d("A").name(), "usb:1a86:7523/A");
        assert_eq!(d("A").kinds(), vec!["CH34x"]);
        assert!(d("A").describe().starts_with("USB 1a86:7523 (CH34x)"), "{}", d("A").describe());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sysfs_listing() {
        let root = std::env::temp_dir().join(format!("verityrf-usb-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dev = root.join("1-2");
        std::fs::create_dir_all(dev.join("1-2:1.0")).unwrap();
        for (f, v) in [("idVendor", "1a86"), ("idProduct", "7523"), ("busnum", "1"), ("devnum", "7"),
                       ("product", "USB Serial"), ("bDeviceClass", "ff")] {
            std::fs::write(dev.join(f), format!("{v}\n")).unwrap();
        }
        for (f, v) in [("bInterfaceClass", "ff"), ("bInterfaceSubClass", "01"), ("bInterfaceProtocol", "02")] {
            std::fs::write(dev.join("1-2:1.0").join(f), v).unwrap();
        }
        std::fs::create_dir_all(root.join("usb1")).unwrap();
        let l = linux_host::list_in(&root, std::path::Path::new("/dev/bus/usb"));
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].vid, l[0].pid, l[0].path.as_str(), l[0].product.as_str()), (0x1a86, 0x7523, "/dev/bus/usb/001/007", "USB Serial"));
        assert_eq!(l[0].interfaces, vec![(0xff, 1, 2)]);
        assert!(l[0].is_serial());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A (tr)uSDX's CH340, a CM108 and serial PTT reached by `usb:` names through a
    /// registered host: the port opens, the radio answers a query, the PTT lines and the GPIO
    /// report go to the right devices.
    #[test]
    fn devices_by_name_through_a_host() {
        use super::fake::{FakeDevice, FakeHost};
        let _one = crate::ptt::tests::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let ch = super::serial::tests::descriptors(0x1a86, 0x7523, 8, &[(0xff, 1, &[(0x82, 2, 32), (0x02, 2, 32)])]);
        let cm = super::serial::tests::descriptors(0x0d8c, 0x0012, 8, &[(1, 1, &[]), (1, 2, &[]), (3, 0, &[(0x83, 3, 4)])]);
        let radio = FakeDevice::new(ch);
        let card = FakeDevice::new(cm);
        let info = |vid, pid, path: &str, ifs: Vec<(u8, u8, u8)>| DeviceInfo {
            vid, pid, path: path.into(), product: "x".into(), interfaces: ifs, permission: true, ..Default::default() };
        set_host(Arc::new(FakeHost(vec![
            (info(0x1a86, 0x7523, "/dev/bus/usb/001/002", vec![(0xff, 1, 2)]), radio.clone()),
            (info(0x0d8c, 0x0012, "/dev/bus/usb/001/003", vec![(1, 1, 0), (1, 2, 0), (3, 0, 0)]), card.clone()),
        ])));
        let ports = crate::trusdx::list_ports();
        assert_eq!(ports[0].0, "usb:1a86:7523");
        assert!(ports[0].1.contains("CH34x"), "{:?}", ports[0]);
        let hid = crate::cm108::devices();
        assert_eq!((hid[0].path.as_str(), hid[0].cm108), ("usb:0d8c:0012", true));

        let (mut rd, mut wr) = crate::trusdx::open_port("usb:1a86:7523").unwrap();
        // DTR set after the init, RTS clear
        assert_eq!(radio.controls().last().unwrap().0.value, 0xffdf);
        let r = radio.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            r.push_in(0x82, b"ID020;FA00014074000;MD2;");
        });
        let replies = crate::trusdx::query_wires(rd.as_mut(), wr.as_mut(), 1.0).unwrap();
        t.join().unwrap();
        assert_eq!(crate::trusdx::describe_replies(&replies).unwrap(), "ID 020, VFO A 14.074000 MHz, mode USB");
        assert_eq!(radio.written(0x02), b";UA0;;ID;FA;MD;IF;");
        drop((rd, wr));

        let mut p = crate::cm108::Cm108Ptt::open("", 3, 0.0, 0.0).unwrap();
        assert_eq!(p.path(), "usb:0d8c:0012");
        crate::ptt::Ptt::set(&mut p, true).unwrap();
        drop(p);
        let reports: Vec<Vec<u8>> = card.controls().into_iter().map(|c| c.1).collect();
        assert_eq!(reports, vec![vec![0, 0, 4, 0], vec![0, 4, 4, 0], vec![0, 0, 4, 0]]);

        radio.clear_events();
        let mut s = crate::ptt::SerialPtt::open("usb:1a86:7523", crate::ptt::SerialLine::Rts, false, 0.0, 0.0).unwrap();
        crate::ptt::Ptt::set(&mut s, true).unwrap();
        drop(s);
        let v: Vec<u16> = radio.controls().into_iter().filter(|c| c.0.request == 0xa4).map(|c| c.0.value).collect();
        assert_eq!(v, vec![0xffff, 0xffff, 0xffbf, 0xffff]);
        assert!(crate::ptt::SerialPtt::open("usb:1234:5678", crate::ptt::SerialLine::Rts, false, 0.0, 0.0).is_err());
        clear_host();
    }
}
