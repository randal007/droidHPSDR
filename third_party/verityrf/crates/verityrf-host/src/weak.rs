//! The weak-link hearing (off unless `modem.weak_links`): bursts
//! under the noise named by their tones alone with no energy onset — a connect request
//! found on a fixed grid of the stream ([`RequestWatch`]), the short answers to this station's
//! bursts scored at every alignment after its burst's end ([`BlindLv`]) — and frames decoded
//! where they must be after its burst.

use std::collections::HashMap;

use verityrf_modem::link::response_level;
use verityrf_modem::name::{Name, Sender};
use crate::iface::HeardName;
use verityrf_modem::matcher::{self, Book, Spectra, N, THRESHOLD, TOP_BIN};

/// The tone-only search's alignment step, samples.
pub const BLIND_STEP: i64 = 128;
/// s after this station's burst's end searched for an answer with no onset.
pub const BLIND_SPAN: f64 = 1.0;
/// The same on a weak link.
pub const BLIND_SPAN_WEAK: f64 = 2.5;
/// A weak link's tone-only naming over the two-tone messages' best.
pub const BLIND_F2_WEAK: f64 = 1.5;
/// The tone-only naming's lowest score.
pub const BLIND_MIN: f64 = 0.15;
/// A request's tone score taken with no onset.
pub const REQ_MIN: f32 = 0.15;
/// ... with at least this share of its symbols' tones the strongest of their spectrum
/// (within 3 dB).
pub const REQ_STRONG: f64 = 0.3;
/// The whole request is named when its start scores this share of the retry's.
pub const REQ_WHOLE: f64 = 0.88;
/// s of timing retries per place of a frame decoded with no onset.
pub const BLIND_FRAME_LIMIT: f64 = 0.6;
/// The highest level a frame with no onset is tried at.
pub const BLIND_FRAME_TOP: i32 = 4;
/// s a frame with no onset may take once its audio is in.
pub const BLIND_FRAME_BUDGET: f64 = 2.0;
/// s after this station's burst's end where a frame with no onset is decoded, in this order.
pub const BLIND_FRAME_AT: [f64; 3] = [0.27, 0.15, 0.39];
/// The tone-only naming's best over every other single-tone message.
pub const BLIND_RATIO: f64 = 3.0;
/// The longest message named by its tones alone, symbols.
pub const BLIND_LEN: usize = 32;
/// An onset this far over the threshold is a burst the matcher names.
pub const BLIND_LOUD: f64 = 2.0;
/// Bins kept per symbol spectrum (the rest are never counted).
const W: usize = TOP_BIN + 1;

/// The messages that may be named with no onset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Blind {
    #[default]
    None,
    /// The connect responses (prefixed or short) that announce a handshake level.
    Responses,
    /// The listener's single-tone messages (families 0 and 1).
    ListenerF01,
    /// The caller's single-tone messages (families 0 and 1).
    CallerF01,
}

impl Blind {
    /// The names of `book` this set holds.
    pub fn names(self, book: &Book, heard: &[HeardName], bw: u32) -> Vec<String> {
        let f01 = |n: &HeardName, s: Sender| {
            matches!(n.msg, Name::Burst { sender, fam: 0 | 1, .. } if sender == s)
        };
        let keep = |n: &HeardName| match self {
            Blind::None => false,
            Blind::Responses => n.to.is_none() && response_level(&n.msg, bw).is_some(),
            Blind::ListenerF01 => f01(n, Sender::Listener),
            Blind::CallerF01 => f01(n, Sender::Caller),
        };
        book.names.iter().zip(heard).filter(|(_, h)| keep(h)).map(|(n, _)| n.clone()).collect()
    }
}

