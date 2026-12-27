//! A simulated (tr)uSDX on the far side of a serial port, for tests: the bytes written leave
//! the port's queue at the line's byte rate and go through the radio's CAT parser (`TX0`,
//! `RX`, `UA0/1/2`, `ID`, `FA`, `MD`, `IF`); samples after `TX0;` are played at the line's
//! byte rate ([`TX_RATE`], optionally off by some ppm) onto the air (to a peer radio,
//! resampled to its receive rate, and kept with their wall times); the receiver samples the
//! air at [`RX_RATE`] (optionally off by some ppm), adds noise,
//! quantises to 8 bits and streams the bytes (`US...;`) while asked to and not keyed. The air
//! reaches the receiver AIR_DELAY late (a jitter buffer between the two radios' threads).

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::Duration;

use super::{byte, level, Wire, WireRead, RX_RATE, TX_RATE};
use crate::resample::Resampler;
use crate::{now, sleep_until};

/// How the simulated radio receives.
#[derive(Debug, Clone)]
pub struct SimConfig {
    /// Gain from the air to the sample bytes.
    pub rx_gain: f32,
    /// Noise RMS added to the air before the gain.
    pub noise: f32,
    /// The receive sample clock's error, parts per million.
    pub rx_ppm: f64,
    /// The line's byte rate's error (the transmit side), parts per million.
    pub tx_ppm: f64,
    /// Whether `ID;` is answered (some firmware gives no reply).
    pub answers_id: bool,
    /// The radio's time step, s (bytes come out in pieces of this length).
    pub step: f64,
}

impl SimConfig {
    /// The receiver's real sample rate, S/s.
    pub fn rx_rate(&self) -> f64 {
        RX_RATE as f64 * (1.0 + self.rx_ppm * 1e-6)
    }
    /// The line's real byte rate, B/s.
    pub fn line_rate(&self) -> f64 {
        TX_RATE as f64 * (1.0 + self.tx_ppm * 1e-6)
    }
}

impl Default for SimConfig {
    fn default() -> Self {
        SimConfig { rx_gain: 1.0, noise: 0.0, rx_ppm: 0.0, tx_ppm: 0.0, answers_id: true, step: 0.002 }
    }
}

/// How much the air holds before the receiver reads it, s.
pub const AIR_DELAY: f64 = 0.01;

struct State {
    cfg: SimConfig,
    /// Written by the host, not yet out of the port.
    txq: VecDeque<u8>,
    cmd: Vec<u8>,
    /// After `TX0;`: bytes are samples until a `;`.
    tx_audio: bool,
    keyed: bool,
    /// 0: not streaming, 1 or 2: `UA1` / `UA2`.
    stream: u8,
    /// `US` sent and no `;` since.
    open: bool,
    rxq: VecDeque<u8>,
    /// What the antenna hears, at the receiver's real rate.
    air: VecDeque<f32>,
    /// The air is read once it holds AIR_DELAY (the peer's steps are not in step with this
    /// radio's).
    air_on: bool,
    tx_res: Resampler,
    /// Samples played (wall time, level), at the line's rate.
    played: Vec<(f64, f32)>,
    commands: Vec<String>,
    line_t: f64,
    rx_t: f64,
    rx_n: u64,
    seed: u64,
    closed: bool,
    /// Until this wall time the host reads nothing, and received bytes beyond `keep` waiting
    /// are lost (a reader starved of CPU, the port's buffer overflowing).
    starve_until: f64,
    keep: usize,
    peer: Option<Weak<Shared>>,
}

