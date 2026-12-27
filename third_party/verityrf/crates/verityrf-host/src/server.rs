//! The TCP side: the command port (one client at a time; a new one replaces the old, the link
//! goes on, or with `host.new_client = "reject"` is closed at once while one is connected;
//! `BUSY ON|OFF` to each new client first), the data port (command port + 1; one client, the
//! same policy), the KISS port (when enabled; any number of clients) and IAMALIVE every 60 s
//! whatever the state. Served until the halt flag is set: the ports are then closed.

use std::io::{self, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use verityrf_audio::now;

use crate::commands::EngineView;
use crate::engine::HostEngine;
use crate::hub::{Hub, HubOut};
use crate::kiss::{self, KissReader};
use crate::protocol::{LineReader, ALIVE_EVERY};

/// The first line to a new command client: the busy detector's state.
pub fn greeting(v: EngineView) -> String {
    if v.busy { "BUSY ON" } else { "BUSY OFF" }.to_string()
}

#[derive(Debug, Clone)]
pub struct Ports {
    pub bind: String,
    pub cmd: u16,
    /// The KISS port (None: not served).
    pub kiss: Option<u16>,
}

fn listen(bind: &str, port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((bind, port))
}

/// How often a listener looks at the halt flag between connections, s.
const HALT_POLL: f64 = 0.05;

/// Ends `serve`: `stop` sets the flag and returns once every listener has closed its port.
#[derive(Default)]
pub struct Halt {
    flag: AtomicBool,
    listeners: std::sync::Mutex<Vec<thread::JoinHandle<()>>>,
}

impl Halt {
    fn on(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Stop serving: the listeners close (their ports are free when this returns).
    pub fn stop(&self) {
        self.flag.store(true, Ordering::SeqCst);
        let hs = std::mem::take(&mut *self.listeners.lock().unwrap_or_else(|e| e.into_inner()));
        for h in hs {
            let _ = h.join();
        }
    }
}

/// Bind the ports and serve them on threads of their own until `halt` is set (the listeners
/// then close; the clients are shut by `Hub::close_clients`); returns the bound addresses
/// (command, data, KISS).
pub fn serve(ports: &Ports, hub: Arc<Hub>, engine: Arc<dyn HostEngine>, halt: Arc<Halt>)
             -> io::Result<(SocketAddr, SocketAddr, Option<SocketAddr>)> {
    let lc = listen(&ports.bind, ports.cmd)?;
    let cmd_addr = lc.local_addr()?;
    let ld = listen(&ports.bind, cmd_addr.port() + 1)?;
    let data_addr = ld.local_addr()?;
    let lk = match ports.kiss {
        Some(p) => Some(listen(&ports.bind, p)?),
        None => None,
    };
    let kiss_addr = lk.as_ref().map(|l| l.local_addr()).transpose()?;
    {
        let (h, e) = (hub.clone(), engine.clone());
        accept(lc, halt.clone(), move |s| cmd_client(s, h.clone(), e.clone()))?;
    }
    {
        let (h, e) = (hub.clone(), engine.clone());
        accept(ld, halt.clone(), move |s| data_client(s, h.clone(), e.clone()))?;
    }
    if let Some(l) = lk {
        let (h, e) = (hub.clone(), engine.clone());
        accept(l, halt.clone(), move |s| kiss_client(s, h.clone(), e.clone()))?;
    }
    let h = hub.clone();
    thread::Builder::new().name("verityrf-alive".into()).spawn(move || {
        let mut next = now() + ALIVE_EVERY;
        while !halt.on() {
            thread::sleep(Duration::from_secs_f64(HALT_POLL * 4.0));
            if now() >= next {
                h.send1("IAMALIVE");
                next += ALIVE_EVERY;
            }
        }
    })?;
    Ok((cmd_addr, data_addr, kiss_addr))
}

/// Take connections on `l` until `halt` is set, then close it; each on a thread of its own.
fn accept(l: TcpListener, halt: Arc<Halt>, f: impl Fn(TcpStream) + Send + Sync + Clone + 'static)
          -> io::Result<()> {
    l.set_nonblocking(true)?;
    let h2 = halt.clone();
    let t = thread::spawn(move || {
        while !h2.on() {
            match l.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let _ = s.set_nodelay(true);
                    let f = f.clone();
                    thread::spawn(move || f(s));
                }
                Err(_) => thread::sleep(Duration::from_secs_f64(HALT_POLL)),
            }
        }
    });
    halt.listeners.lock().unwrap_or_else(|e| e.into_inner()).push(t);
    Ok(())
}

fn cmd_client(mut s: TcpStream, hub: Arc<Hub>, engine: Arc<dyn HostEngine>) {
    let Ok(peer) = s.peer_addr() else { return };
    let Ok(w) = s.try_clone() else { return };
    if !hub.join_cmd(w, peer) {
        return;
    }
    // (in FM mode nothing is sent to a new client)
    if !hub.host().fm {
        hub.send1(&greeting(engine.view()));
    }
    let mut rd = LineReader::default();
    let mut buf = [0u8; 4096];
    loop {
        let n = match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        command_bytes(&hub, &engine, &mut rd, &buf[..n]);
    }
    hub.cmd_gone(peer);
}

/// Bytes from a command client (either transport): each complete CR-terminated line to the
/// host's command handling.
pub fn command_bytes(hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, rd: &mut LineReader, bytes: &[u8]) {
    for line in rd.feed(bytes) {
        hub.logline(">", &line, now());
        let mut out = HubOut(hub.clone());
        let mut eng = engine.control();
        hub.host().command(&line, eng.as_mut(), &mut out);
    }
}

/// Bytes from a data client (either transport): to the engine's send queue.
pub fn data_bytes(hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, bytes: &[u8]) {
    let hex: String = bytes.iter().take(64).map(|b| format!("{b:02x}")).collect();
    hub.logline("D>", &format!("{} {hex}", bytes.len()), now());
    engine.write(bytes);
}

/// Bytes from a KISS client (either transport): each complete frame that the KISS rules accept
/// broadcast by the engine.
pub fn kiss_bytes(hub: &Arc<Hub>, engine: &Arc<dyn HostEngine>, rd: &mut KissReader, bytes: &[u8]) {
    for content in rd.feed(bytes) {
        let ok = kiss::accepted(&content);
        let hex: String = content.iter().map(|b| format!("{b:02x}")).collect();
        hub.logline("K>", &format!("{} {hex}{}", content.len(), if ok { "" } else { " (refused)" }), now());
        if ok {
            engine.broadcast(content);
        }
    }
}

fn data_client(mut s: TcpStream, hub: Arc<Hub>, engine: Arc<dyn HostEngine>) {
    let Ok(peer) = s.peer_addr() else { return };
    let Ok(w) = s.try_clone() else { return };
    if !hub.join_data(w, peer) {
        return;
    }
    let mut buf = vec![0u8; 65536];
    loop {
        let n = match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        data_bytes(&hub, &engine, &buf[..n]);
    }
    hub.data_gone(peer);
}

fn kiss_client(mut s: TcpStream, hub: Arc<Hub>, engine: Arc<dyn HostEngine>) {
    let Ok(peer) = s.peer_addr() else { return };
    let Ok(w) = s.try_clone() else { return };
    hub.add_kiss(w, peer);
    let mut rd = KissReader::default();
    let mut buf = [0u8; 4096];
    loop {
        let n = match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        kiss_bytes(&hub, &engine, &mut rd, &buf[..n]);
    }
    hub.kiss_gone(peer);
}
