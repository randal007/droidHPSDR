//! USB serial adapters driven directly: CDC-ACM (class devices, the AIOC and many radios),
//! FTDI, Silicon Labs CP210x, WCH CH340/CH341 (the (tr)uSDX) and Prolific PL2303 (the older
//! H/HX types). A [`Port`] is opened at a given speed and [`Line`] (8N1 by default; 8N2 for
//! the 5-byte Yaesu CAT) with flow control off; its DTR and
//! RTS lines are set by [`Port::set_dtr`] / [`Port::set_rts`], and [`wires`] gives its two
//! sides as the byte streams the (tr)uSDX backend reads and writes ([`crate::trusdx::Wire`]):
//! writes go through a queue in front of the device so that the bytes not yet sent can be
//! counted and dropped, as a serial port's output buffer can.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::{DeviceInfo, EpKind, InPipe, Interface, Layout, Setup, Transport, CLASS_IFACE_OUT, VENDOR_IFACE_OUT,
            VENDOR_IN, VENDOR_OUT};
use crate::trusdx::{Wire, WireRead};

const T: Duration = Duration::from_millis(1000);

/// A serial character's parity bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Parity {
    #[default]
    None,
    Odd,
    Even,
    Mark,
    Space,
}

impl Parity {
    /// The CDC line coding's (and FTDI's, CP210x's) number for it.
    fn code(self) -> u8 {
        match self {
            Parity::None => 0,
            Parity::Odd => 1,
            Parity::Even => 2,
            Parity::Mark => 3,
            Parity::Space => 4,
        }
    }

    /// "none", "odd", "even", "mark", "space" (any case; Hamlib's names too).
    pub fn parse(s: &str) -> Option<Parity> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "" | "none" | "n" => Parity::None,
            "odd" | "o" => Parity::Odd,
            "even" | "e" => Parity::Even,
            "mark" | "m" => Parity::Mark,
            "space" | "s" => Parity::Space,
            _ => return None,
        })
    }
}

/// A port's character framing: data bits (5-8), stop bits (1 or 2), parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub data_bits: u8,
    pub stop_bits: u8,
    pub parity: Parity,
}

impl Default for Line {
    fn default() -> Self {
        Line { data_bits: 8, stop_bits: 1, parity: Parity::None }
    }
}

impl Line {
    pub const N81: Line = Line { data_bits: 8, stop_bits: 1, parity: Parity::None };
    pub const N82: Line = Line { data_bits: 8, stop_bits: 2, parity: Parity::None };

    fn check(&self) -> io::Result<()> {
        if !(5..=8).contains(&self.data_bits) || !(1..=2).contains(&self.stop_bits) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput,
                                      format!("{} data bits, {} stop bits: not a serial framing", self.data_bits, self.stop_bits)));
        }
        Ok(())
    }

    /// The CDC line coding's stop bits field (0: 1, 2: 2).
    fn cdc_stop(&self) -> u8 {
        if self.stop_bits == 2 { 2 } else { 0 }
    }

    /// The CH34x line control register.
    fn ch34x_lcr(&self) -> u16 {
        let mut lcr = 0xc0 | (self.data_bits - 5) as u16; // receive, transmit, data bits
        match self.parity {
            Parity::None => {}
            Parity::Odd => lcr |= 0x08,
            Parity::Even => lcr |= 0x18,
            Parity::Mark => lcr |= 0x28,
            Parity::Space => lcr |= 0x38,
        }
        if self.stop_bits == 2 {
            lcr |= 0x04;
        }
        lcr
    }

    /// "8N1", "8N2", "7E1".
    pub fn describe(&self) -> String {
        let p = match self.parity {
            Parity::None => 'N',
            Parity::Odd => 'O',
            Parity::Even => 'E',
            Parity::Mark => 'M',
            Parity::Space => 'S',
        };
        format!("{}{p}{}", self.data_bits, self.stop_bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    CdcAcm,
    Ftdi,
    Cp210x,
    Ch34x,
    Pl2303,
}

const CP210X: &[u16] = &[0xea60, 0xea61, 0xea63, 0xea70, 0xea71, 0xea7a, 0xea7b];
const CH34X: &[u16] = &[0x7523, 0x5523, 0x7522];
const PL2303: &[u16] = &[0x2303];

impl Chip {
    /// The driver for a device with these ids and interfaces ((class, subclass, protocol)
    /// each), if any.
    pub fn detect(vid: u16, pid: u16, interfaces: &[(u8, u8, u8)]) -> Option<Chip> {
        match vid {
            0x0403 => return Some(Chip::Ftdi),
            0x10c4 if CP210X.contains(&pid) => return Some(Chip::Cp210x),
            0x1a86 if CH34X.contains(&pid) => return Some(Chip::Ch34x),
            0x067b if PL2303.contains(&pid) => return Some(Chip::Pl2303),
            _ => {}
        }
        interfaces.iter().any(|i| (i.0 == 2 && i.1 == 2) || i.0 == 0x0a).then_some(Chip::CdcAcm)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Chip::CdcAcm => "CDC-ACM serial",
            Chip::Ftdi => "FTDI serial",
            Chip::Cp210x => "CP210x serial",
            Chip::Ch34x => "CH34x",
            Chip::Pl2303 => "PL2303 serial",
        }
    }
}