struct Shared {
    st: Mutex<State>,
    cond: Condvar,
}

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.st.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn emit(&mut self, b: &[u8]) {
        self.rxq.extend(b);
    }

    fn reply(&mut self, r: &str) {
        if self.open {
            self.emit(b";");
            self.emit(r.as_bytes());
            self.emit(b";US");
        } else {
            self.emit(r.as_bytes());
            self.emit(b";");
        }
    }

    fn close_stream(&mut self) {
        if self.open {
            self.emit(b";");
            self.open = false;
        }
    }

    fn exec(&mut self) {
        let c = String::from_utf8_lossy(self.cmd.trim_ascii()).into_owned();
        self.cmd.clear();
        if c.is_empty() {
            return;
        }
        self.commands.push(c.clone());
        match c.as_str() {
            "TX0" | "TX" | "TX1" | "TX2" => {
                self.close_stream();
                self.keyed = true;
                self.tx_audio = c == "TX0";
            }
            "RX" => self.keyed = false,
            "UA0" => {
                self.stream = 0;
                self.close_stream();
            }
            "UA1" => self.stream = 1,
            "UA2" => self.stream = 2,
            "ID" if self.cfg.answers_id => self.reply("ID020"),
            "ID" => {}
            "FA" => self.reply("FA00007074000"),
            "MD" => self.reply("MD2"),
            "IF" => self.reply("IF00007074000     +00000000002000000"),
            _ => self.reply("E"),
        }
    }

    /// One byte leaves the port at wall time `t`; returns the air samples it adds.
    fn line(&mut self, b: u8, t: f64, out: &mut Vec<f32>) {
        if self.tx_audio {
            if b == b';' {
                self.tx_audio = false;
                self.cmd.clear();
                return;
            }
            let v = level(b);
            self.played.push((t, v));
            if self.keyed {
                out.extend(self.tx_res.process(&[v as f64]).into_iter().map(|y| y as f32));
            }
        } else if b == b';' {
            self.exec();
        } else {
            self.cmd.push(b);
        }
    }

    fn noise(&mut self) -> f32 {
        let mut s = 0.0;
        for _ in 0..4 {
            self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s += (self.seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5;
        }
        // four uniforms: variance 4/12
        s * (3.0f32).sqrt()
    }

    /// Advance to wall time `t`: the line, then the receiver. Returns the air samples played.
    fn step(&mut self, t: f64) -> Vec<f32> {
        let mut out = Vec::new();
        let line_rate = self.cfg.line_rate();
        let n = ((t - self.line_t) * line_rate) as usize;
        for k in 0..n {
            let Some(b) = self.txq.pop_front() else { break };
            let bt = self.line_t + (k + 1) as f64 / line_rate;
            self.line(b, bt, &mut out);
        }
        if self.txq.is_empty() {
            self.line_t = t;
        } else {
            self.line_t += n as f64 / line_rate;
        }
        let rate = self.cfg.rx_rate();
        let due = ((t - self.rx_t) * rate) as u64;
        while self.rx_n < due {
            self.rx_n += 1;
            if !self.air_on && self.air.len() as f64 >= AIR_DELAY * RX_RATE as f64 {
                self.air_on = true;
            }
            let a = if self.air_on { self.air.pop_front() } else { None };
            if a.is_none() {
                self.air_on = false;
            }
            let a = a.unwrap_or(0.0);
            let nz = if self.cfg.noise > 0.0 { self.noise() * self.cfg.noise } else { 0.0 };
            if self.stream > 0 && !self.keyed {
                if !self.open {
                    self.emit(b"US");
                    self.open = true;
                }
                let b = byte((a + nz) * self.cfg.rx_gain);
                if t >= self.starve_until || self.rxq.len() < self.keep {
                    self.emit(&[b]);
                }
            }
        }
        out
    }
}

/// The simulated radio; its thread runs until it is dropped.
pub struct Radio {
    sh: Arc<Shared>,
}

