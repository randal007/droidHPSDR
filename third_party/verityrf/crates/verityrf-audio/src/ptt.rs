//! Push-to-talk. The host's `PTT ON` / `PTT OFF` lines are always sent (they are part of the
//! host protocol); a `Ptt` device keys a transmitter as well: a rigctld daemon (`T 1` / `T 0`)
//! or the RTS / DTR line of a serial port (the system's, or a USB serial device driven
//! directly: `crate::usb`). Each has a lead (keyed this long before the first
//! sample reaches the sound device), a tail (released this long after the last) and a
//! measured command latency (rigctld: the median round trip, added to the lead).
//! `Guarded` wraps any of them with a maximum key-down time and releases it when the process
//! panics; CM108 / CM119 USB sound-card GPIO PTT is in `crate::cm108`.

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, Once, Weak};
use std::time::{Duration, Instant};

pub trait Ptt: Send {
    fn set(&mut self, on: bool) -> io::Result<()>;
    /// Keyed this long before the audio, s.
    fn lead(&self) -> f64;
    /// Released this long after the audio, s.
    fn tail(&self) -> f64;
    /// The command's own latency, s (added to the lead).
    fn latency(&self) -> f64 {
        0.0
    }
    fn describe(&self) -> String;
    /// Whether the device is there and answering, asked without keying it: a line saying
    /// what it answered.
    fn check(&mut self) -> io::Result<String> {
        Ok(self.describe())
    }
    /// The transmitter is to be keyed at wall time `at` (a burst queued): a device that shares
    /// its port with reads holds them back from now on.
    fn key_soon(&mut self, _at: f64) {}
    /// The transmitter is to be released at wall time `at` (a burst's end): a device that
    /// shares its port with reads starts none that would still be in flight then.
    fn unkey_soon(&mut self, _at: f64) {}
}

/// How long a connection to rigctld may take to open.
const RIGCTLD_CONNECT: Duration = Duration::from_secs(3);

/// A rigctld client (hamlib's network daemon, default port 4532).
pub struct Rigctld {
    addr: String,
    stream: Option<(TcpStream, BufReader<TcpStream>)>,
    pub lead: f64,
    pub tail: f64,
    pub latency: f64,
    keyed: bool,
}

impl Rigctld {
    pub fn connect(addr: &str, lead: f64, tail: f64) -> io::Result<Self> {
        let mut r = Self { addr: addr.to_string(), stream: None, lead, tail, latency: 0.0,
                           keyed: false };
        r.reconnect()?;
        Ok(r)
    }

    /// Connect within `RIGCTLD_CONNECT` s per address; reads and writes time out after 2 s.
    fn reconnect(&mut self) -> io::Result<()> {
        use std::net::ToSocketAddrs;
        let mut last = io::Error::other(format!("{}: no address", self.addr));
        let mut got = None;
        for a in self.addr.to_socket_addrs()? {
            match TcpStream::connect_timeout(&a, RIGCTLD_CONNECT) {
                Ok(s) => {
                    got = Some(s);
                    break;
                }
                Err(e) => last = e,
            }
        }
        let s = got.ok_or(last)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.set_write_timeout(Some(Duration::from_secs(2)))?;
        let rd = BufReader::new(s.try_clone()?);
        self.stream = Some((s, rd));
        Ok(())
    }

    /// One command, its reply lines up to `RPRT n` or (for a query) one value line.
    pub fn command(&mut self, cmd: &str, query: bool) -> io::Result<String> {
        if self.stream.is_none() {
            self.reconnect()?;
        }
        let (s, rd) = self.stream.as_mut().unwrap();
        let res = (|| {
            s.write_all(format!("{cmd}\n").as_bytes())?;
            let mut line = String::new();
            rd.read_line(&mut line)?;
            if line.is_empty() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "rigctld closed"));
            }
            Ok(line.trim().to_string())
        })();
        if res.is_err() {
            self.stream = None;
        }
        let line = res?;
        if !query {
            if let Some(code) = line.strip_prefix("RPRT ") {
                if code.trim() != "0" {
                    return Err(io::Error::other(format!("rigctld {cmd}: RPRT {code}")));
                }
            }
        }
        Ok(line)
    }

    /// Measure the command round trip (`t`, the PTT query) `n` times; the median is the
    /// latency added to the lead.
    pub fn calibrate(&mut self, n: usize) -> io::Result<f64> {
        let mut rt = Vec::new();
        for _ in 0..n.max(1) {
            let t = Instant::now();
            self.command("t", true)?;
            rt.push(t.elapsed().as_secs_f64());
        }
        rt.sort_by(|a, b| a.partial_cmp(b).unwrap());
        self.latency = rt[rt.len() / 2];
        Ok(self.latency)
    }
}