/// The float sum of a contiguous run of up to 128 items, in a fixed order: below 8 items added
/// in turn from -0; else eight running sums (item `i` into sum `i % 8`, over the length rounded
/// down to a multiple of 8) combined as ((s0 + s1) + (s2 + s3)) + ((s4 + s5) + (s6 + s7)), then
/// the remaining items added in turn.
pub fn np_sum<T>(a: &[T]) -> T
where
    T: Copy + std::ops::Add<Output = T> + From<i8> + std::ops::Neg<Output = T>,
{
    let n = a.len();
    debug_assert!(n <= 128);
    if n < 8 {
        let mut r = -T::from(0);
        for &v in a {
            r = r + v;
        }
        return r;
    }
    let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
    let mut i = 8;
    while i < n - n % 8 {
        for j in 0..8 {
            r[j] = r[j] + a[i + j];
        }
        i += 8;
    }
    let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
    while i < n {
        res = res + a[i];
        i += 1;
    }
    res
}

/// Symbol spectra (power shares, bins 0..=TOP_BIN) of `x` from each of `starts` (relative to
/// x), as f64.
fn spectra(sp: &mut Spectra, x: &[f64], starts: &[usize]) -> Vec<Vec<f64>> {
    let mut row = vec![0.0; N / 2 + 1];
    starts.iter().map(|&s| {
        sp.fractions(x, s, &mut row);
        row[..W].to_vec()
    }).collect()
}

/// A connect request by its tones alone (under the noise, or among other signals with no
/// energy onset of its own): every alignment of the stream on a HOP-sample grid, each grid
/// point's symbol spectrum taken once, the requests' tone sequences scored at every start as
/// the stream arrives. A request is found by its message (the sync and the 31 tones every
/// request to the call carries, a retry's whole sequence); the whole request's sequence only
/// decides whether the prefix was sent too. A start is taken at REQ_MIN when it is the best
/// within a symbol either side, then refined to 16 samples.
pub struct RequestWatch {
    names: Vec<String>,
    /// Each sequence's frequency offset, bins (every request is also looked for up to
    /// [`matcher::SHIFTS`] bins either side).
    shifts: Vec<i32>,
    seqs: Vec<Vec<[usize; 2]>>,
    lens: Vec<usize>,
    step: usize,
    span: usize,
    /// Stream index of row 0.
    pub pos: i64,
    rows: Vec<[f32; W]>,
    scored: usize,
    sc: Vec<Vec<f32>>,
}

impl RequestWatch {
    pub const HOP: i64 = 256;

    pub fn new(book: &Book, names: &[String], start: i64) -> RequestWatch {
        let mut out = RequestWatch { names: Vec::new(), shifts: Vec::new(), seqs: Vec::new(), lens: Vec::new(),
                                     step: N / Self::HOP as usize, span: 0, pos: start.max(0),
                                     rows: Vec::new(), scored: 0, sc: Vec::new() };
        let mut shifts: Vec<i32> = (-matcher::SHIFTS..=matcher::SHIFTS).collect();
        shifts.sort_by_key(|v| v.abs());
        for &sh in &shifts {
            for n in names {
                if let Some(i) = book.names.iter().position(|b| b == n) {
                    // a single tone's second slot (0) stays where it is
                    let seq: Vec<[usize; 2]> = book.seqs[i].iter().map(|p| {
                        let mv = |b: usize| if b == 0 { 0 } else { (b as i32 + sh).clamp(1, TOP_BIN as i32) as usize };
                        [mv(p[0]), mv(p[1])]
                    }).collect();
                    out.names.push(n.clone());
                    out.shifts.push(sh);
                    out.lens.push(seq.len());
                    out.seqs.push(seq);
                    out.sc.push(Vec::new());
                }
            }
        }
        out.span = out.lens.iter().max().copied().unwrap_or(0) * out.step + 2 * out.step;
        out
    }

    /// The stream index just past the last row.
    pub fn reach(&self) -> i64 {
        self.pos + self.rows.len() as i64 * Self::HOP
    }