/// The FTDI divisor for `baud` on the 3 MHz base clock (value, high bits for the index).
pub fn ftdi_divisor(baud: u32) -> u32 {
    const FRAC: [u32; 8] = [0, 3, 2, 4, 1, 5, 6, 7];
    let d3 = (48_000_000 + baud) / (2 * baud);
    let mut d = (d3 >> 3) | (FRAC[(d3 & 7) as usize] << 14);
    if d == 1 {
        d = 0;
    } else if d == 0x4001 {
        d = 1;
    }
    d
}

/// The CH34x's two divisor register values for `baud`.
pub fn ch34x_divisor(baud: u32) -> io::Result<(u16, u16)> {
    let (mut factor, mut div): (u64, u64) = if baud == 921_600 {
        (0xf300, 7)
    } else {
        let mut f = 1_532_620_800u64 / baud.max(1) as u64;
        let mut d = 3u64;
        while f > 0xfff0 && d > 0 {
            f >>= 3;
            d -= 1;
        }
        if f > 0xfff0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{baud} baud is too slow for a CH34x")));
        }
        (0x10000 - f, d)
    };
    div |= 0x80;
    factor &= 0xffff;
    Ok((((factor & 0xff00) | div) as u16, (factor & 0xff) as u16))
}

/// A USB serial port.
pub struct Port {
    t: Arc<dyn Transport>,
    chip: Chip,
    /// The index control requests carry (the interface, or the FTDI port).
    index: u16,
    multi: bool,
    ep_in: u8,
    in_kind: EpKind,
    in_packet: usize,
    ep_out: u8,
    claimed: Vec<u8>,
    lines: Mutex<(bool, bool)>,
    name: String,
}

fn setup(request_type: u8, request: u8, value: u16, index: u16) -> Setup {
    Setup { request_type, request, value, index }
}

fn bulk_pair(i: &Interface) -> Option<(u8, EpKind, usize, u8)> {
    let inp = i.endpoint(EpKind::Bulk, true)?;
    let out = i.endpoint(EpKind::Bulk, false)?;
    Some((inp.address, EpKind::Bulk, inp.max_packet.max(8) as usize, out.address))
}

impl Port {
    /// Open the serial device `name` (`usb:...`) at `baud`, 8N1.
    pub fn open(name: &str, baud: u32) -> io::Result<Port> {
        Port::open_line(name, baud, Line::N81)
    }

