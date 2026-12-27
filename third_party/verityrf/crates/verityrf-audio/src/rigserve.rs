//! Hamlib's rigctld protocol on the rig VerityRF owns, for other programs (Pat, VarAC, WSJT-X,
//! loggers; Hamlib's NET rigctl, model 2): the TCP server (`[rig] serve`) and the byte-stream
//! [`Session`] it runs per client, which the status port's `/host` WebSocket runs too.
//!
//! A session takes the protocol as rigctld reads it: one command per line or several on a line
//! (`f m`), short (`f`) or long (`\get_freq`) names, a `+` (or another punctuation character)
//! before a command for the extended answer, `\set_vfo_opt` for VFO arguments, `q` / `Q` to end.
//! Each command is run by Hamlib's own rigctld parser (`rigctl_parse`, linked in) on the rig
//! thread ([`RigHandle`]), so the commands, their arguments and their answers are those of
//! rigctld for this radio (`\dump_caps`, `\dump_state` included), behind a gate:
//!
//! - PTT (`T`, `\set_ptt`) keys through VerityRF's guarded PTT ([`GuardHandle`]: the max key-down
//!   watchdog and the panic release cover a client's key, released when the session ends); `t`
//!   answers the key VerityRF holds. A key held by VerityRF or another session is neither
//!   taken over nor released (`RPRT -9`).
//! - Reads go to the radio whenever VerityRF's own reads are not held, also while it transmits,
//!   tunes, is in a link or hears the channel busy (held next to a PTT command, before a key and
//!   before a known release, and by a link's gap rule). Held, frequency and mode reads (`f`,
//!   `m`) and VFO and split reads (`v`, `s`) answer the last values read, other reads `RPRT -9`.
//! - Changes (every `set_*`, `vfo_op`, `scan`, `send_*`, morse, voice memory, DTMF, raw
//!   commands) are refused with `RPRT -9` while VerityRF is in a link or transmits (a busy
//!   channel does not stop them) or another keyed the transmitter, and with `RPRT -11` while the rig is read-only (`rig.control = "read"`).
//! - The `/host` WebSocket's session ([`Session::current`]; its client holds the engine's command
//!   and data channels, so it owns the link) may also change the frequency, mode and VFO (`F`,
//!   `M`, `V`) during a link: between transmissions, when the engine's own reads may go out
//!   (no one keyed, no key near, no tune, the link's gap rule), waiting up to 3 s for such a
//!   gap, else `RPRT -9`; `RPRT -11` with `[rig] split` on. TCP server sessions never may.
//! - Commands that would change how VerityRF talks to the radio, stop or hold the process or
//!   the rig thread, or switch the radio off, answer `RPRT -11` (see [`Class`]).
//! - The rig's frequency offset (`[rig] freq_offset_hz`) is added to a frequency argument
//!   (`F`, `I`, `K`) and taken off a frequency answered (`f`, `i`, `k`, `\\get_vfo_info`), so
//!   clients see the frequencies VerityRF shows.
//! - Commands that only read Hamlib's own tables (`\dump_caps`, `\dump_state`, `\chk_vfo`, a
//!   `?` argument, ...) are answered at any time.
//! - No rig under Hamlib control: every command answers `RPRT -11`; an unknown command
//!   answers `RPRT -11` too.
//!
//! The server fails safely: a port in use or a refused bind is one warning and no server (the
//! engine carries on); a client that sends something that is not text or an over-long line
//! is dropped.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use verityrf_hamlib_sys as h;

use crate::hamlib::{RigHandle, vfo_name};
use crate::ptt::{GuardHandle, WeakGuard};

/// Clients served at once.
pub const MAX_CLIENTS: usize = 8;
/// The longest command line taken.
pub const MAX_LINE: usize = 512;

/// The server's state, for the status port and Settings.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ServeState {
    /// Listening.
    pub on: bool,
    /// Where it listens ("0.0.0.0:4532"), or was asked to.
    pub bind: String,
    pub clients: usize,
    /// Why it is not listening ("" while it is).
    pub error: String,
}

static STATE: Mutex<Option<ServeState>> = Mutex::new(None);

/// The running server's state (None: none was started).
pub fn state() -> Option<ServeState> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_state(s: Option<ServeState>) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// The server: stops (and releases any client's key) when dropped.
pub struct RigServer {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    addr: Option<SocketAddr>,
}

impl RigServer {
    /// Serve `rig` on `bind` ("0.0.0.0:4532"). Never fails: a bind that does not work leaves
    /// the server off with one warning and the reason in its state.
    pub fn start(bind: &str, rig: RigHandle, ptt: Option<GuardHandle>) -> RigServer {
        let stop = Arc::new(AtomicBool::new(false));
        let listener = bind.to_socket_addrs().map_err(|e| e.to_string())
            .and_then(|mut a| a.next().ok_or_else(|| "no address".to_string()))
            .and_then(|a| TcpListener::bind(a).map_err(|e| match e.kind() {
                io::ErrorKind::AddrInUse => format!("port in use (another rigctld?): {e}"),
                _ => e.to_string(),
            }));
        let listener = match listener {
            Ok(l) => l,
            Err(e) => {
                log::warn!("rigctld server not started on {bind}: {e}; VerityRF carries on without it");
                set_state(Some(ServeState { on: false, bind: bind.to_string(), clients: 0, error: e }));
                return RigServer { stop, thread: None, addr: None };
            }
        };
        let addr = listener.local_addr().ok();
        let _ = listener.set_nonblocking(true);
        let shown = addr.map(|a| a.to_string()).unwrap_or_else(|| bind.to_string());
        log::info!("rigctld server on {shown}{} for {} (Hamlib NET rigctl, model 2)",
                   if shown.starts_with("0.0.0.0") || shown.starts_with("[::]") { " (every interface, no password)" } else { "" },
                   rig.describe());
        set_state(Some(ServeState { on: true, bind: shown, clients: 0, error: String::new() }));
        let st = stop.clone();
        let thread = std::thread::Builder::new().name("verityrf-rigctld".into()).spawn(move || {
            let clients = Arc::new(AtomicUsize::new(0));
            let mut handles = Vec::new();
            while !st.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((s, peer)) => {
                        if clients.load(Ordering::Relaxed) >= MAX_CLIENTS {
                            log::warn!("rigctld server: {peer} refused: {MAX_CLIENTS} clients already");
                            continue;
                        }
                        clients.fetch_add(1, Ordering::Relaxed);
                        update_clients(&clients);
                        let (rig, ptt, st, cl) = (rig.clone(), ptt.clone(), st.clone(), clients.clone());
                        handles.push(std::thread::spawn(move || {
                            log::info!("rigctld server: client {peer}");
                            let mut c = Session::new(rig, ptt);
                            if let Err(e) = serve(s, &mut c, &st) {
                                log::warn!("rigctld server: client {peer} dropped: {e}");
                            }
                            drop(c);
                            cl.fetch_sub(1, Ordering::Relaxed);
                            update_clients(&cl);
                        }));
                        handles.retain(|h| !h.is_finished());
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                    Err(e) => {
                        log::warn!("rigctld server: accept: {e}");
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            for h in handles {
                let _ = h.join();
            }
        }).ok();
        RigServer { stop, thread, addr }
    }

    /// Where it listens (None: not listening).
    pub fn addr(&self) -> Option<SocketAddr> {
        self.addr
    }
}

fn update_clients(n: &AtomicUsize) {
    if let Some(s) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.clients = n.load(Ordering::Relaxed);
    }
}

/// How long dropping a `RigServer` waits for its listener and client threads (a client's rig
/// command is bounded by the rig's own timeouts).
const SERVER_CLOSE_WAIT: Duration = Duration::from_secs(15);

impl Drop for RigServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            if !crate::rt::join_within(t, SERVER_CLOSE_WAIT) {
                log::error!("rigctld server: its clients did not end within {} s: left running",
                            SERVER_CLOSE_WAIT.as_secs());
            }
        }
        set_state(None);
    }
}

