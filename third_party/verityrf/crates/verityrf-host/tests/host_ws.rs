//! The host interface over the status port's WebSocket (`/host`): the greeting and commands on
//! the command channel, data and KISS on theirs, the shared client slot with the TCP ports
//! (replace and reject, with their close codes), and a text message refused.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use verityrf_audio::output::{spawn_clock_writer, OutputShared, CHUNK};
use verityrf_audio::{now, sleep_until, Input, Output, BLOCK};
use verityrf_host::engine::{Engine, EngineConfig, HostEngine};
use verityrf_host::hub::{close, Hub, NewClient};
use verityrf_host::server::{self, Ports};
use verityrf_host::status::{self, StatusServer};
use verityrf_host::stub::{StubDsp, StubLinks, StubMonitor};
use verityrf_host::Host;
use verityrf_web::ws::{self, Message, Reader};

struct Rig {
    hub: Arc<Hub>,
    srv: StatusServer,
    engine: Arc<dyn HostEngine>,
}

fn rig(kiss: bool) -> Rig {
    let hub = Hub::new(Host::new(), None);
    let input = Arc::new(Input::link());
    {
        let inp = input.clone();
        thread::spawn(move || {
            let t0 = now();
            let z = vec![0f32; BLOCK];
            for k in 1u64.. {
                sleep_until(t0 + k as f64 * 0.01);
                inp.feed(&z);
            }
        });
    }
    let sh = OutputShared::new(0.04, CHUNK, Some(input.clone()));
    spawn_clock_writer(sh.clone(), None);
    assert!(sh.wait_started(2.0));
    let out = Arc::new(Output::new(sh, None));
    let engine: Arc<dyn HostEngine> = {
        let e = Engine::new(hub.clone(), input, out, EngineConfig::default(), Box::new(StubDsp::default()),
                            Box::new(StubMonitor::default()), Box::new(StubLinks));
        e.start();
        e
    };
    let opts = status::StatusOptions { bind: "127.0.0.1".into(), kiss, ..Default::default() };
    let srv = status::serve(&opts, hub.clone(), engine.clone()).unwrap();
    Rig { hub, srv, engine }
}

type Client = (TcpStream, Reader<BufReader<TcpStream>>);

fn connect(r: &Rig) -> Client {
    let t = ws::Target::parse(&r.srv.addr().to_string()).unwrap();
    ws::connect(&t, "/host", Duration::from_secs(2)).unwrap()
}

fn send(c: &mut Client, tag: u8, payload: &[u8]) {
    let mut m = vec![tag];
    m.extend_from_slice(payload);
    ws::client_send(&mut c.0, ws::OP_BINARY, &m).unwrap();
}

/// The bytes of channel `tag` until they contain `want` (other channels' messages skipped).
fn until(c: &mut Client, tag: u8, want: &[u8]) -> Vec<u8> {
    let end = Instant::now() + Duration::from_secs(10);
    let mut got = Vec::new();
    while Instant::now() < end {
        match c.1.next() {
            Ok(Message::Binary(b)) if b.first() == Some(&tag) => {
                got.extend_from_slice(&b[1..]);
                if got.windows(want.len()).any(|w| w == want) {
                    return got;
                }
            }
            Ok(Message::Close(code)) => panic!("closed ({code:?}) waiting for {:?}", String::from_utf8_lossy(want)),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => panic!("{e} waiting for {:?}", String::from_utf8_lossy(want)),
        }
    }
    panic!("no {:?} on channel {tag} (got {:?})", String::from_utf8_lossy(want), String::from_utf8_lossy(&got));
}

/// The close code the server sends next.
fn closed(c: &mut Client) -> Option<u16> {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        match c.1.next() {
            Ok(Message::Close(code)) => return code,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => return None,
        }
    }
    panic!("no close");
}

