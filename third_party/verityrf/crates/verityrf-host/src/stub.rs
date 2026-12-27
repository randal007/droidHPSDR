//! Stand-ins for the DSP and the link state machines: enough for the host to run end to end
//! (tones on the air, an energy busy detector, a caller that sends its connect requests on the
//! retry cycle and is never answered, a listener that never hears a call). Nothing here is the
//! real signal; it exists to exercise the engine.

use verityrf_audio::{now, Input, RATE};

use crate::commands::{CleanDrop, QueueView};
use crate::iface::*;
use crate::protocol::{BUSY_OFF_HEARD, CALL_WAIT};

/// Renders every burst as a 1500 Hz tone of a plausible length.
#[derive(Default)]
pub struct StubDsp {
    pub bw: u32,
}

fn tone(secs: f64, amp: f32) -> Vec<f32> {
    let n = (secs * RATE as f64) as usize;
    (0..n)
        .map(|i| amp * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin())
        .collect()
}

impl Dsp for StubDsp {
    fn set_mode(&mut self, bw: u32) {
        self.bw = bw;
    }
    fn link(&mut self, _: &LinkSetup) {}
    fn render(&mut self, b: &BurstSpec, amp: f32) -> Rendered {
        let audio = match b {
            BurstSpec::Control { .. } => tone(0.75, amp),
            BurstSpec::Frame { .. } => tone(1.5, amp),
            BurstSpec::Cq { .. } => tone(2.0, amp),
            BurstSpec::Broadcast { .. } => tone(2.0, amp),
            BurstSpec::CwId { lead, .. } => {
                let mut a = vec![0.0; (*lead * RATE as f64) as usize];
                a.extend(tone(1.0, amp));
                a
            }
            BurstSpec::Silence(s) => vec![0.0; (*s * RATE as f64) as usize],
            BurstSpec::Concat(v) => v.iter().flat_map(|x| self.render(x, amp).audio).collect(),
        };
        Rendered { audio, marks: Vec::new() }
    }
    fn hear(&mut self, _input: &Input, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        while now() < req.until {
            if abort() {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }
}

/// An energy busy detector: BUSY ON at an onset, BUSY OFF once 0.5 s quiet.
#[derive(Default)]
pub struct StubMonitor {
    from: i64,
    on: bool,
}

impl IdleMonitor for StubMonitor {
    fn poll(&mut self, input: &Input, _active: bool, _cq: bool) -> Vec<MonitorEvent> {
        let n = input.n();
        let mut out = Vec::new();
        if !self.on {
            if let Some(o) = input.onset(self.from) {
                self.on = true;
                self.from = o;
                out.push(MonitorEvent::Busy(true));
            } else {
                self.from = n;
            }
        } else if input.quiet_since(n - RATE as i64 / 2) {
            self.on = false;
            self.from = n;
            out.push(MonitorEvent::Busy(false));
        }
        out
    }
}

/// The caller's connect requests, unanswered: `tries` attempts, each sent again `CALL_WAIT`
/// (+ the P2P / chat extra) after the last ended, then DISCONNECTED and BUSY OFF.
pub struct StubCaller {
    p: LinkParams,
    sent: u32,
    stream: Vec<u8>,
}

impl StubCaller {
    fn note(&self) -> LinkAction {
        LinkAction::Note(LinkNote::Calling { peer: self.p.dst.clone(), n: self.sent, of: self.p.tries })
    }
}

impl LinkMachine for StubCaller {
    fn on_event(&mut self, ev: LinkEvent, _now: f64) -> Vec<LinkAction> {
        let req = || LinkAction::Transmit {
            burst: BurstSpec::Control { name: "caller request".into() },
            after_end: None,
            lines: vec![],
        };
        match ev {
            LinkEvent::Start => {
                self.sent = 1;
                vec![self.note(), req()]
            }
            LinkEvent::Sent { end, .. } => vec![LinkAction::Listen(HearRequest {
                since: None,
                until: end + CALL_WAIT + self.p.request_extra,
                ..Default::default()
            })],
            LinkEvent::Heard(_) | LinkEvent::Waited => {
                if self.sent < self.p.tries {
                    self.sent += 1;
                    vec![self.note(), req()]
                } else {
                    vec![LinkAction::End { tell: true, busy_after: BusyAfter::Now }]
                }
            }
            LinkEvent::HostData(d) => {
                self.stream.extend(d);
                vec![]
            }
            LinkEvent::HostAbort => vec![LinkAction::End { tell: true, busy_after: BusyAfter::After(BUSY_OFF_HEARD) }],
            LinkEvent::HostDrop | LinkEvent::AudioGone => {
                vec![LinkAction::End { tell: true, busy_after: BusyAfter::Now }]
            }
            LinkEvent::HostDisconnect | LinkEvent::HostChanged { .. } | LinkEvent::AudioBack | LinkEvent::Answer(_) => {
                vec![]
            }
        }
    }
    fn queue(&self) -> QueueView {
        QueueView { stream: self.stream.len(), caller_pos: Some(0), caller_sending: false,
                    ..Default::default() }
    }
    fn clean(&mut self, d: CleanDrop) {
        if let CleanDrop::CallerFrom(p) = d {
            self.stream.truncate(p);
        }
    }
    fn at_rest(&self) -> bool {
        false
    }
}

/// A listener that never hears a call: at rest until the host changes something.
pub struct StubListener;

impl LinkMachine for StubListener {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction> {
        match ev {
            LinkEvent::HostDrop | LinkEvent::AudioGone
            | LinkEvent::HostAbort => vec![LinkAction::End { tell: false, busy_after: BusyAfter::Detector }],
            LinkEvent::HostChanged { .. } => vec![LinkAction::End { tell: false, busy_after: BusyAfter::Detector }],
            _ => vec![LinkAction::Wait { until: now + 0.3 }],
        }
    }
    fn queue(&self) -> QueueView {
        QueueView { listener_link: false, ..Default::default() }
    }
    fn clean(&mut self, _: CleanDrop) {}
    fn at_rest(&self) -> bool {
        true
    }
}

pub struct StubLinks;

impl LinkFactory for StubLinks {
    fn caller(&self, p: &LinkParams, _: std::sync::Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(StubCaller { p: p.clone(), sent: 0, stream: Vec::new() })
    }
    fn listener(&self, _: &LinkParams, _: std::sync::Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(StubListener)
    }
}