    /// Feed what is in (`audio(a, b)`: stream samples [a, b) as f64; `n_avail` samples are
    /// in): (name index, score, start) of a request found.
    pub fn update(&mut self, sp: &mut Spectra, audio: &dyn Fn(i64, i64) -> Vec<f64>, n_avail: i64)
                  -> Option<(String, f64, i64)> {
        let n_new = (n_avail - N as i64 - self.pos).div_euclid(Self::HOP) + 1 - self.rows.len() as i64;
        if n_new > 0 {
            let a = self.pos + self.rows.len() as i64 * Self::HOP;
            let b = a + (n_new - 1) * Self::HOP + N as i64;
            let x = audio(a, b);
            let starts: Vec<usize> = (0..n_new as usize).map(|i| i * Self::HOP as usize).collect();
            for r in spectra(sp, &x, &starts) {
                let mut row = [0f32; W];
                for (d, v) in row.iter_mut().zip(r) {
                    *d = v as f32;
                }
                self.rows.push(row);
            }
        }
        let step = self.step;
        for t in 0..self.names.len() {
            let (seq, l) = (&self.seqs[t], self.lens[t]);
            let last = self.rows.len() as i64 - ((l - 1) * step) as i64;
            let a = self.sc[t].len() as i64;
            if last <= a {
                continue;
            }
            let mut v = vec![0f32; l];
            for s in a as usize..last as usize {
                for (j, p) in seq.iter().enumerate() {
                    let row = &self.rows[s + j * step];
                    v[j] = row[p[0]] + row[p[1]];
                }
                let m = np_sum(&v) / l as f32;
                self.sc[t].push(m);
            }
        }
        let mut found: Option<(usize, f32, usize)> = None;
        for t in 0..self.names.len() {
            let sc = &self.sc[t];
            let hi = sc.len() as i64 - step as i64;
            if hi <= self.scored as i64 {
                continue;
            }
            let lo = (self.scored as i64 - step as i64).max(0) as usize;
            let seg = &sc[lo..];
            let mut k = 0;
            for (i, &v) in seg.iter().enumerate() {
                if v > seg[k] {
                    k = i;
                }
            }
            // a whole request's first ten tones are every request's: it is found by its
            // message (the retry's tones) and named whole below
            if self.names[t].starts_with("request") {
                continue;
            }
            if ((lo + k) as i64) < hi && seg[k] >= REQ_MIN && found.is_none_or(|f| seg[k] > f.1)
                && self.strong_share(t, lo + k) >= REQ_STRONG
            {
                found = Some((t, seg[k], lo + k));
            }
        }
        let hi = self.sc.iter().map(|s| s.len()).min().unwrap_or(0) as i64 - step as i64;
        if let Some((mut t, v, mut k)) = found {
            let mut v = v as f64;
            let n = &self.names[t];
            if let Some(rest) = n.strip_prefix("caller f0 m26") {
                // a retry's tones are the whole request's tail: the whole one if its prefix is
                // there too
                let whole = format!("request{rest}");
                let sh = self.shifts[t];
                if let Some(tw) = (0..self.names.len()).find(|&i| self.names[i] == whole && self.shifts[i] == sh) {
                    let kw = k as i64 - ((self.lens[tw] - self.lens[t]) * step) as i64;
                    if kw >= 0 && (kw as usize) < self.sc[tw].len()
                        && self.sc[tw][kw as usize] as f64 >= REQ_WHOLE * v
                    {
                        v = self.sc[tw][kw as usize] as f64;
                        t = tw;
                        k = kw as usize;
                    }
                }
            }
            let b0 = self.refine(sp, audio, t, self.pos + k as i64 * Self::HOP, n_avail);
            self.drop_rows(k + self.lens[t] * step);
            return Some((self.names[t].clone(), v, b0));
        }
        if hi > self.scored as i64 {
            self.scored = hi as usize;
        }
        // keep only what a later start can still use
        if self.scored > self.span {
            self.drop_rows(self.scored - self.span);
        }
        None
    }