    /// Open the serial device `name` (`usb:...`) at `baud` with framing `line`.
    pub fn open_line(name: &str, baud: u32, line: Line) -> io::Result<Port> {
        let spec = super::Spec::parse(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let (info, layout, t) = super::open(name)?;
        Port::on_line(&info, &layout, t, spec.port, baud, line)
    }

    /// Port `port` of the opened device `t` at `baud`, 8N1.
    pub fn on(info: &DeviceInfo, layout: &Layout, t: Arc<dyn Transport>, port: usize, baud: u32) -> io::Result<Port> {
        Port::on_line(info, layout, t, port, baud, Line::N81)
    }

    /// Port `port` of the opened device `t` at `baud` with framing `line`.
    pub fn on_line(info: &DeviceInfo, layout: &Layout, t: Arc<dyn Transport>, port: usize, baud: u32, line: Line)
                   -> io::Result<Port> {
        line.check()?;
        let ifs: Vec<(u8, u8, u8)> = layout.main_interfaces().map(|i| (i.class, i.subclass, i.protocol)).collect();
        let chip = Chip::detect(layout.vid, layout.pid, &ifs).ok_or_else(|| io::Error::new(
            io::ErrorKind::Unsupported, format!("{}: not a USB serial device this app drives", info.describe())))?;
        let nope = |what: &str| io::Error::new(io::ErrorKind::NotFound, format!("{}: {what}", info.describe()));
        let main: Vec<&Interface> = layout.main_interfaces().collect();
        let mut claim = Vec::new();
        let (index, ends, multi) = match chip {
            Chip::CdcAcm => {
                let comms: Vec<&&Interface> = main.iter().filter(|i| i.class == 2 && i.subclass == 2).collect();
                let datas: Vec<&&Interface> = main.iter().filter(|i| i.class == 0x0a).collect();
                let (comm, data) = if comms.is_empty() {
                    (None, *datas.get(port).ok_or_else(|| nope(&format!("no data interface {port}")))?)
                } else {
                    let c = *comms.get(port).ok_or_else(|| nope(&format!("no serial port {port}")))?;
                    let d = datas.iter().find(|d| d.number > c.number).or(datas.first())
                        .ok_or_else(|| nope("no data interface"))?;
                    (Some(c), *d)
                };
                if let Some(c) = comm {
                    claim.push(c.number);
                }
                claim.push(data.number);
                let ends = bulk_pair(data).ok_or_else(|| nope("no bulk endpoints"))?;
                (comm.map_or(0, |c| c.number) as u16, ends, false)
            }
            Chip::Ftdi => {
                let i = *main.get(port).ok_or_else(|| nope(&format!("no port {port}")))?;
                claim.push(i.number);
                let ends = bulk_pair(i).ok_or_else(|| nope("no bulk endpoints"))?;
                (port as u16 + 1, ends, main.len() > 1)
            }
            Chip::Cp210x => {
                let i = *main.get(port).ok_or_else(|| nope(&format!("no port {port}")))?;
                claim.push(i.number);
                let ends = bulk_pair(i).ok_or_else(|| nope("no bulk endpoints"))?;
                (i.number as u16, ends, false)
            }
            Chip::Ch34x | Chip::Pl2303 => {
                let i = main.iter().find(|i| bulk_pair(i).is_some()).ok_or_else(|| nope("no bulk endpoints"))?;
                claim.push(i.number);
                (0, bulk_pair(i).unwrap(), false)
            }
        };
        for &n in &claim {
            t.claim(n)?;
        }
        let p = Port { t, chip, index, multi, ep_in: ends.0, in_kind: ends.1, in_packet: ends.2, ep_out: ends.3,
                       claimed: claim, lines: Mutex::new((false, false)), name: info.name() };
        p.init(layout, baud, line)?;
        log::info!("usb serial: {} ({}) at {baud} baud {}", info.describe(), chip.name(), line.describe());
        Ok(p)
    }

    pub fn chip(&self) -> Chip {
        self.chip
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn out(&self, rt: u8, req: u8, value: u16, index: u16, data: &[u8]) -> io::Result<()> {
        self.t.control_out(setup(rt, req, value, index), data, T)
            .map(|_| ())
            .map_err(|e| io::Error::new(e.kind(), format!("{}: control {req:#04x}: {e}", self.name)))
    }

    fn vin(&self, req: u8, value: u16, index: u16, len: usize) -> io::Result<Vec<u8>> {
        let mut b = vec![0u8; len];
        let n = self.t.control_in(setup(VENDOR_IN, req, value, index), &mut b, T)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: control {req:#04x}: {e}", self.name)))?;
        b.truncate(n);
        Ok(b)
    }

    fn line_coding(&self, baud: u32, line: Line) -> io::Result<()> {
        let mut d = baud.to_le_bytes().to_vec();
        d.extend([line.cdc_stop(), line.parity.code(), line.data_bits]);
        self.out(CLASS_IFACE_OUT, 0x20, 0, self.index, &d)
    }

    fn init(&self, layout: &Layout, baud: u32, line: Line) -> io::Result<()> {
        // FTDI SET_DATA and CP210x SET_LINE_CTL: data bits, parity and stop bits in one value
        let framing = |stop_shift: u16, parity_shift: u16, bits_shift: u16| {
            ((line.data_bits as u16) << bits_shift) | ((line.parity.code() as u16) << parity_shift)
                | ((line.cdc_stop() as u16) << stop_shift)
        };
        match self.chip {
            Chip::CdcAcm => self.line_coding(baud, line)?,
            Chip::Ftdi => {
                let i = self.index;
                self.out(VENDOR_OUT, 0, 0, i, &[])?; // reset
                self.out(VENDOR_OUT, 4, framing(11, 8, 0), i, &[])?; // data bits, parity, stop bits
                self.out(VENDOR_OUT, 2, 0, i, &[])?; // no flow control
                self.out(VENDOR_OUT, 9, 1, i, &[])?; // latency timer 1 ms
                let d = ftdi_divisor(baud);
                let bi = if self.multi { (((d >> 16) as u16) << 8) | i } else { (d >> 16) as u16 };
                self.out(VENDOR_OUT, 3, d as u16, bi, &[])?;
            }
            Chip::Cp210x => {
                let i = self.index;
                self.out(VENDOR_IFACE_OUT, 0x00, 1, i, &[])?; // interface enable
                self.out(VENDOR_IFACE_OUT, 0x1e, 0, i, &baud.to_le_bytes())?; // baud rate
                self.out(VENDOR_IFACE_OUT, 0x03, framing(0, 4, 8), i, &[])?; // data bits, parity, stop bits
            }
            Chip::Ch34x => {
                let _ = self.vin(0x5f, 0, 0, 2)?;
                self.out(VENDOR_OUT, 0xa1, 0, 0, &[])?;
                self.ch34x_baud(baud)?;
                let _ = self.vin(0x95, 0x2518, 0, 2)?;
                self.out(VENDOR_OUT, 0x9a, 0x2518, line.ch34x_lcr(), &[])?; // receive, transmit, framing
                let _ = self.vin(0x95, 0x0706, 0, 2)?;
                self.out(VENDOR_OUT, 0xa1, 0x501f, 0xd90a, &[])?;
                self.ch34x_baud(baud)?;
            }
            Chip::Pl2303 => {
                let hx = layout.max_packet0 == 64;
                let vin = |v: u16| self.vin(1, v, 0, 1).map(|_| ());
                let vout = |v: u16, i: u16| self.out(VENDOR_OUT, 1, v, i, &[]);
                vin(0x8484)?;
                vout(0x0404, 0)?;
                vin(0x8484)?;
                vin(0x8383)?;
                vin(0x8484)?;
                vout(0x0404, 1)?;
                vin(0x8484)?;
                vin(0x8383)?;
                vout(0, 1)?;
                vout(1, 0)?;
                vout(2, if hx { 0x44 } else { 0x24 })?;
                self.line_coding(baud, line)?;
            }
        }
        self.apply_lines(false, false)
    }

    fn ch34x_baud(&self, baud: u32) -> io::Result<()> {
        let (a, b) = ch34x_divisor(baud)?;
        self.out(VENDOR_OUT, 0x9a, 0x1312, a, &[])?;
        self.out(VENDOR_OUT, 0x9a, 0x0f2c, b, &[])
    }

    fn apply_lines(&self, dtr: bool, rts: bool) -> io::Result<()> {
        match self.chip {
            Chip::CdcAcm | Chip::Pl2303 => {
                self.out(CLASS_IFACE_OUT, 0x22, u16::from(dtr) | (u16::from(rts) << 1), self.index, &[])
            }
            Chip::Ftdi => {
                self.out(VENDOR_OUT, 1, 0x0100 | u16::from(dtr), self.index, &[])?;
                self.out(VENDOR_OUT, 1, 0x0200 | (u16::from(rts) << 1), self.index, &[])
            }
            Chip::Cp210x => self.out(VENDOR_IFACE_OUT, 0x07, 0x0300 | u16::from(dtr) | (u16::from(rts) << 1), self.index, &[]),
            Chip::Ch34x => {
                let bits = (if dtr { 0x20 } else { 0 }) | (if rts { 0x40 } else { 0 });
                self.out(VENDOR_OUT, 0xa4, !bits & 0xffff, 0, &[])
            }
        }
    }

    pub fn set_dtr(&self, on: bool) -> io::Result<()> {
        let mut l = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        self.apply_lines(on, l.1)?;
        l.0 = on;
        Ok(())
    }

    pub fn set_rts(&self, on: bool) -> io::Result<()> {
        let mut l = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        self.apply_lines(l.0, on)?;
        l.1 = on;
        Ok(())
    }

    /// Write `data` (blocks until the device has taken it); the bytes taken.
    pub fn write(&self, data: &[u8]) -> io::Result<usize> {
        self.t.write(self.ep_out, data, T)
    }

    /// What the device sends.
    pub fn reader(&self) -> io::Result<Box<dyn InPipe>> {
        let p = self.t.clone().in_pipe(self.ep_in, self.in_kind, self.in_packet)?;
        Ok(if self.chip == Chip::Ftdi {
            Box::new(FtdiPipe { inner: p, packet: self.in_packet, buf: vec![0; self.in_packet], left: VecDeque::new() })
        } else {
            p
        })
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        for &n in &self.claimed {
            let _ = self.t.release(n);
        }
    }
}

/// FTDI chips put two status bytes in front of every packet they send.
struct FtdiPipe {
    inner: Box<dyn InPipe>,
    packet: usize,
    buf: Vec<u8>,
    left: VecDeque<u8>,
}

impl InPipe for FtdiPipe {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        if self.left.is_empty() {
            let n = self.inner.read(&mut self.buf, timeout)?;
            for c in self.buf[..n].chunks(self.packet) {
                self.left.extend(c.iter().skip(2));
            }
        }
        let n = self.left.len().min(buf.len());
        for (i, b) in self.left.drain(..n).enumerate() {
            buf[i] = b;
        }
        Ok(n)
    }
}

/// The receive side of a USB serial port.
pub struct UsbRead(pub Box<dyn InPipe>);

impl WireRead for UsbRead {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf, Duration::from_millis(20))
    }
}

