//! The host interface over one WebSocket (`GET /host` on the status port): the command, data
//! and KISS ports' byte streams carried by binary messages, each message's first byte naming
//! the channel.
//!
//! * `0x01` command: the command port's bytes (CR-terminated lines, both ways)
//! * `0x02` data: the data port's bytes
//! * `0x03` KISS: the KISS port's bytes (escaped frames with their FENDs); the modem sends one
//!   frame per message. Served only when the KISS port is (`host.kiss_port` not 0); otherwise
//!   nothing is sent on it and what arrives on it is ignored.
//! * `0x04` rig: Hamlib's rigctld protocol, as `rigctld` speaks it, on the radio the engine
//!   controls through Hamlib ([`verityrf_audio::rigserve::Session`]: the same commands, answers
//!   and safety gate as the `[rig] serve` TCP server). A session starts with the first
//!   message on the channel and ends (its key released) when the WebSocket closes, at `q`, or
//!   at a line over 512 bytes or not text; the next message then starts a new one. With no rig
//!   under Hamlib control every command answers `RPRT -11`.
//!
//! Message boundaries carry no meaning within a channel. Other first bytes are ignored. A
//! WebSocket client holds the command and data ports together under `host.new_client`, with the
//! TCP clients: rejected, it is closed with 4002; replaced by a newer client, with 4001; when the
//! engine stops, with 1001. A text message closes it with 4003. The modem sends a ping every
//! 30 s; IAMALIVE keeps coming on the command channel as on the TCP port.

use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use verityrf_web::ws::{self, Message};
use verityrf_web::Conn;

use crate::hub::{close, Client, Hub, WsWriter};
use crate::engine::HostEngine;
use crate::kiss::KissReader;
use crate::protocol::LineReader;
use crate::server::{command_bytes, data_bytes, greeting, kiss_bytes};

pub const COMMAND: u8 = 0x01;
pub const DATA: u8 = 0x02;
pub const KISS: u8 = 0x03;
pub const RIG: u8 = 0x04;

/// How often the modem pings the client.
const PING_EVERY: Duration = Duration::from_secs(30);

/// Serve one host WebSocket on `conn` until either side closes (`kiss`: the KISS channel is
/// served).
pub fn serve(mut conn: Conn, hub: Arc<Hub>, engine: Arc<dyn HostEngine>, kiss: bool) {
    let head = match ws::handshake(&conn.req) {
        Ok(h) => h,
        Err(r) => {
            conn.respond(&r);
            return;
        }
    };
    use std::io::Write;
    if conn.stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let _ = conn.reader.get_ref().set_read_timeout(None);
    let Ok(ws_stream) = conn.stream.try_clone() else { return };
    let w = WsWriter::new(ws_stream);
    let (peer, port) = (conn.peer, conn.stream.local_addr().map(|a| a.port()).unwrap_or(0));
    if !hub.join_cmd_client(Client::websocket(w.clone(), COMMAND, peer, port)) {
        return;
    }
    if !hub.join_data_client(Client::websocket(w.clone(), DATA, peer, port)) {
        hub.cmd_gone(peer);
        w.close(close::REJECTED, "another client holds the modem");
        return;
    }
    if kiss {
        hub.add_kiss_client(Client::websocket(w.clone(), KISS, peer, port));
    }
    if !hub.host().fm {
        hub.send1(&greeting(engine.view()));
    }
    let done = Arc::new(AtomicBool::new(false));
    {
        let (w, done) = (w.clone(), done.clone());
        let _ = thread::Builder::new().name("verityrf-host-ws-ping".into()).spawn(move || {
            let step = Duration::from_millis(250);
            let mut waited = Duration::ZERO;
            while !done.load(Ordering::Relaxed) {
                thread::sleep(step);
                waited += step;
                if waited >= PING_EVERY {
                    waited = Duration::ZERO;
                    if w.ping().is_err() {
                        break;
                    }
                }
            }
        });
    }
    let (mut lines, mut frames) = (LineReader::default(), KissReader::default());
    let mut rig: Option<mpsc::Sender<Vec<u8>>> = None;
    let mut rd = ws::Reader::server(&mut conn.reader);
    loop {
        match rd.next() {
            Ok(Message::Binary(b)) => match b.split_first() {
                Some((&COMMAND, rest)) => command_bytes(&hub, &engine, &mut lines, rest),
                Some((&DATA, rest)) => data_bytes(&hub, &engine, rest),
                Some((&KISS, rest)) if kiss => kiss_bytes(&hub, &engine, &mut frames, rest),
                Some((&RIG, rest)) => {
                    // a session that ended (`q`, or a line it refused) is followed by a new one
                    if let Err(mpsc::SendError(b)) = rig.as_ref().map_or(Err(mpsc::SendError(rest.to_vec())), |tx| tx.send(rest.to_vec())) {
                        let tx = rig_session(w.clone());
                        let _ = tx.send(b);
                        rig = Some(tx);
                    }
                }
                _ => {}
            },
            Ok(Message::Text(_)) => {
                w.close(close::PROTOCOL, "binary messages only");
                break;
            }
            Ok(Message::Ping(p)) => w.pong(&p),
            Ok(Message::Pong(_)) => {}
            Ok(Message::Close(_)) => {
                w.close(1000, "");
                break;
            }
            Err(_) => break,
        }
    }
    done.store(true, Ordering::Relaxed);
    // the rig session's thread ends, and releases its key, when its sender is gone
    drop(rig);
    hub.cmd_gone(peer);
    hub.data_gone(peer);
    if kiss {
        hub.kiss_gone(peer);
    }
    w.close(1000, "");
    let _ = conn.stream.shutdown(Shutdown::Both);
}

/// The rig channel's session, in a thread of its own (a command waits for the radio; the
/// other channels do not wait for it): the bytes sent to it go to the session, its answers
/// to the client on the rig channel. The session ends when the sender is dropped, or when the
/// client ends it (`q`) or sends a line the session refuses.
fn rig_session(w: Arc<WsWriter>) -> mpsc::Sender<Vec<u8>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let _ = thread::Builder::new().name("verityrf-host-ws-rig".into()).spawn(move || {
        let mut s = verityrf_audio::rigserve::Session::current();
        for b in rx {
            match s.input(&b) {
                Ok(out) => {
                    if !out.is_empty() && w.send(RIG, &out).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    log::warn!("host WebSocket: rig channel: {e}; its session ends");
                    break;
                }
            }
            if s.ended() {
                break;
            }
        }
    });
    tx
}