impl Ptt for Rigctld {
    fn set(&mut self, on: bool) -> io::Result<()> {
        self.command(if on { "T 1" } else { "T 0" }, false)?;
        self.keyed = on;
        Ok(())
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn latency(&self) -> f64 {
        self.latency
    }
    fn describe(&self) -> String {
        format!("rigctld {} (lead {:.3} s, latency {:.3} s, tail {:.3} s)", self.addr, self.lead,
                self.latency, self.tail)
    }
}

impl Drop for Rigctld {
    fn drop(&mut self) {
        if self.keyed {
            let _ = self.set(false);
        }
    }
}

/// Which serial line keys the transmitter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerialLine {
    Rts,
    Dtr,
}

/// The port whose line keys: the system's serial port or a USB serial device driven
/// directly (a `usb:` name).
enum Lines {
    #[cfg(feature = "serial")]
    System(Box<dyn serialport::SerialPort>),
    Usb(crate::usb::serial::Port),
}

impl Lines {
    fn open(path: &str) -> io::Result<Lines> {
        if crate::usb::is_usb_name(path) {
            return Ok(Lines::Usb(crate::usb::serial::Port::open(path, 9600)?));
        }
        #[cfg(feature = "serial")]
        {
            let port = serialport::new(path, 9600)
                .timeout(Duration::from_millis(100))
                .open()
                .map_err(io::Error::other)?;
            Ok(Lines::System(port))
        }
        #[cfg(not(feature = "serial"))]
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("{path}: name a USB serial device (usb:VVVV:PPPP)")))
    }

    fn set(&mut self, line: SerialLine, level: bool) -> io::Result<()> {
        match self {
            #[cfg(feature = "serial")]
            Lines::System(p) => match line {
                SerialLine::Rts => p.write_request_to_send(level),
                SerialLine::Dtr => p.write_data_terminal_ready(level),
            }
            .map_err(io::Error::other),
            Lines::Usb(p) => match line {
                SerialLine::Rts => p.set_rts(level),
                SerialLine::Dtr => p.set_dtr(level),
            },
        }
    }
}

/// PTT on a serial port's RTS or DTR line.
pub struct SerialPtt {
    port: Lines,
    name: String,
    line: SerialLine,
    /// Active low: the line is cleared to key.
    invert: bool,
    pub lead: f64,
    pub tail: f64,
}

impl SerialPtt {
    /// Open `path` (a system serial port, or a `usb:` USB serial device) and release the line.
    pub fn open(path: &str, line: SerialLine, invert: bool, lead: f64, tail: f64)
                -> io::Result<Self> {
        let port = Lines::open(path)?;
        let mut p = Self { port, name: path.to_string(), line, invert, lead, tail };
        p.set(false)?;
        Ok(p)
    }

    /// Set the line that does not key to `level`.
    pub fn set_other(&mut self, level: bool) -> io::Result<()> {
        let other = match self.line {
            SerialLine::Rts => SerialLine::Dtr,
            SerialLine::Dtr => SerialLine::Rts,
        };
        self.port.set(other, level)
    }
}

impl Ptt for SerialPtt {
    fn set(&mut self, on: bool) -> io::Result<()> {
        let level = on != self.invert;
        self.port.set(self.line, level)
    }
    fn lead(&self) -> f64 {
        self.lead
    }
    fn tail(&self) -> f64 {
        self.tail
    }
    fn describe(&self) -> String {
        format!("serial {} {:?}{} (lead {:.3} s, tail {:.3} s)", self.name, self.line,
                if self.invert { " inverted" } else { "" }, self.lead, self.tail)
    }
}