/// Bytes handed to the device at a time by the writer.
pub const WRITE_PIECE: usize = 64;

struct Queue {
    buf: VecDeque<u8>,
    inflight: usize,
    failed: Option<String>,
    closed: bool,
}

struct Shared {
    q: Mutex<Queue>,
    cv: Condvar,
}

/// The transmit side of a USB serial port: written bytes wait in a queue that a thread of its
/// own hands to the device [`WRITE_PIECE`] bytes at a time.
pub struct UsbWrite {
    s: Arc<Shared>,
}

impl UsbWrite {
    pub fn new(port: Arc<Port>) -> io::Result<UsbWrite> {
        let s = Arc::new(Shared { q: Mutex::new(Queue { buf: VecDeque::new(), inflight: 0, failed: None, closed: false }),
                                  cv: Condvar::new() });
        let sh = s.clone();
        std::thread::Builder::new().name("verityrf-usb-out".into()).spawn(move || {
            let mut piece = Vec::with_capacity(WRITE_PIECE);
            loop {
                {
                    let mut q = sh.q.lock().unwrap_or_else(|e| e.into_inner());
                    while q.buf.is_empty() && !q.closed {
                        q = sh.cv.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                    if q.closed {
                        return;
                    }
                    let n = q.buf.len().min(WRITE_PIECE);
                    piece.clear();
                    piece.extend(q.buf.drain(..n));
                    q.inflight = n;
                }
                let r = port.write(&piece);
                let mut q = sh.q.lock().unwrap_or_else(|e| e.into_inner());
                q.inflight = 0;
                match r {
                    Ok(n) if n < piece.len() => {
                        for &b in piece[n..].iter().rev() {
                            q.buf.push_front(b);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        q.failed = Some(e.to_string());
                        q.buf.clear();
                    }
                }
                sh.cv.notify_all();
            }
        })?;
        Ok(UsbWrite { s })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.s.q.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Wire for UsbWrite {
    fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
        let mut q = self.lock();
        if let Some(e) = &q.failed {
            return Err(io::Error::other(e.clone()));
        }
        q.buf.extend(b);
        drop(q);
        self.s.cv.notify_all();
        Ok(())
    }
    fn queued(&mut self) -> io::Result<usize> {
        let q = self.lock();
        if let Some(e) = &q.failed {
            return Err(io::Error::other(e.clone()));
        }
        Ok(q.buf.len() + q.inflight)
    }
    fn clear(&mut self) -> io::Result<()> {
        self.lock().buf.clear();
        Ok(())
    }
}

impl Drop for UsbWrite {
    fn drop(&mut self) {
        self.lock().closed = true;
        self.s.cv.notify_all();
    }
}

/// The port's two sides as byte streams.
pub fn wires(port: Arc<Port>) -> io::Result<(Box<dyn WireRead>, Box<dyn Wire>)> {
    let r = port.reader()?;
    Ok((Box::new(UsbRead(r)), Box::new(UsbWrite::new(port)?)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::fake::{Event, FakeDevice};
    use super::super::{parse_descriptors, Setup};
    use super::*;

    /// Device descriptor (`vid:pid`, max packet 0 `mp0`) and one configuration whose
    /// interfaces are given as (class, subclass, endpoints (address, attributes, max packet)).
    pub fn descriptors(vid: u16, pid: u16, mp0: u8, ifs: &[(u8, u8, &[(u8, u8, u16)])]) -> Vec<u8> {
        let mut v = vec![18, 1, 0x10, 0x01, 0, 0, 0, mp0];
        v.extend(vid.to_le_bytes());
        v.extend(pid.to_le_bytes());
        v.extend([0x00, 0x04, 1, 2, 3, 1]);
        let mut c = vec![9, 2, 0, 0, ifs.len() as u8, 1, 0, 0x80, 50];
        for (n, (class, sub, eps)) in ifs.iter().enumerate() {
            c.extend([9, 4, n as u8, 0, eps.len() as u8, *class, *sub, 0, 0]);
            for (a, at, mp) in eps.iter() {
                c.extend([7, 5, *a, *at]);
                c.extend(mp.to_le_bytes());
                c.push(0);
            }
        }
        let n = c.len() as u16;
        c[2..4].copy_from_slice(&n.to_le_bytes());
        v.extend(c);
        v
    }

    const BULK: &[(u8, u8, u16)] = &[(0x82, 2, 32), (0x02, 2, 32)];

    fn open(raw: Vec<u8>, port: usize, baud: u32) -> (Arc<FakeDevice>, io::Result<Port>) {
        let dev = FakeDevice::new(raw.clone());
        let l = parse_descriptors(&raw).unwrap();
        let info = DeviceInfo { vid: l.vid, pid: l.pid, path: "fake".into(), permission: true, ..Default::default() };
        let p = Port::on(&info, &l, dev.clone(), port, baud);
        (dev, p)
    }

    fn s(rt: u8, req: u8, value: u16, index: u16) -> Setup {
        Setup { request_type: rt, request: req, value, index }
    }

    #[test]
    fn detection() {
        assert_eq!(Chip::detect(0x1a86, 0x7523, &[(0xff, 1, 2)]), Some(Chip::Ch34x));
        assert_eq!(Chip::detect(0x0403, 0x6001, &[(0xff, 0xff, 0xff)]), Some(Chip::Ftdi));
        assert_eq!(Chip::detect(0x10c4, 0xea60, &[(0xff, 0, 0)]), Some(Chip::Cp210x));
        assert_eq!(Chip::detect(0x067b, 0x2303, &[(0xff, 0, 0)]), Some(Chip::Pl2303));
        assert_eq!(Chip::detect(0x1209, 0x7388, &[(1, 1, 0), (2, 2, 1), (0x0a, 0, 0), (3, 0, 0)]), Some(Chip::CdcAcm));
        assert_eq!(Chip::detect(0x0d8c, 0x0012, &[(1, 1, 0), (1, 2, 0), (3, 0, 0)]), None);
    }

    #[test]
    fn divisors() {
        assert_eq!(ch34x_divisor(115_200).unwrap(), (0xcc83, 0x08));
        assert_eq!(ch34x_divisor(9600).unwrap(), (0xb282, 0x0c));
        assert_eq!(ch34x_divisor(921_600).unwrap(), (0xf387, 0x00));
        assert!(ch34x_divisor(10).is_err());
        assert_eq!(ftdi_divisor(115_200), 26);
        assert_eq!(ftdi_divisor(9600), 0x4138);
        assert_eq!(ftdi_divisor(3_000_000), 0);
        assert_eq!(ftdi_divisor(2_000_000), 1);
    }

    #[test]
    fn ch34x_init_and_lines() {
        let (dev, p) = open(descriptors(0x1a86, 0x7523, 8, &[(0xff, 1, &[(0x82, 2, 32), (0x02, 2, 32), (0x81, 3, 8)])]), 0, 115_200);
        let p = p.unwrap();
        assert_eq!(p.chip(), Chip::Ch34x);
        assert_eq!(p.name(), "usb:1a86:7523");
        let c: Vec<Setup> = dev.controls().into_iter().map(|c| c.0).collect();
        assert_eq!(c, vec![
            s(0xc0, 0x5f, 0, 0), s(0x40, 0xa1, 0, 0), s(0x40, 0x9a, 0x1312, 0xcc83), s(0x40, 0x9a, 0x0f2c, 0x08),
            s(0xc0, 0x95, 0x2518, 0), s(0x40, 0x9a, 0x2518, 0xc3), s(0xc0, 0x95, 0x0706, 0),
            s(0x40, 0xa1, 0x501f, 0xd90a), s(0x40, 0x9a, 0x1312, 0xcc83), s(0x40, 0x9a, 0x0f2c, 0x08),
            s(0x40, 0xa4, 0xffff, 0),
        ]);
        assert_eq!(dev.events()[0], Event::Claim(0));
        dev.clear_events();
        p.set_dtr(true).unwrap();
        p.set_rts(true).unwrap();
        p.set_dtr(false).unwrap();
        let v: Vec<u16> = dev.controls().into_iter().map(|c| c.0.value).collect();
        assert_eq!(v, vec![0xffdf, 0xff9f, 0xffbf]);
        dev.clear_events();
        drop(p);
        assert_eq!(dev.events(), vec![Event::Release(0)]);
    }

    #[test]
    fn cdc_acm_line_coding_and_lines() {
        // an AIOC-like device: audio, CDC comm + data, HID
        let raw = descriptors(0x1209, 0x7388, 64, &[(1, 1, &[]), (2, 2, &[(0x83, 3, 16)]), (0x0a, 0, &[(0x02, 2, 64), (0x82, 2, 64)]), (3, 0, &[(0x84, 3, 8)])]);
        let (dev, p) = open(raw, 0, 115_200);
        let p = p.unwrap();
        assert_eq!(p.chip(), Chip::CdcAcm);
        assert_eq!(dev.events()[..2], [Event::Claim(1), Event::Claim(2)]);
        let c = dev.controls();
        assert_eq!(c[0], (s(0x21, 0x20, 0, 1), vec![0x00, 0xc2, 0x01, 0x00, 0, 0, 8]));
        assert_eq!(c[1].0, s(0x21, 0x22, 0, 1));
        p.set_rts(true).unwrap();
        p.set_dtr(true).unwrap();
        let v: Vec<u16> = dev.controls().into_iter().skip(2).map(|c| c.0.value).collect();
        assert_eq!(v, vec![2, 3]);
        assert!(open(descriptors(0x1209, 0x7388, 64, &[(2, 2, &[]), (0x0a, 0, &[(0x02, 2, 64), (0x82, 2, 64)])]), 1, 9600).1.is_err());
    }

    #[test]
    fn ftdi_strips_status_bytes() {
        let (dev, p) = open(descriptors(0x0403, 0x6001, 8, &[(0xff, 0xff, &[(0x81, 2, 64), (0x02, 2, 64)])]), 0, 115_200);
        let p = p.unwrap();
        let c: Vec<Setup> = dev.controls().into_iter().map(|c| c.0).collect();
        assert_eq!(&c[..5], &[s(0x40, 0, 0, 1), s(0x40, 4, 8, 1), s(0x40, 2, 0, 1), s(0x40, 9, 1, 1), s(0x40, 3, 26, 0)]);
        assert_eq!(&c[5..], &[s(0x40, 1, 0x0100, 1), s(0x40, 1, 0x0200, 1)]);
        let mut r = p.reader().unwrap();
        let mut pk = vec![0x31, 0x60];
        pk.extend(b"hello");
        dev.push_in(0x81, &pk);
        dev.push_in(0x81, &[0x31, 0x60]);
        let mut big = vec![0x31, 0x60];
        big.extend([7u8; 62]);
        big.extend([0x31, 0x60, 8, 9]);
        dev.push_in(0x81, &big);
        let mut got: Vec<u8> = Vec::new();
        let mut b = [0u8; 256];
        for _ in 0..4 {
            let n = r.read(&mut b, Duration::from_millis(20)).unwrap();
            got.extend(&b[..n]);
        }
        let mut want = b"hello".to_vec();
        want.extend([7u8; 62]);
        want.extend([8, 9]);
        assert_eq!(got, want);
    }

    #[test]
    fn cp210x_and_pl2303_init() {
        let (dev, p) = open(descriptors(0x10c4, 0xea60, 64, &[(0xff, 0, BULK)]), 0, 115_200);
        p.unwrap().set_rts(true).unwrap();
        let c = dev.controls();
        assert_eq!(c[0].0, s(0x41, 0x00, 1, 0));
        assert_eq!(c[1], (s(0x41, 0x1e, 0, 0), 115_200u32.to_le_bytes().to_vec()));
        assert_eq!(c[2].0, s(0x41, 0x03, 0x0800, 0));
        assert_eq!(c.last().unwrap().0, s(0x41, 0x07, 0x0302, 0));
        let (dev, p) = open(descriptors(0x067b, 0x2303, 64, &[(0xff, 0, &[(0x81, 3, 10), (0x02, 2, 64), (0x83, 2, 64)])]), 0, 115_200);
        p.unwrap().set_dtr(true).unwrap();
        let c = dev.controls();
        assert_eq!(c.len(), 11 + 1 + 1 + 1);
        assert_eq!(c[10].0, s(0x40, 1, 2, 0x44));
        assert_eq!(c[11], (s(0x21, 0x20, 0, 0), vec![0x00, 0xc2, 0x01, 0x00, 0, 0, 8]));
        assert_eq!(c[13].0, s(0x21, 0x22, 1, 0));
        assert!(open(descriptors(0x0d8c, 0x0012, 8, &[(1, 1, &[]), (3, 0, &[(0x83, 3, 4)])]), 0, 9600).1.is_err());
    }

    #[test]
    fn framing_8n2_and_parity_on_every_chip() {
        let open_l = |raw: Vec<u8>, line: Line| {
            let dev = FakeDevice::new(raw.clone());
            let l = parse_descriptors(&raw).unwrap();
            let info = DeviceInfo { vid: l.vid, pid: l.pid, path: "fake".into(), permission: true, ..Default::default() };
            let p = Port::on_line(&info, &l, dev.clone(), 0, 9600, line).unwrap();
            (dev, p)
        };
        // CP210x SET_LINE_CTL: stop bits 0-3, parity 4-7, data bits 8-15
        let (dev, _p) = open_l(descriptors(0x10c4, 0xea60, 64, &[(0xff, 0, BULK)]), Line::N82);
        assert_eq!(dev.controls()[2].0, s(0x41, 0x03, 0x0802, 0));
        let (dev, _p) = open_l(descriptors(0x10c4, 0xea60, 64, &[(0xff, 0, BULK)]),
                               Line { data_bits: 7, stop_bits: 1, parity: Parity::Even });
        assert_eq!(dev.controls()[2].0, s(0x41, 0x03, 0x0720, 0));
        // FTDI SET_DATA: data bits 0-7, parity 8-10, stop bits 11-12
        let (dev, _p) = open_l(descriptors(0x0403, 0x6001, 8, &[(0xff, 0xff, &[(0x81, 2, 64), (0x02, 2, 64)])]), Line::N82);
        assert_eq!(dev.controls()[1].0, s(0x40, 4, 0x1008, 1));
        let (dev, _p) = open_l(descriptors(0x0403, 0x6001, 8, &[(0xff, 0xff, &[(0x81, 2, 64), (0x02, 2, 64)])]),
                               Line { data_bits: 8, stop_bits: 1, parity: Parity::Odd });
        assert_eq!(dev.controls()[1].0, s(0x40, 4, 0x0108, 1));
        // CH34x line control register: 8 bits 0x03, two stop bits 0x04, even parity 0x18
        let (dev, _p) = open_l(descriptors(0x1a86, 0x7523, 8, &[(0xff, 1, BULK)]), Line::N82);
        assert_eq!(dev.controls()[5].0, s(0x40, 0x9a, 0x2518, 0xc7));
        let (dev, _p) = open_l(descriptors(0x1a86, 0x7523, 8, &[(0xff, 1, BULK)]),
                               Line { data_bits: 7, stop_bits: 2, parity: Parity::Even });
        assert_eq!(dev.controls()[5].0, s(0x40, 0x9a, 0x2518, 0xde));
        // CDC (and PL2303) line coding: rate, stop bits (2 = two), parity, data bits
        let raw = descriptors(0x1209, 0x7388, 64, &[(2, 2, &[(0x83, 3, 16)]), (0x0a, 0, &[(0x02, 2, 64), (0x82, 2, 64)])]);
        let (dev, _p) = open_l(raw.clone(), Line::N82);
        assert_eq!(dev.controls()[0].1, vec![0x80, 0x25, 0, 0, 2, 0, 8]);
        let (dev, _p) = open_l(raw, Line { data_bits: 8, stop_bits: 1, parity: Parity::Mark });
        assert_eq!(dev.controls()[0].1, vec![0x80, 0x25, 0, 0, 0, 3, 8]);
        let (dev, _p) = open_l(descriptors(0x067b, 0x2303, 64, &[(0xff, 0, &[(0x81, 3, 10), (0x02, 2, 64), (0x83, 2, 64)])]), Line::N82);
        assert_eq!(dev.controls()[11].1, vec![0x80, 0x25, 0, 0, 2, 0, 8]);
        // refused framings; the names
        assert!(Line { data_bits: 9, stop_bits: 1, parity: Parity::None }.check().is_err());
        assert!(Line { data_bits: 8, stop_bits: 3, parity: Parity::None }.check().is_err());
        assert_eq!(Line::N82.describe(), "8N2");
        assert_eq!(Parity::parse("Even"), Some(Parity::Even));
        assert_eq!(Parity::parse("bogus"), None);
    }

    #[test]
    fn queued_writes() {
        let (dev, p) = open(descriptors(0x1a86, 0x7523, 8, &[(0xff, 1, BULK)]), 0, 115_200);
        let p = Arc::new(p.unwrap());
        let (mut rd, mut wr) = wires(p).unwrap();
        dev.limit_out(10);
        let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        wr.write_all(&data).unwrap();
        let t = std::time::Instant::now();
        while wr.queued().unwrap() > 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(dev.written(0x02), data);
        assert!(dev.events().iter().all(|e| !matches!(e, Event::Out(_, d) if d.len() > 10)));
        dev.push_in(0x82, b"ID020;");
        let mut b = [0u8; 64];
        let mut got: Vec<u8> = Vec::new();
        for _ in 0..3 {
            let n = rd.read(&mut b).unwrap();
            got.extend(&b[..n]);
        }
        assert_eq!(got, b"ID020;");
        wr.clear().unwrap();
        dev.unplug();
        let _ = wr.write_all(b"x");
        std::thread::sleep(Duration::from_millis(50));
        assert!(wr.queued().is_err());
        assert!(rd.read(&mut b).is_err());
    }
}