/// One client's rigctld connection.
fn serve(s: TcpStream, sess: &mut Session, stop: &AtomicBool) -> io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut w = s.try_clone()?;
    let mut r = s;
    let mut b = [0u8; 1024];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let n = match r.read(&mut b) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => continue,
            Err(e) => return Err(e),
        };
        let out = sess.input(&b[..n]).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if !out.is_empty() {
            w.write_all(&out)?;
        }
        if sess.ended() {
            return Ok(());
        }
    }
}

/// Hamlib's error codes as rigctld answers them.
const RPRT_EINVAL: i32 = -1;
const RPRT_ETIMEOUT: i32 = -5;
const RPRT_EIO: i32 = -6;
const RPRT_ERJCTED: i32 = -9;
const RPRT_ENAVAIL: i32 = -11;

/// How long a command waits for VerityRF's reads to be allowed again (just after a PTT
/// command) before it is refused.
const GATE_WAIT: Duration = Duration::from_secs(1);
/// How long a retune during a link (`Session::current`) waits for a gap between transmissions.
const LINK_SET_WAIT: Duration = Duration::from_secs(3);
/// How long a command may take on the rig thread.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// What a rigctld command may do to the radio, and when it is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Reads only Hamlib's tables or the session's own settings: run at any time.
    Local,
    /// Reads the radio: run while VerityRF's own reads are not held (also while it transmits
    /// or is in a link).
    Read,
    /// Changes the radio (or makes it transmit): run while VerityRF is idle, no one else keyed
    /// the transmitter and the rig is not read-only.
    Set,
    /// Never run (`RPRT -11`): `set_conf` (changes how VerityRF talks to the radio), `halt` (ends
    /// the process), `pause` (holds the rig thread, and VerityRF's PTT with it), `set_cache`
    /// (VerityRF reads the radio, not Hamlib's cache), `set_lock_mode` (makes Hamlib skip
    /// frequency changes, VerityRF's own too), `set_gpio` (keys a CM108 GPIO outside the guarded
    /// PTT), `test` (Hamlib's test routines), `reset` (restarts or clears the radio), and
    /// `set_powerstat` other than 1 (switches the radio off or to standby).
    Never,
}

/// rigctld's argument flags (tests/rigctl_parse.c).
const ARG_OUT: u16 = 0x01aa;
const ARG_IN_LINE: u16 = 0x4000;
const ARG_NOVFO: u16 = 0x8000;

/// One command of rigctld's table: its byte (a letter, or the code of a long-name-only one),
/// long name, argument flags, number of arguments read and class.
#[derive(Debug, Clone, Copy)]
pub struct Cmd {
    pub cmd: u8,
    pub name: &'static str,
    flags: u16,
    nin: usize,
    pub class: Class,
}

/// rigctld's commands, as Hamlib's rigctl_parse lists them.
pub const CMDS: &[Cmd] = &[
    Cmd { cmd: b'F', name: "set_freq", flags: 0x0001, nin: 1, class: Class::Set },
    Cmd { cmd: b'f', name: "get_freq", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'M', name: "set_mode", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'm', name: "get_mode", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'I', name: "set_split_freq", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'i', name: "get_split_freq", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'X', name: "set_split_mode", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'x', name: "get_split_mode", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'K', name: "set_split_freq_mode", flags: 0x0055, nin: 3, class: Class::Set },
    Cmd { cmd: b'k', name: "get_split_freq_mode", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'S', name: "set_split_vfo", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b's', name: "get_split_vfo", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'N', name: "set_ts", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'n', name: "get_ts", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'L', name: "set_level", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'l', name: "get_level", flags: 0x0009, nin: 1, class: Class::Read },
    Cmd { cmd: b'U', name: "set_func", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'u', name: "get_func", flags: 0x0009, nin: 1, class: Class::Read },
    Cmd { cmd: b'P', name: "set_parm", flags: 0x8055, nin: 2, class: Class::Set },
    Cmd { cmd: b'p', name: "get_parm", flags: 0x8009, nin: 1, class: Class::Read },
    Cmd { cmd: b'G', name: "vfo_op", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'g', name: "scan", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'A', name: "set_trn", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: b'a', name: "get_trn", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'R', name: "set_rptr_shift", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'r', name: "get_rptr_shift", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'O', name: "set_rptr_offs", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'o', name: "get_rptr_offs", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'C', name: "set_ctcss_tone", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'c', name: "get_ctcss_tone", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'D', name: "set_dcs_code", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'd', name: "get_dcs_code", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0x90, name: "set_ctcss_sql", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x91, name: "get_ctcss_sql", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0x92, name: "set_dcs_sql", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x93, name: "get_dcs_sql", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'V', name: "set_vfo", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: b'v', name: "get_vfo", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'T', name: "set_ptt", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b't', name: "get_ptt", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'E', name: "set_mem", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'e', name: "get_mem", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'H', name: "set_channel", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: b'h', name: "get_channel", flags: 0x8055, nin: 2, class: Class::Set },
    Cmd { cmd: b'B', name: "set_bank", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'_', name: "get_info", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'J', name: "set_rit", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'j', name: "get_rit", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'Z', name: "set_xit", flags: 0x0055, nin: 1, class: Class::Set },
    Cmd { cmd: b'z', name: "get_xit", flags: 0x01aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'Y', name: "set_ant", flags: 0x0055, nin: 2, class: Class::Set },
    Cmd { cmd: b'y', name: "get_ant", flags: 0x0009, nin: 1, class: Class::Read },
    Cmd { cmd: 0x87, name: "set_powerstat", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x88, name: "get_powerstat", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0x89, name: "send_dtmf", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x8a, name: "recv_dtmf", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: b'w', name: "send_cmd", flags: 0xc009, nin: 1, class: Class::Set },
    Cmd { cmd: b'W', name: "send_cmd_rx", flags: 0x805d, nin: 2, class: Class::Set },
    Cmd { cmd: b'*', name: "reset", flags: 0x8055, nin: 1, class: Class::Never },
    Cmd { cmd: b'b', name: "send_morse", flags: 0xc055, nin: 1, class: Class::Set },
    Cmd { cmd: 0xbb, name: "stop_morse", flags: 0x8000, nin: 0, class: Class::Set },
    Cmd { cmd: 0xbc, name: "wait_morse", flags: 0x8000, nin: 0, class: Class::Set },
    Cmd { cmd: 0x94, name: "send_voice_mem", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0xab, name: "stop_voice_mem", flags: 0x8000, nin: 0, class: Class::Set },
    Cmd { cmd: 0x8b, name: "get_dcd", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0x97, name: "uplink", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x8d, name: "set_twiddle", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0x8e, name: "get_twiddle", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0x95, name: "set_cache", flags: 0x8055, nin: 1, class: Class::Never },
    Cmd { cmd: 0x96, name: "get_cache", flags: 0x81aa, nin: 0, class: Class::Local },
    Cmd { cmd: b'2', name: "power2mW", flags: 0x8017, nin: 3, class: Class::Local },
    Cmd { cmd: b'4', name: "mW2power", flags: 0x8017, nin: 3, class: Class::Local },
    Cmd { cmd: b'1', name: "dump_caps", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: b'3', name: "dump_conf", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: 0x8f, name: "dump_state", flags: 0x81aa, nin: 0, class: Class::Local },
    Cmd { cmd: 0xf0, name: "chk_vfo", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: 0xf2, name: "set_vfo_opt", flags: 0x8055, nin: 1, class: Class::Local },
    Cmd { cmd: 0xf3, name: "get_vfo_info", flags: 0x8101, nin: 1, class: Class::Read },
    Cmd { cmd: 0xf5, name: "get_rig_info", flags: 0x81aa, nin: 0, class: Class::Read },
    Cmd { cmd: 0xf4, name: "get_vfo_list", flags: 0x81aa, nin: 0, class: Class::Local },
    Cmd { cmd: 0xf6, name: "get_modes", flags: 0x81aa, nin: 0, class: Class::Local },
    Cmd { cmd: 0xf9, name: "get_clock", flags: 0x8000, nin: 0, class: Class::Read },
    Cmd { cmd: 0xf8, name: "set_clock", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0xf1, name: "halt", flags: 0x8000, nin: 0, class: Class::Never },
    Cmd { cmd: 0x8c, name: "pause", flags: 0x8055, nin: 1, class: Class::Never },
    Cmd { cmd: 0x98, name: "password", flags: 0x8055, nin: 1, class: Class::Set },
    Cmd { cmd: 0xa0, name: "set_separator", flags: 0x8055, nin: 1, class: Class::Local },
    Cmd { cmd: 0xa1, name: "get_separator", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: 0xa2, name: "set_lock_mode", flags: 0x8055, nin: 1, class: Class::Never },
    Cmd { cmd: 0xa3, name: "get_lock_mode", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: 0xf7, name: "get_mode_bandwidths", flags: 0x8055, nin: 1, class: Class::Local },
    Cmd { cmd: 0xa4, name: "send_raw", flags: 0x8025, nin: 2, class: Class::Set },
    Cmd { cmd: 0xa5, name: "client_version", flags: 0x8001, nin: 1, class: Class::Local },
    Cmd { cmd: 0xa8, name: "hamlib_version", flags: 0x8000, nin: 0, class: Class::Local },
    Cmd { cmd: 0xaa, name: "set_gpio", flags: 0x8055, nin: 2, class: Class::Never },
    Cmd { cmd: 0xa9, name: "get_gpio", flags: 0x8003, nin: 1, class: Class::Read },
    Cmd { cmd: 0xac, name: "set_conf", flags: 0x8055, nin: 2, class: Class::Never },
    Cmd { cmd: 0xad, name: "get_conf", flags: 0x8009, nin: 1, class: Class::Local },
    Cmd { cmd: 0xa7, name: "test", flags: 0x8055, nin: 1, class: Class::Never },
];

