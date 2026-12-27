//! Whether a configured device is there now, without using it: a serial port (system or
//! `usb:`), a TCP service (rigctld, a network rig), an audio device. Each answers Ok, or an
//! error of kind `NotFound` when the device is absent (any other kind: it is there but cannot
//! be used, e.g. not allowed yet). A serial port is looked for, never opened (opening one
//! raises its RTS and DTR lines on most systems).

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

fn not_found(what: String) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, what)
}

/// Whether `name` looks like `host:port` (not a path, a COM port or a `usb:` name).
pub fn is_host_port(name: &str) -> bool {
    let n = name.trim();
    if n.is_empty() || crate::usb::is_usb_name(n) || n.starts_with('/') || n.starts_with('\\') {
        return false;
    }
    match n.rsplit_once(':') {
        Some((h, p)) => !h.is_empty() && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

/// The serial port `path` is present: a `usb:` device the USB host lists (and the app may
/// open), a device node that exists (Unix), a port the system lists (Windows: COMn).
pub fn serial_port(path: &str) -> io::Result<()> {
    let p = path.trim();
    if p.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no port chosen"));
    }
    if crate::usb::is_usb_name(p) {
        let spec = crate::usb::Spec::parse(p).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let all = crate::usb::list();
        let d = spec.find(&all)?;
        if !d.permission {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied,
                                      format!("{}: not allowed yet (Settings → USB devices, Allow)", d.describe())));
        }
        return Ok(());
    }
    if p.starts_with('/') {
        return if std::path::Path::new(p).exists() { Ok(()) } else { Err(not_found(format!("{p}: no such port"))) };
    }
    listed(p)
}

#[cfg(feature = "serial")]
fn listed(p: &str) -> io::Result<()> {
    let ports = serialport::available_ports().map_err(io::Error::other)?;
    let want = p.trim_start_matches(r"\\.\").to_ascii_uppercase();
    if ports.iter().any(|x| x.port_name.trim_start_matches(r"\\.\").to_ascii_uppercase() == want) {
        Ok(())
    } else {
        Err(not_found(format!("{p}: no such port")))
    }
}

#[cfg(not(feature = "serial"))]
fn listed(_: &str) -> io::Result<()> {
    Ok(())
}

/// A TCP service answers at `addr` (`host:port`) within `timeout`; the connection is closed
/// at once.
pub fn tcp(addr: &str, timeout: Duration) -> io::Result<()> {
    let a = addr.trim().to_socket_addrs()?.next()
        .ok_or_else(|| not_found(format!("{addr}: no address")))?;
    match TcpStream::connect_timeout(&a, timeout) {
        Ok(_) => Ok(()),
        Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut) => {
            Err(not_found(format!("{addr}: {e}")))
        }
        Err(e) => Err(e),
    }
}

/// A rig port (Hamlib's `rig.port`): a network rig's `host:port` answers, a serial port is
/// present; an empty port (the model's default) counts as present.
pub fn rig_port(port: &str) -> io::Result<()> {
    let p = port.trim();
    if p.is_empty() {
        return Ok(());
    }
    if is_host_port(p) {
        return tcp(p, Duration::from_secs(2));
    }
    serial_port(p)
}

/// The audio device of one direction named `name` (None: the default) is present for
/// `backend` ("pulse", "cpal"; other backends: Ok).
pub fn audio(backend: &str, input: bool, name: Option<&str>) -> io::Result<()> {
    match backend {
        #[cfg(all(feature = "pulse", target_os = "linux"))]
        "pulse" => crate::pulse::present(input, name),
        #[cfg(feature = "cpal")]
        "cpal" => crate::cpal_backend::present(input, name),
        _ => {
            let _ = (input, name);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_ports() {
        assert!(is_host_port("127.0.0.1:4532"));
        assert!(is_host_port("radio.local:4992"));
        assert!(!is_host_port("/dev/ttyUSB0"));
        assert!(!is_host_port("COM3"));
        assert!(!is_host_port("usb:0403:6001"));
        assert!(!is_host_port("usb:0403:6001/A1B2"));
        assert!(!is_host_port(""));
    }

    #[test]
    fn missing_ports_are_not_found() {
        let e = serial_port("/dev/verityrf-no-such-port").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert_eq!(serial_port("").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        // a port nothing listens on
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap().to_string();
        assert!(tcp(&a, Duration::from_secs(1)).is_ok());
        drop(l);
        assert_eq!(tcp(&a, Duration::from_secs(1)).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(rig_port("").is_ok());
        #[cfg(unix)]
        assert!(serial_port("/dev/null").is_ok());
    }
}