impl Drop for SerialPtt {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

/// What `Guarded` reports when it released a key held longer than its maximum.
pub type OnTrip = Box<dyn Fn(f64) + Send + Sync>;

struct GuardState {
    dev: Box<dyn Ptt>,
    keyed_at: Option<Instant>,
    /// Who keyed it (`ENGINE`, or a client's id given to `GuardHandle::set_by`).
    keyed_by: u64,
}

/// The keyer id of VerityRF's own keying (`Ptt::set` on the `Guarded` device, `GuardHandle::set`).
pub const ENGINE: u64 = 0;

fn lock_state(m: &Mutex<GuardState>) -> std::sync::MutexGuard<'_, GuardState> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every live `Guarded` device, released by the panic hook.
static GUARDED: Mutex<Vec<Weak<Mutex<GuardState>>>> = Mutex::new(Vec::new());
static HOOK: Once = Once::new();

/// Install (once) a panic hook that releases every keyed `Guarded` device, then runs the hook
/// that was there before. A device whose lock is held elsewhere is skipped.
fn install_panic_hook() {
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            release_all();
            prev(info);
        }));
    });
}

/// Release every keyed `Guarded` device (the panic hook's action).
pub fn release_all() {
    let list: Vec<_> = match GUARDED.try_lock() {
        Ok(l) => l.iter().filter_map(Weak::upgrade).collect(),
        Err(_) => return,
    };
    for s in list {
        let st = match s.try_lock() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        };
        if let Some(mut st) = st {
            if st.keyed_at.is_some() {
                let _ = st.dev.set(false);
                st.keyed_at = None;
            }
        }
    }
}

/// A PTT device with a maximum key-down time: a watchdog thread releases it when it has been
/// keyed longer than `max` s (0: no limit) and calls `on_trip(max)`; the next `set` works as
/// usual. It is released when dropped and when the process panics.
pub struct Guarded {
    state: Arc<Mutex<GuardState>>,
    max: f64,
}

impl Guarded {
    pub fn new(dev: Box<dyn Ptt>, max: f64, on_trip: Option<OnTrip>) -> Self {
        let state = Arc::new(Mutex::new(GuardState { dev, keyed_at: None, keyed_by: ENGINE }));
        install_panic_hook();
        {
            let mut l = GUARDED.lock().unwrap_or_else(|e| e.into_inner());
            l.retain(|w| w.strong_count() > 0);
            l.push(Arc::downgrade(&state));
        }
        if max > 0.0 {
            let w = Arc::downgrade(&state);
            let limit = Duration::from_secs_f64(max);
            let poll = Duration::from_secs_f64((max / 20.0).clamp(0.005, 0.1));
            std::thread::Builder::new()
                .name("verityrf-ptt-watchdog".into())
                .spawn(move || loop {
                    std::thread::sleep(poll);
                    let Some(s) = w.upgrade() else { return };
                    let mut st = lock_state(&s);
                    if st.keyed_at.is_some_and(|t| t.elapsed() > limit) {
                        let r = st.dev.set(false);
                        st.keyed_at = None;
                        let what = st.dev.describe();
                        drop(st);
                        match r {
                            Ok(()) => log::warn!("ptt: keyed longer than {max} s (ptt.max): released {what}"),
                            Err(e) => log::error!("ptt: keyed longer than {max} s (ptt.max): release failed: {e}"),
                        }
                        if let Some(f) = &on_trip {
                            f(max);
                        }
                    }
                })
                .expect("spawn the PTT watchdog");
        }
        Self { state, max }
    }

    /// Whether the device is keyed now.
    pub fn keyed(&self) -> bool {
        lock_state(&self.state).keyed_at.is_some()
    }

    /// Another way to key this device (a rigctld client's `T`), under the same watchdog.
    pub fn handle(&self) -> GuardHandle {
        GuardHandle { state: self.state.clone() }
    }

    pub fn max(&self) -> f64 {
        self.max
    }
}

