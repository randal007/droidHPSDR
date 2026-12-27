//! A USB device through Linux's usbfs on an open file descriptor (a `/dev/bus/usb/BBB/DDD`
//! node; on Android the descriptor the platform's USB service hands out): synchronous control,
//! bulk and interrupt transfers by ioctl, and an IN stream with several URBs kept queued and
//! reaped as they complete.

use std::collections::HashSet;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use libc::{c_int, c_uint, c_void};

use super::{EpKind, InPipe, Setup, Transport};

const fn ioc(dir: u32, nr: u32, size: usize) -> u32 {
    (dir << 30) | ((size as u32) << 16) | ((b'U' as u32) << 8) | nr
}
const NONE: u32 = 0;
const WRITE: u32 = 1;
const READ: u32 = 2;

#[repr(C)]
struct CtrlTransfer {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
    timeout: u32,
    data: *mut c_void,
}

#[repr(C)]
struct BulkTransfer {
    ep: c_uint,
    len: c_uint,
    timeout: c_uint,
    data: *mut c_void,
}

#[repr(C)]
struct IoctlArg {
    ifno: c_int,
    ioctl_code: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct Urb {
    kind: u8,
    endpoint: u8,
    status: c_int,
    flags: c_uint,
    buffer: *mut c_void,
    buffer_length: c_int,
    actual_length: c_int,
    start_frame: c_int,
    stream_id: c_int,
    error_count: c_int,
    signr: c_uint,
    usercontext: *mut c_void,
}

const CONTROL: u32 = ioc(READ | WRITE, 0, size_of::<CtrlTransfer>());
const BULK: u32 = ioc(READ | WRITE, 2, size_of::<BulkTransfer>());
const SUBMITURB: u32 = ioc(READ, 10, size_of::<Urb>());
const DISCARDURB: u32 = ioc(NONE, 11, 0);
const REAPURBNDELAY: u32 = ioc(WRITE, 13, size_of::<*mut c_void>());
const CLAIMINTERFACE: u32 = ioc(READ, 15, size_of::<c_uint>());
const RELEASEINTERFACE: u32 = ioc(READ, 16, size_of::<c_uint>());
const IOCTL: u32 = ioc(READ | WRITE, 18, size_of::<IoctlArg>());
const CLEAR_HALT: u32 = ioc(READ, 21, size_of::<c_uint>());
const DISCONNECT: u32 = ioc(NONE, 22, 0);
const CONNECT: u32 = ioc(NONE, 23, 0);

const URB_TYPE_INTERRUPT: u8 = 1;
const URB_TYPE_BULK: u8 = 3;

/// One transfer's largest piece.
const MAX_PIECE: usize = 16384;

fn ioctl(fd: RawFd, req: u32, arg: *mut c_void) -> io::Result<c_int> {
    // SAFETY: every caller passes a request code with the argument type the kernel expects
    let r = unsafe { libc::ioctl(fd, req as _, arg) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

fn ms(t: Duration) -> u32 {
    t.as_millis().clamp(1, u32::MAX as u128) as u32
}

/// A device opened through usbfs.
pub struct UsbFs {
    fd: OwnedFd,
    claimed: Mutex<HashSet<u8>>,
    /// Give interfaces back to their kernel drivers when closed (desktop Linux).
    reattach: bool,
}

impl UsbFs {
    /// The device on `fd` (an open usbfs node); with `reattach`, interfaces claimed here go
    /// back to their kernel drivers when it is dropped.
    pub fn new(fd: OwnedFd, reattach: bool) -> UsbFs {
        UsbFs { fd, claimed: Mutex::new(HashSet::new()), reattach }
    }

    fn raw(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    fn control(&self, s: Setup, data: *mut u8, len: usize, timeout: Duration) -> io::Result<usize> {
        let mut c = CtrlTransfer { request_type: s.request_type, request: s.request, value: s.value, index: s.index,
                                   length: len.min(u16::MAX as usize) as u16, timeout: ms(timeout), data: data.cast() };
        ioctl(self.raw(), CONTROL, (&raw mut c).cast()).map(|n| n as usize)
    }

    fn bulk(&self, ep: u8, data: *mut u8, len: usize, timeout: Duration) -> io::Result<usize> {
        let mut b = BulkTransfer { ep: ep as c_uint, len: len as c_uint, timeout: ms(timeout), data: data.cast() };
        ioctl(self.raw(), BULK, (&raw mut b).cast()).map(|n| n as usize)
    }
}

impl Transport for UsbFs {
    fn descriptors(&self) -> io::Result<Vec<u8>> {
        let mut buf = vec![0u8; 4096];
        // SAFETY: reads into a buffer of the length given
        let n = unsafe { libc::pread(self.raw(), buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        buf.truncate(n as usize);
        Ok(buf)
    }

    fn claim(&self, n: u8) -> io::Result<()> {
        let mut a = IoctlArg { ifno: n as c_int, ioctl_code: DISCONNECT as c_int, data: std::ptr::null_mut() };
        // no driver bound (ENODATA) is the usual case
        let _ = ioctl(self.raw(), IOCTL, (&raw mut a).cast());
        let mut i = n as c_uint;
        ioctl(self.raw(), CLAIMINTERFACE, (&raw mut i).cast())
            .map_err(|e| io::Error::new(e.kind(), format!("claim interface {n}: {e}")))?;
        self.claimed.lock().unwrap_or_else(|e| e.into_inner()).insert(n);
        Ok(())
    }

    fn release(&self, n: u8) -> io::Result<()> {
        let mut i = n as c_uint;
        self.claimed.lock().unwrap_or_else(|e| e.into_inner()).remove(&n);
        ioctl(self.raw(), RELEASEINTERFACE, (&raw mut i).cast()).map(|_| ())
    }

    fn control_out(&self, s: Setup, data: &[u8], timeout: Duration) -> io::Result<usize> {
        let mut d = data.to_vec();
        self.control(s, d.as_mut_ptr(), d.len(), timeout)
    }

    fn control_in(&self, s: Setup, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.control(s, buf.as_mut_ptr(), buf.len(), timeout)
    }

    fn write(&self, ep: u8, data: &[u8], timeout: Duration) -> io::Result<usize> {
        let mut sent = 0;
        for piece in data.chunks(MAX_PIECE) {
            let mut d = piece.to_vec();
            let n = self.bulk(ep & 0x7f, d.as_mut_ptr(), d.len(), timeout)?;
            sent += n;
            if n < piece.len() {
                break;
            }
        }
        Ok(sent)
    }

    fn read(&self, ep: u8, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let len = buf.len().min(MAX_PIECE);
        match self.bulk(ep | 0x80, buf.as_mut_ptr(), len, timeout) {
            Err(e) if e.raw_os_error() == Some(libc::ETIMEDOUT) => Ok(0),
            r => r,
        }
    }

    fn in_pipe(self: Arc<Self>, ep: u8, kind: EpKind, packet: usize) -> io::Result<Box<dyn InPipe>> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let kind = if kind == EpKind::Interrupt { URB_TYPE_INTERRUPT } else { URB_TYPE_BULK };
        let dev = self.clone();
        let s = stop.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::Builder::new().name("verityrf-usb-in".into())
            .spawn(move || reap_loop(&dev, ep | 0x80, kind, packet.max(1), &s, &tx, ready_tx))?;
        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err(io::Error::other("USB reader did not start")),
        }
        Ok(Box::new(Pipe { rx, stop, left: Vec::new(), at: 0 }))
    }
}

impl Drop for UsbFs {
    fn drop(&mut self) {
        let claimed: Vec<u8> = self.claimed.lock().unwrap_or_else(|e| e.into_inner()).drain().collect();
        for n in claimed {
            let mut i = n as c_uint;
            let _ = ioctl(self.raw(), RELEASEINTERFACE, (&raw mut i).cast());
            if self.reattach {
                let mut a = IoctlArg { ifno: n as c_int, ioctl_code: CONNECT as c_int, data: std::ptr::null_mut() };
                let _ = ioctl(self.raw(), IOCTL, (&raw mut a).cast());
            }
        }
    }
}

/// URBs in flight on the reader's endpoint.
const URBS: usize = 8;

struct Slot {
    urb: Urb,
    buf: Vec<u8>,
}

fn submit(fd: RawFd, s: &mut Slot) -> io::Result<()> {
    s.urb.status = 0;
    s.urb.actual_length = 0;
    s.urb.buffer = s.buf.as_mut_ptr().cast();
    s.urb.buffer_length = s.buf.len() as c_int;
    ioctl(fd, SUBMITURB, (&raw mut s.urb).cast()).map(|_| ())
}

/// Completed URBs: the slot index of each.
fn reap(fd: RawFd, slots: &[Box<Slot>], wait_ms: c_int) -> io::Result<Vec<usize>> {
    let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
    // SAFETY: one pollfd
    unsafe { libc::poll(&mut p, 1, wait_ms) };
    let mut done = Vec::new();
    loop {
        let mut u: *mut c_void = std::ptr::null_mut();
        match ioctl(fd, REAPURBNDELAY, (&raw mut u).cast()) {
            Ok(_) => {
                if let Some(i) = slots.iter().position(|s| std::ptr::addr_eq(&raw const s.urb, u)) {
                    done.push(i);
                }
            }
            Err(e) if e.raw_os_error() == Some(libc::EAGAIN) => return Ok(done),
            Err(e) if e.raw_os_error() == Some(libc::EINTR) => continue,
            Err(e) => {
                if done.is_empty() {
                    return Err(e);
                }
                return Ok(done);
            }
        }
    }
}

fn reap_loop(dev: &UsbFs, ep: u8, kind: u8, packet: usize, stop: &AtomicBool,
             tx: &mpsc::Sender<io::Result<Vec<u8>>>, ready: mpsc::Sender<io::Result<()>>) {
    let fd = dev.raw();
    let mut slots: Vec<Box<Slot>> = (0..URBS).map(|i| Box::new(Slot {
        urb: Urb { kind, endpoint: ep, status: 0, flags: 0, buffer: std::ptr::null_mut(), buffer_length: 0,
                   actual_length: 0, start_frame: 0, stream_id: 0, error_count: 0, signr: 0,
                   usercontext: i as *mut c_void },
        buf: vec![0u8; packet],
    })).collect();
    let mut live = vec![false; URBS];
    for (i, s) in slots.iter_mut().enumerate() {
        if let Err(e) = submit(fd, s) {
            if i == 0 {
                let _ = ready.send(Err(io::Error::new(e.kind(), format!("USB endpoint {ep:#04x}: {e}"))));
                return;
            }
            break;
        }
        live[i] = true;
    }
    let _ = ready.send(Ok(()));
    let mut failure: Option<io::Error> = None;
    while !stop.load(Ordering::SeqCst) && failure.is_none() {
        let done = match reap(fd, &slots, 50) {
            Ok(d) => d,
            Err(e) => {
                failure = Some(e);
                break;
            }
        };
        for i in done {
            live[i] = false;
            let s = &mut slots[i];
            match -s.urb.status {
                0 => {
                    let n = (s.urb.actual_length.max(0) as usize).min(s.buf.len());
                    if n > 0 && tx.send(Ok(s.buf[..n].to_vec())).is_err() {
                        stop.store(true, Ordering::SeqCst);
                    }
                }
                libc::EPIPE => {
                    let mut e = ep as c_uint;
                    let _ = ioctl(fd, CLEAR_HALT, (&raw mut e).cast());
                }
                libc::ENODEV | libc::ESHUTDOWN | libc::EPROTO => {
                    failure = Some(io::Error::from_raw_os_error(-s.urb.status));
                }
                _ => {}
            }
            if failure.is_none() && !stop.load(Ordering::SeqCst) {
                match submit(fd, s) {
                    Ok(()) => live[i] = true,
                    Err(e) => failure = Some(e),
                }
            }
        }
    }
    // give back every URB still queued before their buffers go
    for (i, s) in slots.iter_mut().enumerate() {
        if live[i] {
            let _ = ioctl(fd, DISCARDURB, (&raw mut s.urb).cast());
        }
    }
    let t = Instant::now();
    while live.iter().any(|&l| l) && t.elapsed() < Duration::from_secs(2) {
        match reap(fd, &slots, 20) {
            Ok(d) => d.into_iter().for_each(|i| live[i] = false),
            Err(_) => break,
        }
    }
    if live.iter().any(|&l| l) {
        // the kernel may still write into these buffers: never free them
        std::mem::forget(slots);
    }
    if let Some(e) = failure {
        let _ = tx.send(Err(io::Error::new(e.kind(), format!("USB device: {e}"))));
    }
}

struct Pipe {
    rx: mpsc::Receiver<io::Result<Vec<u8>>>,
    stop: Arc<AtomicBool>,
    left: Vec<u8>,
    at: usize,
}

impl InPipe for Pipe {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        if self.at >= self.left.len() {
            match self.rx.recv_timeout(timeout) {
                Ok(Ok(v)) => {
                    self.left = v;
                    self.at = 0;
                }
                Ok(Err(e)) => return Err(e),
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(0),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "USB reader ended"));
                }
            }
        }
        let n = (self.left.len() - self.at).min(buf.len());
        buf[..n].copy_from_slice(&self.left[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_codes() {
        // the kernel's values on 64-bit and 32-bit targets
        if size_of::<*mut c_void>() == 8 {
            assert_eq!(CONTROL, 0xc018_5500);
            assert_eq!(BULK, 0xc018_5502);
            assert_eq!(SUBMITURB, 0x8038_550a);
            assert_eq!(REAPURBNDELAY, 0x4008_550d);
            assert_eq!(IOCTL, 0xc010_5512);
        } else {
            assert_eq!(CONTROL, 0xc010_5500);
            assert_eq!(BULK, 0xc010_5502);
            assert_eq!(SUBMITURB, 0x802c_550a);
            assert_eq!(REAPURBNDELAY, 0x4004_550d);
            assert_eq!(IOCTL, 0xc00c_5512);
        }
        assert_eq!(CLAIMINTERFACE, 0x8004_550f);
        assert_eq!(RELEASEINTERFACE, 0x8004_5510);
        assert_eq!(DISCARDURB, 0x0000_550b);
        assert_eq!(DISCONNECT, 0x0000_5516);
        assert_eq!(CONNECT, 0x0000_5517);
        assert_eq!(CLEAR_HALT, 0x8004_5515);
    }

    #[test]
    fn not_a_usb_node() {
        // a pipe answers none of the ioctls: errors, no panic
        let mut fds = [0; 2];
        // SAFETY: two descriptors written
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        // SAFETY: the descriptors were just made and are owned here
        let (r, w) = unsafe { (<OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fds[0]), <OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fds[1])) };
        drop(w);
        let d = Arc::new(UsbFs::new(r, false));
        assert!(d.claim(0).is_err());
        let s = Setup { request_type: 0x40, request: 1, value: 0, index: 0 };
        assert!(d.control_out(s, &[], Duration::from_millis(10)).is_err());
        assert!(d.write(2, b"x", Duration::from_millis(10)).is_err());
        assert!(d.clone().in_pipe(0x82, EpKind::Bulk, 64).is_err());
    }
}
