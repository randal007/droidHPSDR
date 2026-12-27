//! HID output reports to a USB device's HID interface, sent as the class request SET_REPORT
//! (the CM108 / CM119 GPIO, the AIOC's CM108-compatible PTT).

use std::io;
use std::sync::Arc;
use std::time::Duration;

use super::{DeviceInfo, Layout, Setup, Transport, CLASS_IFACE_OUT};

/// A HID interface claimed for output reports.
pub struct HidOut {
    t: Arc<dyn Transport>,
    iface: u8,
    name: String,
}

impl HidOut {
    /// Open the HID interface of device `name` (`usb:...`; `#N`: the Nth HID interface).
    pub fn open(name: &str) -> io::Result<HidOut> {
        let spec = super::Spec::parse(name).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let (info, layout, t) = super::open(name)?;
        HidOut::on(&info, &layout, t, spec.port)
    }

    /// HID interface `port` (from 0) of the opened device `t`.
    pub fn on(info: &DeviceInfo, layout: &Layout, t: Arc<dyn Transport>, port: usize) -> io::Result<HidOut> {
        let i = layout.main_interfaces().filter(|i| i.class == 3).nth(port).ok_or_else(|| io::Error::new(
            io::ErrorKind::NotFound, format!("{}: no HID interface {port}", info.describe())))?;
        t.claim(i.number)?;
        Ok(HidOut { t, iface: i.number, name: info.name() })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Send `report`: its report id first (0: the device uses none, and the id is not sent).
    pub fn send(&self, report: &[u8]) -> io::Result<()> {
        let (id, data) = match report.split_first() {
            Some((&0, rest)) => (0u8, rest),
            Some((&id, _)) => (id, report),
            None => return Ok(()),
        };
        let s = Setup { request_type: CLASS_IFACE_OUT, request: 0x09, value: 0x0200 | id as u16, index: self.iface as u16 };
        let n = self.t.control_out(s, data, Duration::from_millis(500))
            .map_err(|e| io::Error::new(e.kind(), format!("{}: HID report: {e}", self.name)))?;
        if n != data.len() {
            return Err(io::Error::other(format!("{}: HID report: {n} of {} bytes sent", self.name, data.len())));
        }
        Ok(())
    }
}

impl Drop for HidOut {
    fn drop(&mut self) {
        let _ = self.t.release(self.iface);
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{Event, FakeDevice};
    use super::super::parse_descriptors;
    use super::*;

    #[test]
    fn cm108_report_as_set_report() {
        let raw = super::super::tests::sample_descriptors();
        let dev = FakeDevice::new(raw.clone());
        let l = parse_descriptors(&raw).unwrap();
        let info = DeviceInfo { vid: l.vid, pid: l.pid, path: "fake".into(), ..Default::default() };
        let h = HidOut::on(&info, &l, dev.clone(), 0).unwrap();
        h.send(&crate::cm108::report(3, true)).unwrap();
        h.send(&[5, 1, 2]).unwrap();
        drop(h);
        let s = |value| Setup { request_type: 0x21, request: 9, value, index: 2 };
        assert_eq!(dev.events(), vec![
            Event::Claim(2),
            Event::Control(s(0x0200), vec![0, 4, 4, 0]),
            Event::Control(s(0x0205), vec![5, 1, 2]),
            Event::Release(2),
        ]);
        assert!(HidOut::on(&info, &l, dev, 1).is_err());
    }
}