/// The command `c` (a short letter) or `\name`.
fn lookup_byte(c: u8) -> Option<&'static Cmd> {
    CMDS.iter().find(|x| x.cmd == c)
}

fn lookup_name(n: &str) -> Option<&'static Cmd> {
    CMDS.iter().find(|x| x.name == n)
}

/// A key holder's id per session (`GuardHandle::set_by`).
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

enum Source {
    /// A rig and the guarded PTT that keys it.
    Fixed(RigHandle, Option<GuardHandle>),
    /// The engine's rig and its guarded PTT, looked up at each command.
    Current,
}

/// One client's rigctld session: bytes in ([`Session::input`]), rigctld's answers out. Its key
/// is released when it ends (dropped).
pub struct Session {
    src: Source,
    st: h::RigctlState,
    buf: Vec<u8>,
    id: u64,
    /// The guarded PTT this session keyed through.
    keyed: Option<WeakGuard>,
    ended: bool,
    /// The session belongs to the client that holds the engine's command and data channels
    /// (the status port's `/host` WebSocket): it may change the frequency, mode and VFO during
    /// a link, between transmissions. Set by `Session::current` only.
    link_owner: bool,
}

/// The commands whose arguments or answers carry a frequency of the radio's (the first number
/// of each): the rig's frequency offset is added to the argument and taken off the answer.
const FREQ_CMDS: &[&str] = &["set_freq", "get_freq", "set_split_freq", "get_split_freq",
                             "set_split_freq_mode", "get_split_freq_mode", "get_vfo_info"];

/// The command as Hamlib's parser reads it, a frequency argument plus `off` Hz.
fn command_text(p: &Parsed, off: f64) -> String {
    let mut text = String::new();
    if let Some(c) = p.prefix {
        text.push(c);
    }
    text.push('\\');
    text += p.cmd.name;
    if let Some(v) = p.vfo {
        text.push(' ');
        text += v;
    }
    let shift = off != 0.0 && p.cmd.name.starts_with("set_") && FREQ_CMDS.contains(&p.cmd.name);
    for (i, a) in p.args.iter().enumerate() {
        text.push(' ');
        match a.parse::<f64>() {
            Ok(f) if shift && i == 0 && f.is_finite() => text += &format!("{:.0}", f + off),
            _ => text += a,
        }
    }
    text
}

/// Hamlib's answer with its first number (not an `RPRT` code) less `off`: the frequency read,
/// or a set command's echoed argument.
fn answer_less(out: &[u8], off: f64) -> Vec<u8> {
    let Ok(s) = std::str::from_utf8(out) else { return out.to_vec() };
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let starts = (b[i].is_ascii_digit() || (b[i] == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit)))
            && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.' || b[i - 1] == b'-'));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        if s[..i].ends_with("RPRT ") {
            return out.to_vec();
        }
        return match s[i..j].parse::<f64>() {
            Ok(f) => format!("{}{:.0}{}", &s[..i], f - off, &s[j..]).into_bytes(),
            Err(_) => out.to_vec(),
        };
    }
    out.to_vec()
}

/// One command read from a line.
struct Parsed<'a> {
    prefix: Option<char>,
    cmd: &'static Cmd,
    vfo: Option<&'a str>,
    args: Vec<&'a str>,
}

impl Session {
    /// A session on `rig`, keying through `ptt` (None: `T` answers `RPRT -11`).
    pub fn new(rig: RigHandle, ptt: Option<GuardHandle>) -> Session {
        Session::with(Source::Fixed(rig, ptt), false)
    }

    /// A session on the engine's rig ([`crate::hamlib::current`]) and the guarded PTT that keys
    /// it ([`crate::ptt::rig_guard`]), looked up at each command: a rig or PTT that went with
    /// an engine restart is never used. The session is the link owner's (the `/host`
    /// WebSocket's client holds the command and data channels): `F`, `M` and `V` are run during
    /// a link too, between transmissions ([`Session::link_change`]).
    pub fn current() -> Session {
        Session::with(Source::Current, true)
    }

    fn with(src: Source, link_owner: bool) -> Session {
        Session { src, st: h::RigctlState::default(), buf: Vec::new(), id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                  keyed: None, ended: false, link_owner }
    }