#[test]
fn commands_and_data_over_the_websocket() {
    let r = rig(false);
    let mut c = connect(&r);
    until(&mut c, 0x01, b"BUSY OFF\r");
    send(&mut c, 0x01, b"VERSION\r");
    until(&mut c, 0x01, b"VERSION VerityRF HF v4.9.1\r");
    // a command split over two messages
    send(&mut c, 0x01, b"LISTEN O");
    send(&mut c, 0x01, b"N\r");
    until(&mut c, 0x01, b"OK\r");
    assert!(r.hub.host().listen);
    // data from the link to the client
    r.hub.deliver_later(b"hello over the air".to_vec(), 0.0);
    assert_eq!(until(&mut c, 0x02, b"air"), b"hello over the air");
    let st = r.hub.status();
    assert!(st.cmd_client && st.data_client);
    assert!(st.cmd_peer.unwrap().starts_with("ws:"));
}

#[test]
fn kiss_channel_follows_the_kiss_port() {
    let r = rig(true);
    let mut c = connect(&r);
    until(&mut c, 0x01, b"BUSY OFF\r");
    let content = b"\x00test frame";
    r.hub.kiss_out(content);
    let f = verityrf_host::kiss::frame(content);
    assert_eq!(until(&mut c, 0x03, &f), f);
    assert_eq!(r.hub.status().kiss_clients, 1);
    // without the KISS port, no KISS client is added
    let r2 = rig(false);
    let mut c2 = connect(&r2);
    until(&mut c2, 0x01, b"BUSY OFF\r");
    assert_eq!(r2.hub.status().kiss_clients, 0);
}

#[test]
fn a_newer_client_replaces_the_websocket() {
    let r = rig(false);
    let mut a = connect(&r);
    until(&mut a, 0x01, b"BUSY OFF\r");
    let mut b = connect(&r);
    until(&mut b, 0x01, b"BUSY OFF\r");
    assert_eq!(closed(&mut a), Some(close::REPLACED));
    send(&mut b, 0x01, b"VERSION\r");
    until(&mut b, 0x01, b"VERSION VerityRF");
}

#[test]
fn a_second_client_is_rejected_across_transports() {
    let r = rig(false);
    r.hub.set_new_client(NewClient::Reject);
    let ports = Ports { bind: "127.0.0.1".into(), cmd: 0, kiss: None };
    let halt = Arc::new(server::Halt::default());
    let (ca, _, _) = server::serve(&ports, r.hub.clone(), r.engine.clone(), halt.clone()).unwrap();
    // a TCP command client holds the modem: a WebSocket client is rejected
    let mut tcp = TcpStream::connect(ca).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut buf = [0u8; 64];
    let n = tcp.read(&mut buf).unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("BUSY"));
    let mut w = connect(&r);
    assert_eq!(closed(&mut w), Some(close::REJECTED));
    // the TCP client still works
    tcp.write_all(b"VERSION\r").unwrap();
    let n = tcp.read(&mut buf).unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("VERSION VerityRF"));
    drop(tcp);
    // once it has gone, a WebSocket client is taken and a second one rejected
    let end = Instant::now() + Duration::from_secs(5);
    while r.hub.status().cmd_client && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
    let mut a = connect(&r);
    until(&mut a, 0x01, b"BUSY OFF\r");
    let mut b = connect(&r);
    assert_eq!(closed(&mut b), Some(close::REJECTED));
    send(&mut a, 0x01, b"VERSION\r");
    until(&mut a, 0x01, b"VERSION VerityRF");
    halt.stop();
}

#[test]
fn a_text_message_closes_with_a_protocol_error() {
    let r = rig(false);
    let mut c = connect(&r);
    until(&mut c, 0x01, b"BUSY OFF\r");
    ws::client_send(&mut c.0, ws::OP_TEXT, b"VERSION\r").unwrap();
    assert_eq!(closed(&mut c), Some(close::PROTOCOL));
    let end = Instant::now() + Duration::from_secs(5);
    while r.hub.status().cmd_client && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!r.hub.status().cmd_client);
}

#[test]
fn the_engine_stopping_closes_with_1001() {
    let r = rig(true);
    let mut c = connect(&r);
    until(&mut c, 0x01, b"BUSY OFF\r");
    r.hub.close_clients();
    assert_eq!(closed(&mut c), Some(close::STOPPING));
}