fn guarded_set(state: &Mutex<GuardState>, on: bool, by: u64) -> io::Result<()> {
    let mut st = lock_state(state);
    let r = st.dev.set(on);
    st.keyed_at = match (on, r.is_ok(), st.keyed_at) {
        (true, true, Some(t)) => Some(t),
        (true, true, None) => {
            st.keyed_by = by;
            Some(Instant::now())
        }
        (true, false, k) => k,
        (false, _, _) => None,
    };
    r
}

/// A clone of a `Guarded` device's keying (its watchdog and panic release cover it).
#[derive(Clone)]
pub struct GuardHandle {
    state: Arc<Mutex<GuardState>>,
}

impl GuardHandle {
    pub fn set(&self, on: bool) -> io::Result<()> {
        guarded_set(&self.state, on, ENGINE)
    }

    /// Key or release as keyer `by` (a rigctld client's id): `keyed_by` names the keyer
    /// whose key made the device keyed.
    pub fn set_by(&self, by: u64, on: bool) -> io::Result<()> {
        guarded_set(&self.state, on, by)
    }

    pub fn keyed(&self) -> bool {
        lock_state(&self.state).keyed_at.is_some()
    }

    /// The keyer of the key held now (None: not keyed).
    pub fn keyed_by(&self) -> Option<u64> {
        let st = lock_state(&self.state);
        st.keyed_at.map(|_| st.keyed_by)
    }

    /// A reference that does not keep the device alive.
    pub fn downgrade(&self) -> WeakGuard {
        WeakGuard { state: Arc::downgrade(&self.state) }
    }
}

/// A `GuardHandle` that does not keep its device alive: it upgrades to nothing once the
/// `Guarded` device is dropped.
#[derive(Clone)]
pub struct WeakGuard {
    state: Weak<Mutex<GuardState>>,
}

impl WeakGuard {
    pub fn upgrade(&self) -> Option<GuardHandle> {
        self.state.upgrade().map(|state| GuardHandle { state })
    }
}

/// The guarded PTT of the engine's Hamlib rig (`set_rig_guard`), held weakly.
static RIG_GUARD: Mutex<Option<WeakGuard>> = Mutex::new(None);

/// Register the guarded PTT that keys the engine's Hamlib rig (None: the engine keys no
/// Hamlib rig): rigctld sessions that are not tied to a device find it with `rig_guard`.
pub fn set_rig_guard(g: Option<&GuardHandle>) {
    *RIG_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = g.map(GuardHandle::downgrade);
}

/// The guarded PTT of the engine's Hamlib rig, while that device exists.
pub fn rig_guard() -> Option<GuardHandle> {
    RIG_GUARD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(WeakGuard::upgrade)
}

