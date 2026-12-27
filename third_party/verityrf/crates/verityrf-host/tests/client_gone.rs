//! `host.on_client_gone`: the engine on the stand-in DSP with link machines that link at once
//! (or answer an incoming connection without end), its TCP ports served, and a command client
//! that connects, starts a session and leaves.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::client_gone::{self, OnClientGone, Watcher};
use verityrf_host::commands::{CleanDrop, QueueView};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::{Hub, HubEvent};
use verityrf_host::iface::*;
use verityrf_host::server::{self, Ports};
use verityrf_host::stub::{StubDsp, StubMonitor};
use verityrf_host::Host;

type Seen = Arc<Mutex<Vec<String>>>;

/// A machine that is linked from its start (a caller under `Links(_, true)`), calling without
/// an answer (a caller under `Links(_, false)`) or answering a connection from its start (a
/// listener), until the host ends it: each host event that ends it is noted.
struct Linker {
    seen: Seen,
    link: bool,
}

impl LinkMachine for Linker {
    fn on_event(&mut self, ev: LinkEvent, now: f64) -> Vec<LinkAction> {
        let end = |s: &Seen, what: &str| {
            s.lock().unwrap().push(what.into());
            vec![LinkAction::End { tell: true, busy_after: BusyAfter::Now }]
        };
        match ev {
            LinkEvent::Start if self.link => vec![
                LinkAction::Lines(vec!["CONNECTED N0CALL N1CALL 2300".into()]),
                LinkAction::Linked,
                LinkAction::Wait { until: now + 0.2 },
            ],
            LinkEvent::HostDisconnect => end(&self.seen, "disconnect"),
            LinkEvent::HostAbort => end(&self.seen, "abort"),
            LinkEvent::HostDrop => end(&self.seen, "drop"),
            _ => vec![LinkAction::Wait { until: now + 0.2 }],
        }
    }
    fn queue(&self) -> QueueView {
        QueueView::default()
    }
    fn clean(&mut self, _: CleanDrop) {}
    fn at_rest(&self) -> bool {
        false
    }
}

/// The machines; `.1`: a call links at once.
struct Links(Seen, bool);

impl LinkFactory for Links {
    fn caller(&self, _: &LinkParams, _: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(Linker { seen: self.0.clone(), link: self.1 })
    }
    fn listener(&self, _: &LinkParams, _: Arc<dyn StreamClock>) -> Box<dyn LinkMachine> {
        Box::new(Linker { seen: self.0.clone(), link: false })
    }
}

struct Rig {
    hub: Arc<Hub>,
    engine: Arc<dyn HostEngine>,
    seen: Seen,
    activity: Seen,
    cmd: SocketAddr,
    _watch: Option<Watcher>,
}

fn rig(on: OnClientGone, wait: f64) -> Rig {
    rig_with(on, wait, true)
}

fn rig_with(on: OnClientGone, wait: f64, call_links: bool) -> Rig {
    let hub = Hub::new(Host::new(), None);
    *hub.capture.lock().unwrap() = Some(Vec::new());
    let input = Arc::new(Input::link());
    {
        let inp = input.clone();
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            let mut k = 0u64;
            loop {
                k += 1;
                sleep_until(t0 + k as f64 * 0.01);
                inp.feed(&z);
            }
        });
    }
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let seen: Seen = Arc::default();
    let e = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                        Box::new(StubMonitor::default()), Box::new(Links(seen.clone(), call_links)));
    e.start();
    let engine: Arc<dyn HostEngine> = e;
    let activity: Seen = Arc::default();
    {
        let a = activity.clone();
        hub.subscribe_events(move |ev| {
            if let HubEvent::Activity(x) = ev {
                a.lock().unwrap().push(x.text.clone());
            }
        });
    }
    let ports = Ports { bind: "127.0.0.1".into(), cmd: 0, kiss: None };
    let (cmd, _, _) = server::serve(&ports, hub.clone(), engine.clone(), Default::default()).unwrap();
    let watch = client_gone::start(&hub, &engine, on, wait);
    Rig { hub, engine, seen, activity, cmd, _watch: watch }
}

impl Rig {
    /// A command client that has sent `lines` and had each answered.
    fn client(&self, lines: &[&str]) -> TcpStream {
        let mut c = TcpStream::connect(self.cmd).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut buf = [0u8; 256];
        let _ = c.read(&mut buf).unwrap();
        for l in lines {
            c.write_all(format!("{l}\r").as_bytes()).unwrap();
            let mut got = Vec::new();
            while !got.split(|&b| b == b'\r').any(|x| x == b"OK") {
                let n = c.read(&mut buf).unwrap();
                assert!(n > 0, "{l}: closed");
                got.extend_from_slice(&buf[..n]);
            }
        }
        c
    }

