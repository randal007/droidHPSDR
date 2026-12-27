//! A device's real sample rate from when its samples arrive (or leave): a least-squares line
//! through (samples counted, wall time) over each unbroken run of samples ("segment"), the
//! runs pooled with their own offsets (a slope common to all), older runs fading out.
//! Arrival jitter averages out over the many points of a run; a pause or a restart only ends
//! a run. A run whose own rate is further than [`RUN_MAX_OFF`] from the nominal rate (samples
//! lost while the reader was starved of CPU) is left out.

/// A run longer than this is closed and a new one begun (so old samples can fade), s.
const SEGMENT_MAX: f64 = 60.0;
/// Pooled runs lose half their weight per this long, s.
const HALF_LIFE: f64 = 600.0;
/// No rate until the runs together span this long, s.
pub const MIN_SPAN: f64 = 3.0;
/// A run whose rate is further than this from the nominal one is left out (a stream losing
/// samples), and no rate further than this is given.
pub const RUN_MAX_OFF: f64 = 0.01;

#[derive(Debug, Clone, Default)]
struct Seg {
    n0: f64,
    t0: f64,
    k: f64,
    sn: f64,
    st: f64,
    snn: f64,
    snt: f64,
    last_t: f64,
    last_n: u64,
}

impl Seg {
    fn sxx(&self) -> f64 {
        if self.k < 2.0 { 0.0 } else { self.snn - self.sn * self.sn / self.k }
    }
    fn sxy(&self) -> f64 {
        if self.k < 2.0 { 0.0 } else { self.snt - self.sn * self.st / self.k }
    }
    fn span(&self) -> f64 {
        self.last_t - self.t0
    }
    /// Whether the run's own rate is near `nominal` (a short run counts: its rate is too
    /// rough to judge).
    fn plausible(&self, nominal: f64) -> bool {
        let (sxx, sxy) = (self.sxx(), self.sxy());
        if self.span() < 1.0 {
            return sxy > 0.0;
        }
        sxy > 0.0 && (sxx / sxy / nominal - 1.0).abs() <= RUN_MAX_OFF
    }
}

/// The rate of a stream of samples measured against the wall clock.
#[derive(Debug, Clone)]
pub struct RateMeter {
    nominal: f64,
    /// Closed runs: their summed centred sums and spans (faded), and when the last closed.
    sxx: f64,
    sxy: f64,
    span: f64,
    closed_at: Option<f64>,
    seg: Option<Seg>,
}

impl RateMeter {
    pub fn new(nominal: f64) -> RateMeter {
        RateMeter { nominal, sxx: 0.0, sxy: 0.0, span: 0.0, closed_at: None, seg: None }
    }

    /// `n` samples counted (from any origin, rising within a run) at wall time `t`; a count
    /// or time going back begins a new run.
    pub fn add(&mut self, n: u64, t: f64) {
        if self.seg.as_ref().is_some_and(|s| t - s.t0 > SEGMENT_MAX || n < s.last_n || t < s.last_t) {
            self.end();
        }
        let s = self.seg.get_or_insert_with(|| Seg { n0: n as f64, t0: t, last_t: t, ..Seg::default() });
        s.last_n = n;
        let (x, y) = (n as f64 - s.n0, t - s.t0);
        s.k += 1.0;
        s.sn += x;
        s.st += y;
        s.snn += x * x;
        s.snt += x * y;
        s.last_t = t;
    }

    /// The current run ends (a pause, a restart, keying).
    pub fn end(&mut self) {
        let Some(s) = self.seg.take() else { return };
        if s.k < 2.0 || !s.plausible(self.nominal) {
            return;
        }
        let w = self.closed_at.map_or(1.0, |c| 0.5f64.powf((s.last_t - c).max(0.0) / HALF_LIFE));
        self.sxx = self.sxx * w + s.sxx();
        self.sxy = self.sxy * w + s.sxy();
        self.span = self.span * w + s.span();
        self.closed_at = Some(s.last_t);
    }

    /// The rate measured, S/s: None until the runs span MIN_SPAN, or when it is further than
    /// RUN_MAX_OFF from the nominal rate.
    pub fn rate(&self) -> Option<f64> {
        let (mut sxx, mut sxy, mut span) = (self.sxx, self.sxy, self.span);
        if let Some(s) = self.seg.as_ref().filter(|s| s.plausible(self.nominal)) {
            sxx += s.sxx();
            sxy += s.sxy();
            span += s.span();
        }
        if span < MIN_SPAN || sxy <= 0.0 {
            return None;
        }
        // the line's slope is seconds per sample
        let r = sxx / sxy;
        ((r / self.nominal - 1.0).abs() <= RUN_MAX_OFF).then_some(r)
    }