    /// The share of message `t`'s symbols from row `k` whose tone is at least half the
    /// strongest bin of its symbol's spectrum: a request to this station holds its tones
    /// symbol after symbol; another station's request in the same mode meets them only
    /// where its own tones happen to fall on them.
    fn strong_share(&self, t: usize, k: usize) -> f64 {
        let (seq, l, step) = (&self.seqs[t], self.lens[t], self.step);
        let mut strong = 0;
        for (j, p) in seq.iter().enumerate() {
            let Some(row) = self.rows.get(k + j * step) else { return 0.0 };
            let top = row.iter().cloned().fold(0f32, f32::max);
            if top > 0.0 && row[p[0]] >= 0.5 * top {
                strong += 1;
            }
        }
        strong as f64 / l as f64
    }

    fn drop_rows(&mut self, k: usize) {
        let k = k.min(self.rows.len());
        self.rows.drain(..k);
        self.pos += k as i64 * Self::HOP;
        for s in self.sc.iter_mut() {
            s.drain(..k.min(s.len()));
        }
        self.scored = self.scored.saturating_sub(k);
    }

    /// The start within half a hop of `s0`, on 16 samples, whose symbols hold the most of the
    /// request's tone power.
    fn refine(&self, sp: &mut Spectra, audio: &dyn Fn(i64, i64) -> Vec<f64>, t: usize, s0: i64, n_avail: i64) -> i64 {
        let (seq, l) = (&self.seqs[t], self.lens[t]);
        let (mut best, mut at) = (-1.0f64, s0);
        let mut o = -Self::HOP / 2;
        while o <= Self::HOP / 2 {
            let st0 = s0 + o;
            let last = st0 + ((l - 1) * N) as i64;
            if st0 >= 0 && last + N as i64 <= n_avail {
                let x = audio(st0, last + N as i64);
                let starts: Vec<usize> = (0..l).map(|j| j * N).collect();
                let fr = spectra(sp, &x, &starts);
                let v: Vec<f64> = seq.iter().enumerate().map(|(j, p)| fr[j][p[0]] + fr[j][p[1]]).collect();
                let m = np_sum(&v) / l as f64;
                if m > best {
                    best = m;
                    at = st0;
                }
            }
            o += 16;
        }
        at
    }
}

/// The tone-only naming after this station's burst: every alignment from `after` on a BLIND_STEP
/// grid, each message of up to BLIND_LEN symbols scored on its tones, the best of each kept.
pub struct BlindLv {
    pub after: i64,
    pub offsets: Vec<i64>,
    /// alignments done per symbol (a prefix)
    pub filled: Vec<usize>,
    frac: Vec<f32>,
    /// per message: the best score so far and its alignment
    best: HashMap<String, (f32, i64)>,
    /// per length: alignments scored
    done: HashMap<usize, usize>,
}

impl BlindLv {
    pub fn new(after: i64, span: f64) -> BlindLv {
        let offsets: Vec<i64> = (0..(span * 48000.0) as i64).step_by(BLIND_STEP as usize).collect();
        let n = offsets.len();
        BlindLv { after, offsets, filled: vec![0; BLIND_LEN], frac: vec![0.0; n * BLIND_LEN * W],
                  best: HashMap::new(), done: HashMap::new() }
    }

    fn row(&self, o: usize, sym: usize) -> &[f32] {
        let i = (o * BLIND_LEN + sym) * W;
        &self.frac[i..i + W]
    }

