//! A stand-in device for tests: given descriptors, it records every control transfer and
//! every OUT transfer, answers IN control transfers from a table and serves IN data queued by
//! the test; [`FakeHost`] lists such devices.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{DeviceInfo, EpKind, Host, InPipe, Setup, Transport};

/// What the fake device saw, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Claim(u8),
    Release(u8),
    /// A control transfer: its setup and (OUT) data.
    Control(Setup, Vec<u8>),
    /// An OUT transfer to an endpoint.
    Out(u8, Vec<u8>),
}

#[derive(Default)]
struct State {
    events: Vec<Event>,
    /// IN data waiting, per endpoint.
    input: HashMap<u8, VecDeque<Vec<u8>>>,
    /// Answers to IN control transfers by (request, value).
    answers: HashMap<(u8, u16), Vec<u8>>,
    /// OUT transfers accepted at most this many bytes a call (0: all).
    out_limit: usize,
    gone: bool,
}

pub struct FakeDevice {
    raw: Vec<u8>,
    st: Mutex<State>,
    cv: Condvar,
}

impl FakeDevice {
    pub fn new(descriptors: Vec<u8>) -> Arc<FakeDevice> {
        Arc::new(FakeDevice { raw: descriptors, st: Mutex::new(State::default()), cv: Condvar::new() })
    }

    pub fn events(&self) -> Vec<Event> {
        self.st.lock().unwrap().events.clone()
    }

    pub fn clear_events(&self) {
        self.st.lock().unwrap().events.clear();
    }

    /// The control transfers seen.
    pub fn controls(&self) -> Vec<(Setup, Vec<u8>)> {
        self.events().into_iter().filter_map(|e| match e { Event::Control(s, d) => Some((s, d)), _ => None }).collect()
    }

    /// Everything written to endpoint `ep`, joined.
    pub fn written(&self, ep: u8) -> Vec<u8> {
        self.events().into_iter().filter_map(|e| match e { Event::Out(x, d) if x == ep => Some(d), _ => None })
            .flatten().collect()
    }

    /// Queue `data` as one IN transfer's worth on `ep`.
    pub fn push_in(&self, ep: u8, data: &[u8]) {
        self.st.lock().unwrap().input.entry(ep | 0x80).or_default().push_back(data.to_vec());
        self.cv.notify_all();
    }

    pub fn answer(&self, request: u8, value: u16, data: &[u8]) {
        self.st.lock().unwrap().answers.insert((request, value), data.to_vec());
    }

    pub fn limit_out(&self, n: usize) {
        self.st.lock().unwrap().out_limit = n;
    }

    /// Unplug: every transfer fails from now on.
    pub fn unplug(&self) {
        self.st.lock().unwrap().gone = true;
        self.cv.notify_all();
    }

    fn check(&self, st: &State) -> io::Result<()> {
        if st.gone { Err(io::Error::from_raw_os_error(libc::ENODEV)) } else { Ok(()) }
    }

    fn take_in(&self, ep: u8, max: usize, timeout: Duration) -> io::Result<Vec<u8>> {
        let end = Instant::now() + timeout;
        let mut st = self.st.lock().unwrap();
        loop {
            self.check(&st)?;
            if let Some(q) = st.input.get_mut(&(ep | 0x80)) {
                if let Some(mut v) = q.pop_front() {
                    if v.len() > max {
                        let rest = v.split_off(max);
                        q.push_front(rest);
                    }
                    return Ok(v);
                }
            }
            let now = Instant::now();
            if now >= end {
                return Ok(Vec::new());
            }
            st = self.cv.wait_timeout(st, end - now).unwrap().0;
        }
    }
}

impl Transport for FakeDevice {
    fn descriptors(&self) -> io::Result<Vec<u8>> {
        Ok(self.raw.clone())
    }
    fn claim(&self, n: u8) -> io::Result<()> {
        let mut st = self.st.lock().unwrap();
        self.check(&st)?;
        st.events.push(Event::Claim(n));
        Ok(())
    }
    fn release(&self, n: u8) -> io::Result<()> {
        self.st.lock().unwrap().events.push(Event::Release(n));
        Ok(())
    }
    fn control_out(&self, s: Setup, data: &[u8], _: Duration) -> io::Result<usize> {
        let mut st = self.st.lock().unwrap();
        self.check(&st)?;
        st.events.push(Event::Control(s, data.to_vec()));
        Ok(data.len())
    }
    fn control_in(&self, s: Setup, buf: &mut [u8], _: Duration) -> io::Result<usize> {
        let mut st = self.st.lock().unwrap();
        self.check(&st)?;
        st.events.push(Event::Control(s, Vec::new()));
        let a = st.answers.get(&(s.request, s.value)).cloned().unwrap_or_else(|| vec![0; buf.len()]);
        let n = a.len().min(buf.len());
        buf[..n].copy_from_slice(&a[..n]);
        Ok(n)
    }
    fn write(&self, ep: u8, data: &[u8], _: Duration) -> io::Result<usize> {
        let mut st = self.st.lock().unwrap();
        self.check(&st)?;
        let n = if st.out_limit > 0 { data.len().min(st.out_limit) } else { data.len() };
        st.events.push(Event::Out(ep & 0x7f, data[..n].to_vec()));
        Ok(n)
    }
    fn read(&self, ep: u8, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let v = self.take_in(ep, buf.len(), timeout)?;
        buf[..v.len()].copy_from_slice(&v);
        Ok(v.len())
    }
    fn in_pipe(self: Arc<Self>, ep: u8, _: EpKind, packet: usize) -> io::Result<Box<dyn InPipe>> {
        Ok(Box::new(FakePipe { dev: self, ep, packet }))
    }
}

struct FakePipe {
    dev: Arc<FakeDevice>,
    ep: u8,
    packet: usize,
}

impl InPipe for FakePipe {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let v = self.dev.take_in(self.ep, buf.len().min(self.packet.max(buf.len())), timeout)?;
        buf[..v.len()].copy_from_slice(&v);
        Ok(v.len())
    }
}

/// A host with fake devices.
pub struct FakeHost(pub Vec<(DeviceInfo, Arc<FakeDevice>)>);

impl Host for FakeHost {
    fn list(&self) -> Vec<DeviceInfo> {
        self.0.iter().map(|d| d.0.clone()).collect()
    }
    fn open(&self, d: &DeviceInfo) -> io::Result<Arc<dyn Transport>> {
        self.0.iter().find(|x| x.0.path == d.path).map(|x| x.1.clone() as Arc<dyn Transport>)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "gone"))
    }
}