    fn wait_until(&self, secs: f64, f: impl Fn(&Rig) -> bool) -> bool {
        let end = now() + secs;
        while now() < end {
            if f(self) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// CONNECTED sent and no DISCONNECTED since.
    fn linked(&self) -> bool {
        self.hub.status().state == "linked"
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    fn told(&self, text: &str) -> bool {
        self.activity.lock().unwrap().iter().any(|a| a == text)
    }

    fn lines(&self) -> Vec<String> {
        self.hub.capture.lock().unwrap().clone().unwrap().into_iter().flat_map(|(_, l)| l).collect()
    }
}

#[test]
fn a_link_is_disconnected_after_the_wait() {
    let r = rig(OnClientGone::Disconnect, 1.0);
    let c = r.client(&["MYCALL N0CALL", "CONNECT N0CALL N1CALL"]);
    assert!(r.wait_until(3.0, Rig::linked), "no link");
    let t0 = now();
    drop(c);
    assert!(r.wait_until(5.0, |r| !r.linked()), "still linked");
    let dt = now() - t0;
    assert!((0.9..2.0).contains(&dt), "ended {dt:.2} s after the client left");
    assert_eq!(r.seen(), vec!["disconnect"]);
    assert!(r.lines().iter().any(|l| l == "DISCONNECTED"), "{:?}", r.lines());
    assert!(r.told("No application connected for 1 s: disconnecting"), "{:?}", r.activity.lock().unwrap());
    let (_, t) = r.hub.cmd_departures();
    assert!(t > 0.0);
}

#[test]
fn a_client_back_within_the_wait_keeps_the_link() {
    let r = rig(OnClientGone::Disconnect, 1.5);
    let c = r.client(&["MYCALL N0CALL", "CONNECT N0CALL N1CALL"]);
    assert!(r.wait_until(3.0, Rig::linked), "no link");
    drop(c);
    thread::sleep(Duration::from_millis(500));
    let _c2 = r.client(&[]);
    thread::sleep(Duration::from_millis(2500));
    assert!(r.linked(), "the link ended");
    assert!(r.seen().is_empty(), "{:?}", r.seen());
    assert!(!r.activity.lock().unwrap().iter().any(|a| a.starts_with("No application")));
}

#[test]
fn keep_leaves_the_link_up() {
    let r = rig(OnClientGone::Keep, 0.5);
    let c = r.client(&["MYCALL N0CALL", "CONNECT N0CALL N1CALL"]);
    assert!(r.wait_until(3.0, Rig::linked), "no link");
    drop(c);
    thread::sleep(Duration::from_millis(2000));
    assert!(r.linked(), "the link ended");
    assert!(r.seen().is_empty(), "{:?}", r.seen());
}

#[test]
fn a_call_is_aborted_after_the_wait() {
    let r = rig_with(OnClientGone::Disconnect, 0.5, false);
    let c = r.client(&["MYCALL N0CALL", "CONNECT N0CALL N1CALL"]);
    assert!(r.wait_until(3.0, |r| r.engine.in_session()), "not calling");
    thread::sleep(Duration::from_millis(300));
    drop(c);
    assert!(r.wait_until(3.0, |r| !r.seen().is_empty()), "nothing done");
    assert_eq!(r.seen(), vec!["abort"]);
    assert!(r.wait_until(3.0, |r| !r.engine.in_session()), "the call goes on");
    assert!(!r.linked());
    assert!(r.told("No application connected for 0.5 s: aborting the session"), "{:?}", r.activity.lock().unwrap());
}

#[test]
fn an_incoming_connection_is_aborted() {
    let r = rig(OnClientGone::Disconnect, 0.5);
    let c = r.client(&["MYCALL N0CALL", "LISTEN ON"]);
    assert!(r.wait_until(3.0, |r| r.engine.in_session()), "not answering");
    assert!(!r.linked());
    drop(c);
    assert!(r.wait_until(3.0, |r| !r.seen().is_empty()), "nothing done");
    assert_eq!(r.seen()[0], "abort");
    assert!(r.told("No application connected for 0.5 s: aborting the session"), "{:?}", r.activity.lock().unwrap());
}

#[test]
fn leaving_while_idle_does_nothing() {
    let r = rig(OnClientGone::Disconnect, 0.2);
    let c = r.client(&["MYCALL N0CALL"]);
    drop(c);
    thread::sleep(Duration::from_millis(500));
    // a session started while no client is connected is not ended
    r.engine.control().connect("N0CALL", "N1CALL");
    assert!(r.wait_until(3.0, Rig::linked), "no link");
    thread::sleep(Duration::from_millis(800));
    assert!(r.linked());
    assert!(r.seen().is_empty(), "{:?}", r.seen());
}