impl Radio {
    pub fn new(cfg: SimConfig) -> Radio {
        let t = now();
        let step = cfg.step;
        let mut tx_res = Resampler::new(TX_RATE, RX_RATE);
        if cfg.tx_ppm != 0.0 || cfg.rx_ppm != 0.0 {
            tx_res.set_rates(cfg.line_rate(), cfg.rx_rate());
        }
        let sh = Arc::new(Shared {
            st: Mutex::new(State {
                cfg, txq: VecDeque::new(), cmd: Vec::new(), tx_audio: false, keyed: false, stream: 0,
                open: false, rxq: VecDeque::new(), air: VecDeque::new(), air_on: false,
                tx_res, played: Vec::new(), commands: Vec::new(),
                line_t: t, rx_t: t, rx_n: 0, seed: 0x5eed, closed: false, starve_until: 0.0, keep: 0,
                peer: None,
            }),
            cond: Condvar::new(),
        });
        let w = Arc::downgrade(&sh);
        thread::Builder::new().name("trusdx-sim".into()).spawn(move || {
            let t0 = now();
            for k in 1u64.. {
                sleep_until(t0 + k as f64 * step);
                let Some(s) = w.upgrade() else { return };
                let (out, peer) = {
                    let mut st = lock(&s);
                    if st.closed {
                        return;
                    }
                    let out = st.step(now());
                    (out, st.peer.clone())
                };
                if !lock(&s).rxq.is_empty() {
                    s.cond.notify_all();
                }
                if let Some(p) = peer.and_then(|p| p.upgrade()) {
                    if !out.is_empty() {
                        lock(&p).air.extend(out);
                    }
                }
            }
        }).expect("sim thread");
        Radio { sh }
    }

    /// Two radios, each one's transmission on the other's air.
    pub fn pair(cfg: SimConfig) -> (Radio, Radio) {
        let a = Radio::new(cfg.clone());
        let b = Radio::new(cfg);
        lock(&a.sh).peer = Some(Arc::downgrade(&b.sh));
        lock(&b.sh).peer = Some(Arc::downgrade(&a.sh));
        (a, b)
    }

    /// The host's ends of the serial port.
    pub fn wires(&self) -> (Box<dyn WireRead>, Box<dyn Wire>) {
        (Box::new(HostRead(self.sh.clone())), Box::new(HostWrite(self.sh.clone())))
    }

    /// Put samples (at the receiver's real rate, [`SimConfig::rx_rate`]) on the air the
    /// receiver hears, starting now.
    pub fn hear(&self, x: &[f32]) {
        lock(&self.sh).air.extend(x);
    }

    /// The CAT commands the radio has taken so far.
    pub fn commands(&self) -> Vec<String> {
        lock(&self.sh).commands.clone()
    }

    pub fn keyed(&self) -> bool {
        lock(&self.sh).keyed
    }

    /// Samples played on the air so far: (wall time, level) at TX_RATE.
    pub fn played(&self) -> Vec<(f64, f32)> {
        lock(&self.sh).played.clone()
    }

    pub fn clear_played(&self) {
        lock(&self.sh).played.clear();
    }

    /// The host reads nothing for `secs` s; received bytes beyond `keep` waiting are lost.
    pub fn starve(&self, secs: f64, keep: usize) {
        let mut st = lock(&self.sh);
        st.starve_until = now() + secs;
        st.keep = keep;
    }

    /// The port disappears: reads and writes fail from now on.
    pub fn unplug(&self) {
        lock(&self.sh).closed = true;
        self.sh.cond.notify_all();
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        self.unplug();
    }
}

struct HostRead(Arc<Shared>);
struct HostWrite(Arc<Shared>);

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "simulated radio unplugged")
}

impl WireRead for HostRead {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut st = lock(&self.0);
        if now() < st.starve_until && !st.closed {
            drop(st);
            thread::sleep(Duration::from_millis(20));
            return Ok(0);
        }
        if st.rxq.is_empty() && !st.closed {
            st = self.0.cond.wait_timeout(st, Duration::from_millis(20)).unwrap_or_else(|e| e.into_inner()).0;
        }
        if st.closed {
            return Err(gone());
        }
        let n = st.rxq.len().min(buf.len());
        for (o, b) in buf.iter_mut().zip(st.rxq.drain(..n)) {
            *o = b;
        }
        Ok(n)
    }
}

impl Wire for HostWrite {
    fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
        let mut st = lock(&self.0);
        if st.closed {
            return Err(gone());
        }
        if st.txq.is_empty() {
            st.line_t = now();
        }
        st.txq.extend(b);
        Ok(())
    }
    fn queued(&mut self) -> io::Result<usize> {
        Ok(lock(&self.0).txq.len())
    }
    fn clear(&mut self) -> io::Result<()> {
        lock(&self.0).txq.clear();
        Ok(())
    }
}