    /// The session ended (`q` / `Q`).
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Bytes from the client: the answers to the lines they complete (a line ends at LF or
    /// CR). An error (a line over `MAX_LINE`, or not text) means the client is to be dropped.
    pub fn input(&mut self, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        for &b in data {
            if self.ended {
                break;
            }
            if b == b'\n' || b == b'\r' {
                let line = std::mem::take(&mut self.buf);
                let line = String::from_utf8(line).map_err(|_| "not text".to_string())?;
                self.line(&line, &mut out);
            } else {
                self.buf.push(b);
                if self.buf.len() > MAX_LINE {
                    return Err("line too long".into());
                }
            }
        }
        Ok(out)
    }

    fn rig(&self) -> Option<RigHandle> {
        match &self.src {
            Source::Fixed(r, _) => Some(r.clone()),
            Source::Current => crate::hamlib::current(),
        }
    }

    fn ptt(&self) -> Option<GuardHandle> {
        match &self.src {
            Source::Fixed(_, p) => p.clone(),
            Source::Current => crate::ptt::rig_guard(),
        }
    }

    /// This session holds the transmitter's key now.
    fn holds_key(&self) -> bool {
        self.keyed.as_ref().and_then(WeakGuard::upgrade).is_some_and(|g| g.keyed_by() == Some(self.id))
    }

    /// One line: its commands in order, as rigctld reads them.
    fn line(&mut self, line: &str, out: &mut Vec<u8>) {
        let mut rest = line;
        while !self.ended {
            rest = rest.trim_start();
            if rest.is_empty() {
                return;
            }
            match self.parse(&mut rest) {
                Ok(Some(p)) => {
                    let a = self.command(&p);
                    out.extend_from_slice(&a);
                }
                // `q`: rigctld answers it before it closes the connection
                Ok(None) if self.ended => {
                    out.extend_from_slice(b"RPRT 0\n");
                    return;
                }
                Ok(None) => return,
                Err(code) => {
                    // an unknown command, or one without its arguments: the rest of the line
                    // is not read
                    out.extend_from_slice(format!("RPRT {code}\n").as_bytes());
                    self.st.ext_resp = 0;
                    self.st.resp_sep = b'\n';
                    return;
                }
            }
        }
    }

    /// The next command of `rest` (advanced past it): None at a comment or `q`, an error code
    /// for an unknown command or missing arguments.
    fn parse<'a>(&mut self, rest: &mut &'a str) -> Result<Option<Parsed<'a>>, i32> {
        let mut s = *rest;
        let mut prefix = None;
        let c = s.as_bytes()[0];
        // a punctuation character before a command asks for the extended answer
        if c.is_ascii_punctuation() && !b"\\_#()".contains(&c) {
            prefix = Some(c as char);
            s = s[1..].trim_start();
            if s.is_empty() {
                return Ok(None);
            }
        }
        let c = s.as_bytes()[0];
        if c == b'#' {
            return Ok(None);
        }
        if c == b'q' || c == b'Q' {
            self.ended = true;
            self.release();
            return Ok(None);
        }
        let cmd = if c == b'\\' {
            let end = s.find(char::is_whitespace).unwrap_or(s.len());
            let name = &s[1..end];
            s = &s[end..];
            lookup_name(name)
        } else {
            let n = s.chars().next().map_or(1, char::len_utf8);
            s = &s[n..];
            if n == 1 { lookup_byte(c) } else { None }
        };
        let Some(cmd) = cmd else { return Err(RPRT_ENAVAIL) };
        let mut word = || -> Option<&'a str> {
            let t = s.trim_start();
            if t.is_empty() {
                return None;
            }
            let end = t.find(char::is_whitespace).unwrap_or(t.len());
            s = &t[end..];
            Some(&t[..end])
        };
        let vfo = if self.st.vfo_mode != 0 && cmd.flags & ARG_NOVFO == 0 {
            Some(word().ok_or(RPRT_EINVAL)?)
        } else {
            None
        };
        let mut args = Vec::new();
        if cmd.flags & ARG_IN_LINE != 0 && cmd.nin > 0 {
            // the rest of the line is the argument
            let t = s.strip_prefix(' ').unwrap_or(s);
            if t.trim().is_empty() {
                return Err(RPRT_EINVAL);
            }
            args.push(t);
            s = "";
        } else {
            for i in 0..cmd.nin {
                if i > 0 && args[0] == "?" {
                    break;
                }
                args.push(word().ok_or(RPRT_EINVAL)?);
            }
        }
        *rest = s;
        Ok(Some(Parsed { prefix, cmd, vfo, args }))
    }

    /// The class of a parsed command (a `?` argument only lists what the rig offers).
    fn class_of(p: &Parsed) -> Class {
        match p.cmd.name {
            _ if p.args.first() == Some(&"?") => Class::Local,
            "set_powerstat" if p.args.first() != Some(&"1") => Class::Never,
            _ => p.cmd.class,
        }
    }

    /// Why a command of class `class` may not run now (None: it may), waiting up to
    /// `GATE_WAIT` for VerityRF's reads to be allowed.
    fn gate(&self, rig: &RigHandle, class: Class) -> Option<i32> {
        match class {
            Class::Never => return Some(RPRT_ENAVAIL),
            Class::Local => return None,
            Class::Set if rig.state().read_only => return Some(RPRT_ENAVAIL),
            _ => {}
        }
        if class == Class::Set && rig.is_quiet() {
            return Some(RPRT_ERJCTED);
        }
        if self.holds_key() {
            return None;
        }
        if class == Class::Set && (rig.state().keyed || self.ptt().is_some_and(|g| g.keyed())) {
            return Some(RPRT_ERJCTED);
        }
        let t = Instant::now();
        while rig.reads_held().is_some() {
            if t.elapsed() >= GATE_WAIT || (class == Class::Set && rig.is_quiet()) {
                return Some(RPRT_ERJCTED);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    fn command(&mut self, p: &Parsed) -> Vec<u8> {
        let t = Instant::now();
        let Some(rig) = self.rig() else {
            return answer(&mut self.st, p, Err(RPRT_ENAVAIL));
        };
        let current_vfo = p.vfo.is_none_or(|v| v == "currVFO" || v == "VFO");
        let r = match p.cmd.name {
            "get_ptt" => Some(Ok(vec![("PTT", (rig.state().keyed as u8).to_string())])),
            "set_ptt" => Some(self.set_ptt(&rig, p.args[0])),
            "get_freq" | "get_mode" if current_vfo => {
                let (f, m, w) = self.cached(&rig);
                Some(Ok(if p.cmd.name == "get_freq" {
                    vec![("Frequency", format!("{f:.0}"))]
                } else {
                    vec![("Mode", m), ("Passband", w.to_string())]
                }))
            }
            "get_vfo" | "get_split_vfo" if self.gate_now(&rig).is_some() => {
                let st = rig.state();
                Some(Ok(if p.cmd.name == "get_vfo" {
                    vec![("VFO", vfo_word(h::VFO_A))]
                } else {
                    let on = st.split.unwrap_or(false);
                    vec![("Split", (on as u8).to_string()), ("TX VFO", if on { vfo_word(h::VFO_B) } else { "None".into() })]
                }))
            }
            _ => None,
        };
        let link_change = self.link_owner && matches!(p.cmd.name, "set_freq" | "set_mode" | "set_vfo")
            && p.args.first() != Some(&"?") && rig.is_quiet() && rig.in_link() && !rig.tuning();
        let a = match r {
            Some(r) => answer(&mut self.st, p, r),
            None if link_change => match self.link_gate(&rig) {
                Some(code) => answer(&mut self.st, p, Err(code)),
                None => self.hamlib(&rig, p, Class::Set, true),
            },
            None => {
                let class = Self::class_of(p);
                match self.gate(&rig, class) {
                    Some(code) => answer(&mut self.st, p, Err(code)),
                    None => self.hamlib(&rig, p, class, false),
                }
            }
        };
        if t.elapsed() > Duration::from_secs(2) {
            log::debug!("rigctld: {} took {:?}", p.cmd.name, t.elapsed());
        }
        a
    }

    /// The gate for a link owner's `F`, `M` or `V` during a link: refused (`RPRT -11`) on a
    /// read-only rig or with split on (the engine sets the frequencies around its own
    /// transmissions then), `RPRT -9` while another client holds the key; else it waits up to
    /// `LINK_SET_WAIT` for a gap in which the engine's own reads may go out (no one keyed, no
    /// key near, no tune, the link's gap rule: `transmitting`, `RigHandle::reads_held`), `RPRT -9` when none
    /// comes.
    fn link_gate(&self, rig: &RigHandle) -> Option<i32> {
        if rig.state().read_only || rig.split_kind() != crate::hamlib::SplitKind::Off {
            return Some(RPRT_ENAVAIL);
        }
        if self.ptt().and_then(|g| g.keyed_by()).is_some_and(|k| k != crate::ptt::ENGINE && k != self.id) {
            return Some(RPRT_ERJCTED);
        }
        let t = Instant::now();
        while rig.tuning() || rig.transmitting() || rig.reads_held().is_some() {
            if t.elapsed() >= LINK_SET_WAIT {
                return Some(RPRT_ERJCTED);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    /// The gate for VFO and split reads, without waiting: they are answered from the last
    /// values instead.
    fn gate_now(&self, rig: &RigHandle) -> Option<i32> {
        if !self.holds_key() && rig.reads_held().is_some() { Some(RPRT_ERJCTED) } else { None }
    }

    /// The command run by Hamlib's rigctld parser on the rig thread (`in_link`: a link owner's
    /// change during a link, run only while the engine's reads may go out).
    fn hamlib(&mut self, rig: &RigHandle, p: &Parsed, class: Class, in_link: bool) -> Vec<u8> {
        let off = rig.state().freq_offset_hz;
        let text = command_text(p, off);
        let shift = off != 0.0 && FREQ_CMDS.contains(&p.cmd.name) && p.args.first() != Some(&"?");
        let mut st = self.st;
        let own = self.holds_key();
        let r = rig.call(false, CALL_TIMEOUT, move |o| {
            // the engine may have started a link or keyed since the command was queued
            if in_link {
                if o.tuning() || o.transmitting() || o.reads_held().is_some() || (o.quiet() && !o.in_link()) {
                    return Ok(None);
                }
            } else if (class == Class::Set && o.quiet()) || (class != Class::Local && !own && o.reads_held().is_some()) {
                return Ok(None);
            }
            o.ensure_open()?;
            let out = o.rig.rigctl_line(&text, &mut st).map_err(|e| e.to_string())?;
            let out = if shift { answer_less(&out, off) } else { out };
            // the state the engine and the status port show follows the client's change
            if class == Class::Set && o.reads_held().is_none() {
                o.poll();
            }
            Ok(Some((out, st)))
        });
        match r {
            Ok(Some((out, st))) => {
                self.st = st;
                out
            }
            Ok(None) => answer(&mut self.st, p, Err(RPRT_ERJCTED)),
            Err(e) => {
                log::debug!("rigctld: {}: {e}", p.cmd.name);
                answer(&mut self.st, p, Err(if e.contains("no answer within") { RPRT_ETIMEOUT } else { RPRT_EIO }))
            }
        }
    }

    /// `T`: keyed and released through the guarded PTT.
    fn set_ptt(&mut self, rig: &RigHandle, arg: &str) -> Result<Vec<(&'static str, String)>, i32> {
        let on = match arg.trim().parse::<i32>() {
            Ok(0) => false,
            Ok(1..=3) => true,
            _ => return Err(RPRT_EINVAL),
        };
        let g = self.ptt().ok_or(RPRT_ENAVAIL)?;
        let mine = g.keyed_by() == Some(self.id);
        if on && !mine && (rig.is_quiet() || g.keyed()) {
            return Err(RPRT_ERJCTED);
        }
        // another's key (VerityRF's own, or another client's) is not released from here
        if !on && g.keyed() && !mine {
            return Err(RPRT_ERJCTED);
        }
        g.set_by(self.id, on).map_err(|_| RPRT_EIO)?;
        self.keyed = on.then(|| g.downgrade());
        Ok(vec![])
    }

    /// The frequency, mode and passband: the last values when read under 1 s ago, else read
    /// from the rig when its reads are allowed (waiting up to `GATE_WAIT` for them; also while
    /// VerityRF transmits or is in a link), else the last values.
    fn cached(&self, rig: &RigHandle) -> (f64, String, i64) {
        let s = rig.state();
        let fresh = s.updated > 0.0 && crate::hamlib::unix_time() - s.updated < 1.0;
        if !fresh && self.gate(rig, Class::Read).is_none()
            && let Ok(v) = rig.read()
        {
            return v;
        }
        (s.freq_hz, s.mode.clone(), s.width_hz)
    }

    /// The session's key is released (when it ends).
    pub fn release(&mut self) {
        if let Some(g) = self.keyed.take().and_then(|w| w.upgrade())
            && g.keyed_by() == Some(self.id)
        {
            let _ = g.set_by(self.id, false);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.release();
    }
}

/// rigctld's answer to command `p`, written as rigctl_parse writes it: with the extended
/// answer, a header (the command and its arguments) and labelled values; `RPRT 0` after a
/// command without values or with the extended answer; `RPRT code` for an error.
fn answer(st: &mut h::RigctlState, p: &Parsed, r: Result<Vec<(&'static str, String)>, i32>) -> Vec<u8> {
    if let Some(c) = p.prefix {
        st.ext_resp = 1;
        if c != '+' {
            st.resp_sep = c as u8;
        }
    }
    let sep = st.resp_sep as char;
    let ext = st.ext_resp != 0;
    let chk = p.cmd.name == "chk_vfo";
    let mut s = String::new();
    if ext && !chk {
        s += p.cmd.name;
        s.push(':');
        if st.vfo_mode != 0 {
            s.push(' ');
            s += p.vfo.unwrap_or("currVFO");
        }
        for (i, a) in p.args.iter().enumerate() {
            s.push(if i == 0 && st.vfo_mode != 0 && p.cmd.name != "get_vfo_info" { ':' } else { ' ' });
            s += a;
        }
        s.push(sep);
    }
    match r {
        Ok(values) => {
            for (label, v) in values {
                if ext {
                    s += label;
                    s += ": ";
                }
                s += &v;
                s.push(sep);
            }
            if !chk && (ext || p.cmd.flags & ARG_OUT == 0) {
                s += "RPRT 0\n";
                st.ext_resp = 0;
                st.resp_sep = b'\n';
            }
        }
        Err(code) => {
            s += &format!("RPRT {code}\n");
            st.ext_resp = 0;
            st.resp_sep = b'\n';
        }
    }
    if st.resp_sep != b'\n' {
        s.push('\n');
    }
    s.into_bytes()
}

fn vfo_word(v: h::Vfo) -> String {
    match v {
        h::VFO_A => "VFOA".into(),
        h::VFO_B => "VFOB".into(),
        h::VFO_MAIN => "Main".into(),
        h::VFO_SUB => "Sub".into(),
        h::VFO_CURR => "currVFO".into(),
        x => vfo_name(x),
    }
}

/// Settings' Test of the server: connect to it on this machine and ask `f` and `m`.
pub fn test(bind: &str) -> Result<String, String> {
    let st = state().ok_or("the rigctld server is not running (rig.serve, ptt.method = \"hamlib\")")?;
    if !st.on {
        return Err(format!("the rigctld server is not listening on {}: {}", st.bind, st.error));
    }
    let mut a: SocketAddr = st.bind.parse().or_else(|_| bind.parse()).map_err(|e| format!("{bind}: {e}"))?;
    if a.ip().is_unspecified() {
        a.set_ip(if a.is_ipv4() { std::net::Ipv4Addr::LOCALHOST.into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
    }
    let t = Instant::now();
    let s = TcpStream::connect_timeout(&a, Duration::from_secs(3)).map_err(|e| format!("{a}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
    let mut w = s.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(s);
    w.write_all(b"f\nm\n").map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for _ in 0..3 {
        let mut l = String::new();
        r.read_line(&mut l).map_err(|e| format!("{a}: {e}"))?;
        lines.push(l.trim().to_string());
    }
    let _ = w.write_all(b"q\n");
    if lines[0].starts_with("RPRT") {
        return Err(format!("{a} answered {}", lines[0]));
    }
    Ok(format!("rigctld server on {} answered: f {} Hz, m {} {} ({:.0} ms; {} client{} now)", st.bind, lines[0], lines[1],
               lines[2], t.elapsed().as_secs_f64() * 1e3, st.clients, if st.clients == 1 { "" } else { "s" }))
}


#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn frequency_offset_on_client_commands() {
        let cmd = |n: &str| CMDS.iter().find(|c| c.name == n).unwrap();
        let p = Parsed { prefix: Some('+'), cmd: cmd("set_freq"), vfo: None, args: vec!["7105000"] };
        assert_eq!(command_text(&p, -66.0), "+\\set_freq 7104934");
        assert_eq!(command_text(&p, 0.0), "+\\set_freq 7105000");
        let p = Parsed { prefix: None, cmd: cmd("set_split_freq_mode"), vfo: Some("VFOB"), args: vec!["7105000", "PKTUSB", "0"] };
        assert_eq!(command_text(&p, 66.0), "\\set_split_freq_mode VFOB 7105066 PKTUSB 0");
        let p = Parsed { prefix: None, cmd: cmd("set_mode"), vfo: None, args: vec!["2400", "0"] };
        assert_eq!(command_text(&p, 66.0), "\\set_mode 2400 0");
        assert_eq!(answer_less(b"7104934\n", -66.0), b"7105000\n");
        assert_eq!(answer_less(b"get_freq: VFOB\nFrequency: 7105066\nRPRT 0\n", 66.0), b"get_freq: VFOB\nFrequency: 7105000\nRPRT 0\n");
        assert_eq!(answer_less(b"set_freq: 7104934\nRPRT 0\n", -66.0), b"set_freq: 7105000\nRPRT 0\n");
        assert_eq!(answer_less(b"RPRT -6\n", 66.0), b"RPRT -6\n");
        assert_eq!(answer_less(b"get_freq: VFOB\nRPRT -6\n", 66.0), b"get_freq: VFOB\nRPRT -6\n");
    }
    use crate::hamlib::fake::{FakeRig, Kind};
    use crate::hamlib::{HamlibPtt, LineState, Presets, PttBy, RigSettings, Split, SplitKind};
    use crate::ptt::{Guarded, Ptt};

    fn rigctl(port: u16, args: &[&str]) -> Option<String> {
        let exe = crate::hamlib::tests::hamlib_tool("rigctl")?;
        let out = std::process::Command::new(exe).args(["-m", "2", "-r", &format!("127.0.0.1:{port}")]).args(args)
            .output().unwrap();
        Some(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
    }

    fn ask(port: u16, text: &str, lines: usize) -> Vec<String> {
        Conn::new(port).ask(text, lines)
    }

    /// One client connection, kept for several commands.
    struct Conn {
        w: TcpStream,
        r: BufReader<TcpStream>,
    }

    impl Conn {
        fn new(port: u16) -> Conn {
            let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            Conn { w: s.try_clone().unwrap(), r: BufReader::new(s) }
        }

        fn ask(&mut self, text: &str, lines: usize) -> Vec<String> {
            self.w.write_all(text.as_bytes()).unwrap();
            (0..lines).map(|_| {
                let mut l = String::new();
                self.r.read_line(&mut l).unwrap();
                l.trim_end().to_string()
            }).collect()
        }
    }

    /// The server's state is the process's: one test's server at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn ptt_answer_is_verityrfs_own() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !h::available() {
            return;
        }
        // a radio whose PTT state reads keyed all the time: `t` answers the key VerityRF holds
        let fake = FakeRig::start(Kind::Yaesu5);
        fake.radio.lock().unwrap().ptt_stuck = true;
        let s = RigSettings { freq_offset_hz: 0.0, model: 1023, port: fake.path.clone(), baud: 0, civaddr: String::new(), conf: vec![],
                              ptt: PttBy::Cat, rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: false,
                              set_mode: false, keys: true, presets: Presets::default(), split: Split::default() };
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 5.0, None);
        let srv = RigServer::start("127.0.0.1:0", rig.clone(), Some(g.handle()));
        let port = srv.addr().unwrap().port();
        assert_eq!(ask(port, "t\nT 1\nt\nT 0\nt\n", 5), vec!["0", "RPRT 0", "1", "RPRT 0", "0"]);
        assert!(!fake.ptt() && !rig.state().keyed && rig.state().error.is_empty());
    }

    #[test]
    fn server_keys_by_cat_beside_rigs_with_other_ptt_types() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !h::available() {
            return;
        }
        for (model, kind, on) in [(1023, Kind::Yaesu5, vec![0u8, 0, 0, 0, 0x08]), (3081, Kind::Icom, vec![0x1cu8, 0x00, 0x01, 0xfd])] {
            let others = crate::hamlib::tests::other_ptt_types(model, kind);
            let fake = FakeRig::start(kind);
            let s = RigSettings { freq_offset_hz: 0.0, model, port: fake.path.clone(), baud: 0, civaddr: String::new(), conf: vec![],
                                  ptt: PttBy::Cat, rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: false,
                                  set_mode: false, keys: true, presets: Presets::default(), split: Split::default() };
            let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
            let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 5.0, None);
            let srv = RigServer::start("127.0.0.1:0", rig.clone(), Some(g.handle()));
            let port = srv.addr().unwrap().port();
            let others2 = crate::hamlib::tests::other_ptt_types(model, kind);
            fake.clear();
            let mut c = Conn::new(port);
            assert_eq!(c.ask("T 1\n", 1), vec!["RPRT 0"]);
            assert!(fake.ptt() && fake.rx().windows(on.len()).any(|w| w == on), "model {model}: {:02x?}", fake.rx());
            assert_eq!(c.ask("T 0\n", 1), vec!["RPRT 0"]);
            assert!(!fake.ptt());
            drop((srv, g, rig, others, others2));
        }
    }

    fn dummy(read_only: bool) -> RigHandle {
        let s = RigSettings { freq_offset_hz: 0.0, model: 1, port: String::new(), baud: 0, civaddr: String::new(), conf: vec![],
                              ptt: PttBy::Cat, rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only,
                              set_freq: false, set_mode: false, keys: true, presets: Presets::default(), split: Split::default() };
        RigHandle::open(s, Duration::from_secs(10)).unwrap()
    }

    #[test]
    fn hamlibs_command_set_behind_the_gate() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !h::available() {
            return;
        }
        let rig = dummy(false);
        let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 5.0, None);
        let srv = RigServer::start("127.0.0.1:0", rig.clone(), Some(g.handle()));
        let port = srv.addr().unwrap().port();
        let mut c = Conn::new(port);

        // levels, functions and other commands of Hamlib's parser
        assert_eq!(c.ask("L RFPOWER 0.5\nU NB 1\n", 2), vec!["RPRT 0", "RPRT 0"]);
        assert_eq!(c.ask("l RFPOWER\n", 1), vec!["0.5"]);
        assert_eq!(c.ask("\\get_level RFPOWER u NB\n", 2), vec!["0.5", "1"]);
        assert_eq!(c.ask("+l RFPOWER\n", 3), vec!["get_level: RFPOWER", "0.5", "RPRT 0"]);
        assert_eq!(c.ask("F 14105000\nf m\n", 4)[..2], ["RPRT 0", "14105000"]);
        let caps = Conn::new(port).ask("\\dump_caps\n", 3);
        assert!(caps[0].starts_with("Caps dump for model:"), "{caps:?}");
        // never run, unknown, missing arguments
        assert_eq!(c.ask("\\set_conf rig_pathname x\n\\halt\n\\pause 5\n\\set_powerstat 0\n", 4), vec!["RPRT -11"; 4]);
        assert_eq!(c.ask("\\no_such\nL\n", 2), vec!["RPRT -11", "RPRT -1"]);
        // VFO arguments after \set_vfo_opt 1
        assert_eq!(c.ask("\\set_vfo_opt 1\nf currVFO\n+f VFOA\n\\set_vfo_opt 0\n", 6),
                   vec!["RPRT 0", "14105000", "get_freq: VFOA", "Frequency: 14105000", "RPRT 0", "RPRT 0"]);
        assert_eq!(c.ask("f\n", 1), vec!["14105000"]);

        // VerityRF not idle: changes refused, reads of the radio and Hamlib's tables answered
        rig.set_quiet(true);
        assert_eq!(c.ask("L RFPOWER 0.1\nl RFPOWER\nU NB 0\nT 1\nf\n", 5),
                   vec!["RPRT -9", "0.5", "RPRT -9", "RPRT -9", "14105000"]);
        // VerityRF transmitting: reads still answered from the radio
        rig.set_poll_gates(true, false);
        assert_eq!(c.ask("l RFPOWER\nf\n", 2), vec!["0.5", "14105000"]);
        rig.set_poll_gates(false, false);
        assert_eq!(c.ask("+f\n", 3), vec!["get_freq:", "Frequency: 14105000", "RPRT 0"]);
        assert_eq!(Conn::new(port).ask("\\chk_vfo\n\\dump_state\n", 4), vec!["0", "1", "1", "0"]);
        // Hamlib's NET rigctl opens and reads the frequency meanwhile
        if let Some(out) = rigctl(port, &["f"]) {
            assert!(out.contains("14105000"), "{out}");
        }
        rig.set_quiet(false);
        assert_eq!(c.ask("l RFPOWER\n", 1), vec!["0.5"]);

        // a key: another client's change and release refused; released when its client goes
        assert_eq!(c.ask("T 1\nt\n", 2), vec!["RPRT 0", "1"]);
        let mut other = Conn::new(port);
        assert_eq!(other.ask("F 7074000\nT 0\nt\n", 3), vec!["RPRT -9", "RPRT -9", "1"]);
        assert_eq!(c.ask("L RFPOWER 0.4\n", 1), vec!["RPRT 0"], "the key holder's own change");
        assert!(g.keyed());
        drop(c);
        let t = Instant::now();
        while g.keyed() && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!g.keyed() && !rig.state().keyed, "released on disconnect");
        assert_eq!(other.ask("t\nq\n", 2), vec!["0", "RPRT 0"]);

        // Hamlib's own NET rigctl client (rigctl -m 2)
        if let Some(out) = rigctl(port, &["f", "l", "RFPOWER", "u", "NB", "L", "AF", "0.3", "l", "AF"]) {
            assert!(out.contains("14105000") && out.contains("0.4") && out.lines().any(|l| l.trim() == "1")
                    && out.contains("0.3"), "{out}");
        }
        drop(srv);

        // a read-only rig: its changes refused, its reads answered
        let ro = dummy(true);
        let srv = RigServer::start("127.0.0.1:0", ro.clone(), None);
        let mut c = Conn::new(srv.addr().unwrap().port());
        assert_eq!(c.ask("L RFPOWER 0.1\nF 7074000\nl RFPOWER\nT 1\n", 4)[..2], ["RPRT -11", "RPRT -11"]);
        drop(c);
        drop(srv);
    }

    #[test]
    fn link_owner_retunes_during_a_link() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !h::available() {
            return;
        }
        let rig = dummy(false);
        rig.make_current();
        let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 10.0, None);
        crate::ptt::set_rig_guard(Some(&g.handle()));
        let srv = RigServer::start("127.0.0.1:0", rig.clone(), Some(g.handle()));
        let mut tcp = Conn::new(srv.addr().unwrap().port());
        let mut ws = Session::current();
        let say = |s: &mut Session, t: &str| String::from_utf8(s.input(t.as_bytes()).unwrap()).unwrap();
        assert_eq!(say(&mut ws, "F 14105000\n"), "RPRT 0\n");
        std::thread::sleep(Duration::from_millis(300));

        // a link, between transmissions: the link owner's F, M and V go out, the rest does not
        rig.set_quiet(true);
        rig.set_poll_gates(false, true);
        rig.set_gap(Some(5.0));
        assert_eq!(say(&mut ws, "F 7074000\nM PKTUSB 0\nV VFOA\nL RFPOWER 0.2\n"), "RPRT 0\nRPRT 0\nRPRT 0\nRPRT -9\n");
        assert_eq!(rig.state().freq_hz, 7_074_000.0, "read back into the state");
        assert_eq!(rig.call(false, Duration::from_secs(5), |o| o.rig.get_freq(h::VFO_CURR).map_err(|e| e.to_string())).unwrap(),
                   7_074_000.0);
        assert_eq!(say(&mut ws, "f\n"), "7074000\n");
        // a TCP client in the same state: refused
        assert_eq!(tcp.ask("F 3580000\n", 1), vec!["RPRT -9"]);

        // the engine transmitting: no gap within the wait
        rig.set_poll_gates(true, true);
        let t = Instant::now();
        assert_eq!(say(&mut ws, "F 3580000\n"), "RPRT -9\n");
        assert!(t.elapsed() >= Duration::from_millis(2900), "{:?}", t.elapsed());
        // a gap that opens within the wait
        let r2 = rig.clone();
        let opener = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            r2.set_poll_gates(false, true);
        });
        assert_eq!(say(&mut ws, "F 3580000\n"), "RPRT 0\n");
        opener.join().unwrap();
        assert_eq!(rig.state().freq_hz, 3_580_000.0);
        // a tune is not a link's gap
        rig.set_tune(true);
        assert_eq!(say(&mut ws, "F 7074000\n"), "RPRT -9\n");
        rig.set_tune(false);
        // another client's key: refused at once
        rig.set_quiet(false);
        assert_eq!(tcp.ask("T 1\n", 1), vec!["RPRT 0"]);
        rig.set_quiet(true);
        let t = Instant::now();
        assert_eq!(say(&mut ws, "F 7074000\n"), "RPRT -9\n");
        assert!(t.elapsed() < Duration::from_secs(1));
        rig.set_quiet(false);
        assert_eq!(tcp.ask("T 0\n", 1), vec!["RPRT 0"]);
        rig.set_quiet(true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(say(&mut ws, "F 7074000\n"), "RPRT 0\n");
        drop((tcp, srv, ws));
        crate::ptt::set_rig_guard(None);
        drop(g);
        drop(rig);

        // split on: the engine sets the frequencies around its transmissions
        for kind in [SplitKind::Rig, SplitKind::Vfo] {
            let s = RigSettings { freq_offset_hz: 0.0, model: 1, port: String::new(), baud: 0, civaddr: String::new(), conf: vec![],
                                  ptt: PttBy::Cat, rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0,
                                  read_only: false, set_freq: false, set_mode: false, keys: true, presets: Presets::default(),
                                  split: Split { kind, ..Split::default() } };
            let rig = RigHandle::open(s, Duration::from_secs(10)).unwrap();
            rig.make_current();
            rig.set_quiet(true);
            rig.set_poll_gates(false, true);
            rig.set_gap(Some(5.0));
            let mut ws = Session::current();
            assert_eq!(String::from_utf8(ws.input(b"F 7074000\nM USB 0\n").unwrap()).unwrap(), "RPRT -11\nRPRT -11\n", "{kind:?}");
        }
        // a read-only rig
        let ro = dummy(true);
        ro.make_current();
        ro.set_quiet(true);
        ro.set_poll_gates(false, true);
        let mut ws = Session::current();
        assert_eq!(String::from_utf8(ws.input(b"F 7074000\n").unwrap()).unwrap(), "RPRT -11\n");
    }

    #[test]
    fn serves_rigctl_clients_safely() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !h::available() {
            return;
        }
        let fake = FakeRig::start(Kind::Icom);
        let s = RigSettings { freq_offset_hz: 0.0, model: 3081, port: fake.path.clone(), baud: 0, civaddr: String::new(), conf: vec![],
                              ptt: PttBy::Cat, rts: LineState::Low, dtr: LineState::Low, ptt_data: true, poll: 0.0, read_only: false, set_freq: false,
                              set_mode: false, keys: true, presets: Presets::default(), split: Split::default() };
        let rig = RigHandle::open(s, Duration::from_secs(20)).unwrap();
        let g = Guarded::new(Box::new(HamlibPtt::new(rig.clone(), 0.0, 0.0)), 2.0, None);
        let srv = RigServer::start("127.0.0.1:0", rig.clone(), Some(g.handle()));
        let port = srv.addr().unwrap().port();
        assert!(state().unwrap().on);

        // the short commands, extended answers, several on a line, CR line ends
        assert_eq!(ask(port, "f\n", 1), vec!["144174000"]);
        assert_eq!(ask(port, "+f\n", 3), vec!["get_freq:", "Frequency: 144174000", "RPRT 0"]);
        assert_eq!(ask(port, "\\chk_vfo\r\\get_powerstat\r", 2), vec!["0", "1"]);
        let st = ask(port, "\\dump_state\n", 3);
        assert_eq!(st, vec!["1", "3081", "0"]);
        assert_eq!(ask(port, "F 14105000\nf\n", 2), vec!["RPRT 0", "14105000"]);
        assert_eq!(fake.radio.lock().unwrap().freq, 14_105_000);
        assert_eq!(ask(port, "\\no_such 1\n", 1), vec!["RPRT -11"]);

        // Hamlib's own NET rigctl client (rigctl -m 2)
        if let Some(out) = rigctl(port, &["f", "M", "PKTUSB", "0", "m", "T", "1", "t", "T", "0", "s", "v"]) {
            assert!(out.contains("14105000") && out.contains("PKTUSB"), "{out}");
            let r = fake.radio.lock().unwrap().clone();
            assert!(r.mode == 1 && r.data && !r.ptt, "{r:?}");
            assert!(fake.rx().windows(8).any(|w| w == [0xfe, 0xfe, 0xa2, 0xe0, 0x1c, 0x00, 0x01, 0xfd]), "keyed by T 1");
        }
        // and VerityRF's own NET reader
        let rd = crate::hamlib::rigctld_reader(&format!("127.0.0.1:{port}"), 0.0).unwrap();
        assert_eq!(rd.read().unwrap().0, 14_105_000.0);
        drop(rd);

        // a client's key is released when it goes
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(b"T 1\n").unwrap();
            let mut l = String::new();
            BufReader::new(s.try_clone().unwrap()).read_line(&mut l).unwrap();
            assert_eq!(l.trim(), "RPRT 0");
            assert!(fake.ptt());
        }
        let t = Instant::now();
        while (fake.ptt() || rig.state().keyed) && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!fake.ptt() && !rig.state().keyed, "released on disconnect");
        // and by the max key-down watchdog while it stays
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut w = s.try_clone().unwrap();
        w.write_all(b"T 1\n").unwrap();
        let mut l = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut l).unwrap();
        assert_eq!(l.trim(), "RPRT 0");
        assert!(fake.ptt());
        let t = Instant::now();
        while (fake.ptt() || rig.state().keyed) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!fake.ptt(), "released by ptt.max");
        drop((s, w));

        // VerityRF not idle: changes and keys refused, reads from the last values
        rig.set_quiet(true);
        assert_eq!(ask(port, "F 7074000\nT 1\nf\n", 3), vec!["RPRT -9", "RPRT -9", "14105000"]);
        assert_eq!(fake.radio.lock().unwrap().freq, 14_105_000);
        rig.set_quiet(false);

        // a bad client is dropped; the others are served
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let _ = s.write_all(&[b'x'; 2000]);
            let mut b = [0u8; 16];
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            assert_eq!(s.read(&mut b).unwrap_or(0), 0, "dropped");
        }
        assert_eq!(ask(port, "f\n", 1), vec!["14105000"]);
        let t = test("").unwrap();
        assert!(t.contains("14105000"), "{t}");

        // the port in use: one warning, no server, nothing else stops
        let busy = RigServer::start(&format!("127.0.0.1:{port}"), rig.clone(), Some(g.handle()));
        assert!(busy.addr().is_none());
        let st = state().unwrap();
        assert!(!st.on && st.error.contains("in use"), "{st:?}");
        drop(busy);
        drop(srv);
        assert!(state().is_none());
        let mut g = g;
        g.set(false).unwrap();
    }
}