    /// How long the runs measured span together (faded), s.
    pub fn span(&self) -> f64 {
        self.span + self.seg.as_ref().map_or(0.0, |s| s.span())
    }

    pub fn nominal(&self) -> f64 {
        self.nominal
    }
}

/// A rate moved toward a target at most `slew` (a fraction of it) per second.
#[derive(Debug, Clone)]
pub struct Slewed {
    pub now: f64,
    at: Option<f64>,
    slew: f64,
}

impl Slewed {
    pub fn new(rate: f64, slew: f64) -> Slewed {
        Slewed { now: rate, at: None, slew }
    }

    /// Move toward `target` for the time since the last call (`t`: wall time); the rate now.
    pub fn toward(&mut self, target: f64, t: f64) -> f64 {
        let dt = self.at.map_or(0.0, |a| (t - a).clamp(0.0, 1.0));
        self.at = Some(t);
        let max = self.now * self.slew * dt;
        self.now += (target - self.now).clamp(-max, max);
        self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples at `rate` arriving in reads every `every` s, each read late by up to `jitter` s.
    fn feed(m: &mut RateMeter, rate: f64, t0: f64, secs: f64, every: f64, jitter: f64, seed: &mut u64) {
        let mut t = t0;
        while t < t0 + secs {
            t += every;
            let n = ((t - t0) * rate) as u64;
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let late = (*seed >> 11) as f64 / (1u64 << 53) as f64 * jitter;
            m.add(n, t + late);
        }
    }

    #[test]
    fn rate_through_jitter_and_pauses() {
        let mut seed = 1;
        let mut m = RateMeter::new(7825.0);
        feed(&mut m, 7798.7, 100.0, 2.0, 0.004, 0.003, &mut seed);
        assert_eq!(m.rate(), None, "before MIN_SPAN");
        m.end();
        feed(&mut m, 7798.7, 102.5, 2.0, 0.004, 0.003, &mut seed);
        let r = m.rate().unwrap();
        assert!((r / 7798.7 - 1.0).abs() < 1e-4, "{r}");
        // runs broken by pauses (keying), each with its own start
        let mut m = RateMeter::new(7825.0);
        for k in 0..4 {
            feed(&mut m, 7812.2, 200.0 + 10.0 * k as f64, 1.5, 0.004, 0.003, &mut seed);
            m.end();
        }
        let r = m.rate().unwrap();
        assert!((r / 7812.2 - 1.0).abs() < 2e-4, "{r}");
        // a change of rate is followed; old runs fade
        for k in 0..30 {
            feed(&mut m, 7805.0, 300.0 + 61.0 * k as f64, 60.0, 0.01, 0.003, &mut seed);
        }
        let r = m.rate().unwrap_or_else(|| panic!("{m:?}"));
        assert!((r / 7805.0 - 1.0).abs() < 1e-4, "{r}");
        // a stream far off the nominal rate is not taken
        let mut m = RateMeter::new(7825.0);
        feed(&mut m, 7000.0, 0.0, 5.0, 0.004, 0.0, &mut seed);
        assert_eq!(m.rate(), None);
        // a run that lost samples (a starved reader: 5420 S/s) is left out of good ones
        let mut m = RateMeter::new(7825.0);
        feed(&mut m, 5420.9, 0.0, 30.0, 0.004, 0.0, &mut seed);
        m.end();
        feed(&mut m, 7810.0, 40.0, 4.0, 0.004, 0.003, &mut seed);
        let r = m.rate().unwrap();
        assert!((r / 7810.0 - 1.0).abs() < 2e-4, "{r}");
    }

    #[test]
    fn slewed_moves_at_most_its_slew() {
        let mut s = Slewed::new(7825.0, 300e-6);
        s.toward(7798.7, 0.0);
        let r = s.toward(7798.7, 1.0);
        assert!((7825.0 - r - 7825.0 * 300e-6).abs() < 1e-9, "{r}");
        for k in 2..20 {
            s.toward(7798.7, k as f64);
        }
        assert_eq!(s.now, 7798.7);
    }
}