impl Ptt for Guarded {
    fn set(&mut self, on: bool) -> io::Result<()> {
        guarded_set(&self.state, on, ENGINE)
    }
    fn lead(&self) -> f64 {
        lock_state(&self.state).dev.lead()
    }
    fn tail(&self) -> f64 {
        lock_state(&self.state).dev.tail()
    }
    fn latency(&self) -> f64 {
        lock_state(&self.state).dev.latency()
    }
    fn describe(&self) -> String {
        let d = lock_state(&self.state).dev.describe();
        if self.max > 0.0 { format!("{d}, max {} s", self.max) } else { d }
    }
    fn check(&mut self) -> io::Result<String> {
        lock_state(&self.state).dev.check()
    }
    fn key_soon(&mut self, at: f64) {
        lock_state(&self.state).dev.key_soon(at)
    }
    fn unkey_soon(&mut self, at: f64) {
        lock_state(&self.state).dev.unkey_soon(at)
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        let mut st = lock_state(&self.state);
        if st.keyed_at.take().is_some() {
            let _ = st.dev.set(false);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    /// A stand-in rigctld: answers `T n` with RPRT 0 and `t` with the PTT state.
    fn fake_rigctld() -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let log = Arc::new(Mutex::new(Vec::new()));
        let lg = log.clone();
        thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut w = s.try_clone().unwrap();
            let mut ptt = 0;
            for line in BufReader::new(s).lines() {
                let line = line.unwrap();
                lg.lock().unwrap().push(line.clone());
                let reply = match line.as_str() {
                    "t" => format!("{ptt}\n"),
                    "T 1" => { ptt = 1; "RPRT 0\n".into() }
                    "T 0" => { ptt = 0; "RPRT 0\n".into() }
                    _ => "RPRT -1\n".into(),
                };
                w.write_all(reply.as_bytes()).unwrap();
            }
        });
        (addr, log)
    }

    #[test]
    fn rigctld_keys_and_calibrates() {
        let (addr, log) = fake_rigctld();
        let mut r = Rigctld::connect(&addr, 0.05, 0.02).unwrap();
        let lat = r.calibrate(5).unwrap();
        assert!(lat >= 0.0 && lat < 0.05);
        r.set(true).unwrap();
        assert_eq!(r.command("t", true).unwrap(), "1");
        r.set(false).unwrap();
        assert!(r.command("X 9", false).is_err());
        let l = log.lock().unwrap().clone();
        assert_eq!(&l[5..], &["T 1", "t", "T 0", "X 9"]);
        assert!((r.lead() + r.latency() - 0.05 - lat).abs() < 1e-12);
    }

    /// The guard tests and the tests that run in real time (a clock writer, a simulated radio)
    /// run one at a time: `release_all` and the panic hook reach every device, and a real-time
    /// test keeps its timing only without the others' load.
    pub(crate) static SERIAL: Mutex<()> = Mutex::new(());

    /// A PTT that records its calls.
    struct Rec(Arc<Mutex<Vec<bool>>>);
    impl Ptt for Rec {
        fn set(&mut self, on: bool) -> io::Result<()> {
            self.0.lock().unwrap().push(on);
            Ok(())
        }
        fn lead(&self) -> f64 { 0.01 }
        fn tail(&self) -> f64 { 0.02 }
        fn describe(&self) -> String { "rec".into() }
    }

    #[test]
    fn guard_releases_after_max() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let log = Arc::new(Mutex::new(Vec::new()));
        let trips = Arc::new(Mutex::new(Vec::new()));
        let t2 = trips.clone();
        let mut g = Guarded::new(Box::new(Rec(log.clone())), 0.2,
                                 Some(Box::new(move |m| t2.lock().unwrap().push(m))));
        assert_eq!((g.lead(), g.tail()), (0.01, 0.02));
        // a short key-down is left alone
        g.set(true).unwrap();
        thread::sleep(Duration::from_millis(100));
        g.set(false).unwrap();
        thread::sleep(Duration::from_millis(250));
        assert!(trips.lock().unwrap().is_empty());
        // a long one is released once, and reported
        g.set(true).unwrap();
        g.set(true).unwrap();
        let t = Instant::now();
        while g.keyed() && t.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(5));
        }
        let held = t.elapsed().as_secs_f64();
        assert!(!g.keyed() && held >= 0.19 && held < 1.0, "{held}");
        thread::sleep(Duration::from_millis(300));
        assert_eq!(*trips.lock().unwrap(), vec![0.2]);
        assert_eq!(*log.lock().unwrap(), vec![true, false, true, true, false]);
        // keying again works; drop releases
        g.set(true).unwrap();
        drop(g);
        assert_eq!(*log.lock().unwrap(), vec![true, false, true, true, false, true, false]);
    }

    #[test]
    fn guard_without_max_and_release_all() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut g = Guarded::new(Box::new(Rec(log.clone())), 0.0, None);
        g.set(true).unwrap();
        thread::sleep(Duration::from_millis(50));
        assert!(g.keyed());
        release_all();
        assert!(!g.keyed());
        assert_eq!(*log.lock().unwrap(), vec![true, false]);
        drop(g);
        assert_eq!(*log.lock().unwrap(), vec![true, false]);
    }

    #[test]
    fn panic_hook_releases() {
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut g = Guarded::new(Box::new(Rec(log.clone())), 0.0, None);
        g.set(true).unwrap();
        assert!(thread::spawn(|| panic!("test panic")).join().is_err());
        assert!(!g.keyed());
        assert_eq!(*log.lock().unwrap(), vec![true, false]);
    }
}