    /// Take every spectrum whose audio is now in.
    pub fn update(&mut self, sp: &mut Spectra, audio: &dyn Fn(i64, i64) -> Vec<f64>, n_avail: i64) {
        let mut row = vec![0.0; N / 2 + 1];
        for i in 0..BLIND_LEN {
            let lim = n_avail - self.after - ((i + 1) * N) as i64;
            let k = self.offsets.partition_point(|&o| o <= lim);
            if k <= self.filled[i] {
                if k == 0 {
                    break;
                }
                continue;
            }
            let lo = self.after + (i * N) as i64 + self.offsets[self.filled[i]];
            let hi = self.after + (i * N) as i64 + self.offsets[k - 1] + N as i64;
            let x = audio(lo, hi);
            for o in self.filled[i]..k {
                let st = self.after + (i * N) as i64 + self.offsets[o];
                if st < 0 {
                    continue;
                }
                sp.fractions(&x, (st - lo) as usize, &mut row);
                let j = (o * BLIND_LEN + i) * W;
                for (d, &v) in self.frac[j..j + W].iter_mut().zip(&row) {
                    *d = v as f32;
                }
            }
            self.filled[i] = k;
        }
    }

    /// Score the alignments new since the last look; (name, score, start, end) of an answer
    /// named: the best of `names` scores at least BLIND_MIN (under the matcher's bar),
    /// BLIND_RATIO times every other single-tone message and `f2` times every two-tone one.
    pub fn name(&mut self, book: &Book, names: &[String], weak: bool) -> Option<(String, f64, i64, i64, f64)> {
        let mut fresh = false;
        for (l, idx) in &book.by_len {
            let lm = *l;
            if lm > BLIND_LEN {
                continue;
            }
            let a = self.done.get(&lm).copied().unwrap_or(0);
            let n_off = self.filled[lm - 1];
            if n_off <= a {
                continue;
            }
            fresh = true;
            let mut v = vec![0f32; lm];
            for &t in idx {
                let seq = &book.seqs[t];
                let mut bk: Option<(f32, usize)> = None;
                for o in a..n_off {
                    for (s, p) in seq.iter().take(lm).enumerate() {
                        let row = self.row(o, s);
                        v[s] = row[p[0]] + row[p[1]];
                    }
                    let m = np_sum(&v) / lm as f32;
                    if bk.is_none_or(|b| m > b.0) {
                        bk = Some((m, o));
                    }
                }
                let (m, o) = bk.unwrap();
                let name = &book.names[t];
                if self.best.get(name).is_none_or(|b| m as f64 > b.0 as f64) {
                    self.best.insert(name.clone(), (m, self.offsets[o]));
                }
            }
            self.done.insert(lm, n_off);
        }
        if !fresh {
            return None;
        }
        // (score, name, offset): the greatest, ties by name then offset
        let mut mine: Option<(f32, &String, i64)> = None;
        for (n, &(v, o)) in &self.best {
            if !names.contains(n) {
                continue;
            }
            let c = (v, n, o);
            let better = match mine {
                None => true,
                Some(m) => c.0 > m.0 || (c.0 == m.0 && (c.1 > m.1 || (c.1 == m.1 && c.2 > m.2))),
            };
            if better {
                mine = Some(c);
            }
        }
        let (mv, mn, mo) = mine?;
        let mv = mv as f64;
        let rival = self.best.iter()
            .filter(|(n, _)| *n != mn && !n.contains(" f2 ") && !n.starts_with("response"))
            .map(|(_, &(v, _))| v as f64).fold(0.0f64, f64::max);
        let rival2 = self.best.iter().filter(|(n, _)| n.contains(" f2 "))
            .map(|(_, &(v, _))| v as f64).fold(0.0f64, f64::max);
        let f2 = if weak { BLIND_F2_WEAK } else { 2.0 };
        if !(BLIND_MIN <= mv && mv < THRESHOLD) || mv < BLIND_RATIO * rival || mv < f2 * rival2 {
            return None;
        }
        let i = book.names.iter().position(|n| n == mn)?;
        let b0 = self.after + mo;
        Some((mn.clone(), mv, b0, b0 + (book.length(i) * N) as i64, rival))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn np_sum_small_and_blocked() {
        let a: Vec<f32> = (0..20).map(|i| 0.1 * i as f32).collect();
        let r = np_sum(&a);
        assert!((r - 19.0).abs() < 1e-5);
        assert_eq!(np_sum::<f64>(&[]), -0.0);
    }
}
