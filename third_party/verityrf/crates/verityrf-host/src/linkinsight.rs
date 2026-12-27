//! What a speed test's figures say: per direction the mode's top level, the level the
//! receiver's S/N supports (from the modem's own level tables), what held the link below it,
//! time-weighted measures; and suggestions, each from a measurement and quoting it, for the
//! station that can act on it. A rule that cannot tell its cause says nothing, or names the
//! candidates.

use serde_json::{json, Value};

use crate::linkmeter::{Own, RxStats};
use crate::protocol::bps;

/// The S/N over its threshold an FM level needs to be kept (the adaptation's stay penalty
/// and the margin its first frames carry), dB.
pub const FM_MARGIN: f64 = 1.0;
/// The same for HF (the S/N rule's margin), dB.
pub const HF_MARGIN: f64 = verityrf_modem::rules::SNR_MARGIN;
/// The levels an unregistered call's link is held to: FM, HF.
pub const UNREGISTERED_TOP: (u32, u32) = (verityrf_fm::arq::adapt::UNREGISTERED_TOP as u32,
                                          verityrf_modem::rules::UNREGISTERED_CAP as u32);

/// Suggestion thresholds.
/// Input samples at full scale, % of the receive time.
pub const CLIP_PCT: f64 = 0.01;
/// The other station's signal at the input, RMS dBFS: under this it is far too low (FM; HF).
pub const LOW_FM_DB: f64 = -45.0;
pub const LOW_HF_DB: f64 = -30.0;
/// Signal blocks with a sample at full scale, %: under this the clipping is not the signal's.
pub const FULL_PCT: f64 = 0.5;
/// A signal at this RMS or more is near full scale itself, dBFS.
pub const LOUD_DB: f64 = -10.0;
/// Between signals, digital silence for at least this % of the time: a squelch or gate.
pub const SILENT_PCT: f64 = 50.0;
/// The other station's block peaks over its RMS under this: flattened before the air, dB (FM:
/// HF's own signals read 7-8 dB, too close to tell).
pub const CREST_LOW_DB: f64 = 6.0;
/// Receive audio silent this long after the end of a transmission's audio: the start of the
/// reply is lost, s (FM; HF).
pub const DEAF_FM_S: f64 = 0.1;
pub const DEAF_HF_S: f64 = 0.1;
/// Transmissions the silence after them is measured over, at least.
pub const DEAF_N: usize = 3;
/// One way's S/N this much under the other's: that direction's transmitter is weaker, dB.
pub const ASYM_DB: f64 = 6.0;
/// Failed frames, %, at a good S/N: a cause outside the S/N.
pub const FAIL_PCT: f64 = 20.0;
/// The receiver ran this far behind its input, s.
pub const LAG_S: f64 = 1.5;
/// While the receiver ran behind, the machine was short of processing at this CPU, %: the
/// machine's over all its cores, or the engine's over the cores its decoding can use.
pub const SATURATED_PCT: f64 = 85.0;
/// A sender with nothing queued for this % of its time was short of data.
pub const QUEUE_EMPTY_PCT: f64 = 25.0;
/// Failed frames, %, that count as pushing the level down.
pub const PUSH_PCT: f64 = 15.0;
/// Frames heard with their start or end carrying no signal: at least this many, and at least
/// one in `EDGE_SHARE` of the frames measured, name the sender's PTT timing.
pub const EDGE_N: u32 = 3;
pub const EDGE_SHARE: u32 = 4;
/// The measured time without signal counts whole symbols: up to one more (an FM symbol) is
/// partly lost too, s.
pub const EDGE_SYM: f64 = verityrf_fm::rx::SYMLEN as f64 / verityrf_fm::rx::FS6;

/// HF: a direction's signal at least this far off frequency at its receiver (median over at
/// least `OFFSET_N` bursts) asks for a retune, Hz.
pub const RETUNE_HZ: f64 = 40.0;
pub const OFFSET_N: u32 = 3;

fn fm_bw(bw: &str) -> verityrf_fm::level::Bandwidth {
    verityrf_fm::level::Bandwidth::parse(bw).unwrap_or(verityrf_fm::level::Bandwidth::Narrow)
}

fn hf_hz(bw: &str) -> u32 {
    bw.trim_end_matches(" Hz").parse().unwrap_or(2300)
}

/// The data levels of the mode, lowest first.
pub fn chain(fm: bool, bw: &str) -> Vec<u32> {
    if fm {
        (1..=fm_bw(bw).levels() as u32).collect()
    } else {
        let hz = hf_hz(bw);
        (1..=17).filter(|&l| bps(hz, l) > 0).collect()
    }
}

/// The mode's top data level.
pub fn mode_top(fm: bool, bw: &str) -> u32 {
    chain(fm, bw).last().copied().unwrap_or(1)
}

/// A level's net rate, bps.
pub fn level_bps(fm: bool, bw: &str, l: u32) -> f64 {
    if fm {
        let b = fm_bw(bw);
        if l == 0 || l as usize > b.levels() {
            return 0.0;
        }
        b.params(verityrf_fm::level::Record::data(l as usize)).net_bps().round()
    } else {
        bps(hf_hz(bw), l) as f64
    }
}

fn dec1(x: f32) -> f64 {
    (x as f64 * 10.0).round() / 10.0
}

/// The S/N level `l` needs: its threshold (FM: plus the wide carriers' penalty) and the margin
/// the level choice asks, dB.
pub fn need_db(fm: bool, bw: &str, l: u32) -> f64 {
    if fm {
        let b = fm_bw(bw);
        let p = b.params(verityrf_fm::level::Record::data((l as usize).clamp(1, b.levels())));
        dec1(p.snr_thr_db) + dec1(p.wide_penalty_db) + FM_MARGIN
    } else {
        verityrf_modem::levels::level(hf_hz(bw), l as i32).map_or(f64::INFINITY, |r| (r.thr() * 10.0).round() / 10.0 + HF_MARGIN)
    }
}

/// The highest level whose need the S/N meets (at least 1).
pub fn supported(fm: bool, bw: &str, snr: f64) -> u32 {
    let mut best = 1;
    for l in chain(fm, bw) {
        if need_db(fm, bw, l) <= snr {
            best = l;
        } else {
            break;
        }
    }
    best
}

/// HF: a frame's S/N reading brought onto the channel's S/N scale (dB in 3 kHz, the scale the
/// level thresholds are met on), and whether that is a lower bound (the reading at its level's
/// ceiling: FSK levels stop at 2.1 dB (7.7 at 128 samples per symbol), PSK at 19-31 dB, OFDM
/// and QAM at 28-38 dB, whatever the channel). The `SN` lines and the level adaptation keep the
/// reading itself.
///
/// Each level's curve ([`HF_CAL`]) is the median reading of its good frames at each channel
/// S/N (white noise); a reading maps back through it, below the curve's first point at the
/// same offset as there.
pub fn channel_snr(bw: u32, level: u32, r: f64) -> (f64, bool) {
    let Some(curve) = hf_curve(bw, level) else { return (r, false) };
    // the curve made non-decreasing; its ceiling is its clean reading
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(curve.len());
    for &(c, v) in curve {
        let v = pts.last().map_or(v, |p: &(f64, f64)| p.1.max(v));
        pts.push((c, v));
    }
    // the ceiling: the clean reading, or the curve's highest where that is lower
    let top = curve.last().map_or(r, |p| p.1).min(pts.last().map_or(r, |p| p.1));
    let sat = top - CEILING_DB;
    if r >= sat {
        return (at_reading(&pts, sat), true);
    }
    (at_reading(&pts, r), false)
}

/// Within this much of its level's clean reading a reading is at the ceiling, dB.
pub const CEILING_DB: f64 = 1.0;

/// The channel S/N at which the non-decreasing curve `pts` (channel, reading) first reads `r`.
fn at_reading(pts: &[(f64, f64)], r: f64) -> f64 {
    let (c0, r0) = pts[0];
    if r <= r0 {
        return c0 + (r - r0);
    }
    for w in pts.windows(2) {
        let ((ca, ra), (cb, rb)) = (w[0], w[1]);
        if r <= rb {
            return if rb > ra { ca + (cb - ca) * (r - ra) / (rb - ra) } else { ca };
        }
    }
    pts[pts.len() - 1].0
}

fn hf_curve(bw: u32, level: u32) -> Option<&'static [(f64, f64)]> {
    HF_CAL.iter().find(|e| e.0 == bw && e.1 == level).map(|e| e.2)
}

/// Each HF level's reading on white noise: (mode, level, [(channel S/N in 3 kHz, median
/// reading of the good frames)]), the clean channel at 50 dB (7 frames a point).
pub const HF_CAL: &[(u32, u32, &[(f64, f64)])] = &[
    (500, 1, &[(-10.0, -15.0), (-7.5, -12.6), (-5.0, -10.2), (-2.5, -7.9), (0.0, -5.5), (2.5, -2.7), (5.0, -0.6), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (500, 2, &[(-10.0, -14.7), (-7.5, -12.6), (-5.0, -9.6), (-2.5, -7.8), (0.0, -5.3), (2.5, -2.4), (5.0, -0.2), (7.5, 1.9), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (500, 3, &[(-10.0, -15.0), (-7.5, -12.8), (-5.0, -10.5), (-2.5, -7.9), (0.0, -5.3), (2.5, -2.8), (5.0, -0.2), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (500, 4, &[(-10.0, -14.8), (-7.5, -12.3), (-5.0, -9.5), (-2.5, -7.0), (0.0, -3.8), (2.5, -1.6), (5.0, -0.6), (7.5, 2.9), (10.0, 4.2), (12.5, 6.5), (15.0, 9.6), (17.5, 11.0), (20.0, 13.9), (22.5, 15.0), (25.0, 16.6), (27.5, 18.8), (30.0, 19.3), (32.5, 19.4), (35.0, 18.8), (37.5, 20.5), (40.0, 19.9), (50.0, 20.4)]), // psk
    (500, 5, &[(-5.0, -9.2), (-2.5, -7.4), (0.0, -3.1), (2.5, -2.4), (5.0, -0.6), (7.5, 1.7), (10.0, 4.2), (12.5, 8.2), (15.0, 9.5), (17.5, 11.7), (20.0, 14.7), (22.5, 15.2), (25.0, 16.9), (27.5, 17.9), (30.0, 19.5), (32.5, 20.0), (35.0, 20.4), (37.5, 19.6), (40.0, 20.8), (50.0, 20.9)]), // psk
    (500, 6, &[(-5.0, -7.6), (-2.5, -3.4), (0.0, -2.3), (2.5, 1.5), (5.0, 4.0), (7.5, 4.1), (10.0, 8.2), (12.5, 9.4), (15.0, 11.2), (17.5, 15.5), (20.0, 16.4), (22.5, 18.1), (25.0, 18.7), (27.5, 19.9), (30.0, 20.4), (32.5, 21.9), (35.0, 21.5), (37.5, 22.5), (40.0, 23.1), (50.0, 23.3)]), // psk
    (500, 7, &[(-2.5, -3.0), (0.0, -0.2), (2.5, 1.3), (5.0, 4.3), (7.5, 7.2), (10.0, 9.0), (12.5, 12.6), (15.0, 15.3), (17.5, 15.7), (20.0, 18.9), (22.5, 21.4), (25.0, 23.3), (27.5, 25.0), (30.0, 25.9), (32.5, 27.8), (35.0, 28.6), (37.5, 29.3), (40.0, 29.4), (50.0, 29.9)]), // ofdm
    (500, 8, &[(0.0, -0.5), (2.5, 1.0), (5.0, 4.2), (7.5, 8.7), (10.0, 9.5), (12.5, 11.7), (15.0, 13.2), (17.5, 17.5), (20.0, 19.2), (22.5, 22.3), (25.0, 23.2), (27.5, 25.3), (30.0, 26.8), (32.5, 27.8), (35.0, 28.4), (37.5, 29.2), (40.0, 29.4), (50.0, 29.9)]), // ofdm
    (500, 9, &[(2.5, 2.0), (5.0, 4.7), (7.5, 7.0), (10.0, 9.9), (12.5, 12.0), (15.0, 15.0), (17.5, 17.0), (20.0, 19.5), (22.5, 20.6), (25.0, 23.6), (27.5, 25.1), (30.0, 26.9), (32.5, 27.8), (35.0, 28.6), (37.5, 29.1), (40.0, 29.5), (50.0, 29.9)]), // ofdm
    (500, 10, &[(2.5, 2.9), (5.0, 5.4), (7.5, 7.6), (10.0, 9.9), (12.5, 11.5), (15.0, 14.0), (17.5, 17.5), (20.0, 19.6), (22.5, 21.1), (25.0, 23.5), (27.5, 25.3), (30.0, 26.9), (32.5, 27.8), (35.0, 28.4), (37.5, 29.0), (40.0, 29.4), (50.0, 29.8)]), // ofdm
    (500, 11, &[(5.0, 4.7), (7.5, 7.0), (10.0, 9.6), (12.5, 11.7), (15.0, 15.4), (17.5, 16.9), (20.0, 19.1), (22.5, 21.6), (25.0, 23.3), (27.5, 25.1), (30.0, 26.4), (32.5, 27.7), (35.0, 28.6), (37.5, 29.0), (40.0, 29.2), (50.0, 29.8)]), // ofdm
    (500, 12, &[(5.0, 6.3), (7.5, 8.0), (10.0, 12.0), (12.5, 13.3), (15.0, 16.2), (17.5, 18.4), (20.0, 21.2), (22.5, 22.4), (25.0, 25.2), (27.5, 25.8), (30.0, 26.5), (32.5, 27.1), (35.0, 27.6), (37.5, 27.9), (40.0, 28.0), (50.0, 28.2)]), // qam
    (500, 13, &[(7.5, 10.3), (10.0, 11.9), (12.5, 14.0), (15.0, 14.7), (17.5, 18.9), (20.0, 20.9), (22.5, 23.7), (25.0, 24.3), (27.5, 26.7), (30.0, 27.3), (32.5, 28.2), (35.0, 28.7), (37.5, 28.9), (40.0, 29.1), (50.0, 29.4)]), // qam
    (2300, 1, &[(-10.0, -15.3), (-7.5, -12.7), (-5.0, -10.6), (-2.5, -7.9), (0.0, -5.5), (2.5, -2.5), (5.0, -0.4), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2300, 2, &[(-10.0, -14.3), (-7.5, -12.2), (-5.0, -10.1), (-2.5, -8.1), (0.0, -5.4), (2.5, -2.7), (5.0, -0.7), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2300, 3, &[(-10.0, -14.9), (-7.5, -12.8), (-5.0, -11.0), (-2.5, -8.0), (0.0, -5.5), (2.5, -2.9), (5.0, -0.4), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2300, 4, &[(-7.5, -13.1), (-5.0, -10.1), (-2.5, -7.9), (0.0, -5.3), (2.5, -2.8), (5.0, -0.2), (7.5, 1.9), (10.0, 4.5), (12.5, 7.0), (15.0, 7.7), (17.5, 7.7), (20.0, 7.7), (22.5, 7.7), (25.0, 7.7), (27.5, 7.7), (30.0, 7.7), (32.5, 7.7), (35.0, 7.7), (37.5, 7.7), (40.0, 7.7), (50.0, 7.7)]), // fsk
    (2300, 5, &[(-5.0, -7.0), (-2.5, -7.4), (0.0, -4.2), (2.5, -0.0), (5.0, 2.4), (7.5, 5.7), (10.0, 7.9), (12.5, 9.2), (15.0, 11.9), (17.5, 15.0), (20.0, 16.7), (22.5, 18.2), (25.0, 20.1), (27.5, 21.9), (30.0, 22.3), (32.5, 23.1), (35.0, 23.9), (37.5, 24.4), (40.0, 24.5), (50.0, 24.9)]), // psk
    (2300, 6, &[(-2.5, -4.2), (0.0, -1.3), (2.5, 0.8), (5.0, 3.4), (7.5, 5.3), (10.0, 9.1), (12.5, 10.6), (15.0, 13.5), (17.5, 15.8), (20.0, 18.6), (22.5, 20.4), (25.0, 20.6), (27.5, 23.6), (30.0, 24.4), (32.5, 25.2), (35.0, 25.5), (37.5, 26.4), (40.0, 26.8), (50.0, 27.1)]), // psk
    (2300, 7, &[(-2.5, -3.0), (0.0, 0.6), (2.5, 2.1), (5.0, 3.8), (7.5, 7.8), (10.0, 9.1), (12.5, 13.1), (15.0, 13.9), (17.5, 15.9), (20.0, 18.0), (22.5, 18.1), (25.0, 19.1), (27.5, 19.5), (30.0, 20.2), (32.5, 19.9), (35.0, 19.6), (37.5, 19.4), (40.0, 19.3), (50.0, 18.9)]), // psk
    (2300, 8, &[(0.0, -0.6), (2.5, 2.1), (5.0, 4.7), (7.5, 7.7), (10.0, 9.7), (12.5, 12.9), (15.0, 14.4), (17.5, 16.9), (20.0, 19.6), (22.5, 20.6), (25.0, 21.3), (27.5, 23.2), (30.0, 24.7), (32.5, 25.5), (35.0, 25.8), (37.5, 25.5), (40.0, 25.8), (50.0, 25.9)]), // psk
    (2300, 9, &[(0.0, -0.2), (2.5, 2.9), (5.0, 5.4), (7.5, 8.0), (10.0, 10.3), (12.5, 12.7), (15.0, 15.2), (17.5, 18.6), (20.0, 20.2), (22.5, 23.3), (25.0, 23.6), (27.5, 26.5), (30.0, 26.2), (32.5, 27.9), (35.0, 28.5), (37.5, 29.5), (40.0, 29.7), (50.0, 27.8)]), // psk
    (2300, 10, &[(5.0, 5.4), (7.5, 8.9), (10.0, 10.9), (12.5, 13.4), (15.0, 15.3), (17.5, 17.4), (20.0, 21.6), (22.5, 23.8), (25.0, 24.9), (27.5, 28.0), (30.0, 29.7), (32.5, 31.4), (35.0, 33.5), (37.5, 35.3), (40.0, 35.8), (50.0, 37.4)]), // ofdm
    (2300, 11, &[(7.5, 7.9), (10.0, 11.2), (12.5, 12.2), (15.0, 15.7), (17.5, 18.5), (20.0, 20.9), (22.5, 22.7), (25.0, 26.3), (27.5, 27.3), (30.0, 29.2), (32.5, 31.7), (35.0, 33.6), (37.5, 35.0), (40.0, 35.5), (50.0, 37.5)]), // ofdm
    (2300, 12, &[(7.5, 8.4), (10.0, 10.0), (12.5, 12.6), (15.0, 14.8), (17.5, 17.8), (20.0, 21.4), (22.5, 23.7), (25.0, 25.4), (27.5, 27.5), (30.0, 30.3), (32.5, 32.0), (35.0, 33.7), (37.5, 34.3), (40.0, 36.0), (50.0, 37.4)]), // ofdm
    (2300, 13, &[(10.0, 11.4), (12.5, 13.2), (15.0, 14.5), (17.5, 16.8), (20.0, 20.1), (22.5, 22.1), (25.0, 25.1), (27.5, 27.6), (30.0, 29.5), (32.5, 32.5), (35.0, 33.1), (37.5, 34.7), (40.0, 35.7), (50.0, 37.4)]), // ofdm
    (2300, 14, &[(12.5, 10.8), (15.0, 14.4), (17.5, 16.7), (20.0, 17.5), (22.5, 22.1), (25.0, 24.6), (27.5, 26.6), (30.0, 28.4), (32.5, 29.5), (35.0, 31.4), (37.5, 33.1), (40.0, 33.8), (50.0, 35.7)]), // ofdm
    (2300, 15, &[(12.5, 13.9), (15.0, 18.2), (17.5, 19.1), (20.0, 22.6), (22.5, 23.7), (25.0, 26.5), (27.5, 29.2), (30.0, 31.1), (32.5, 31.8), (35.0, 33.3), (37.5, 34.9), (40.0, 34.8), (50.0, 35.7)]), // qam
    (2300, 16, &[(15.0, 17.9), (17.5, 21.2), (20.0, 23.0), (22.5, 24.5), (25.0, 27.0), (27.5, 29.8), (30.0, 31.3), (32.5, 33.0), (35.0, 34.9), (37.5, 35.2), (40.0, 36.1), (50.0, 36.9)]), // qam
    (2750, 1, &[(-10.0, -15.5), (-7.5, -12.8), (-5.0, -10.5), (-2.5, -8.3), (0.0, -5.2), (2.5, -2.6), (5.0, -0.4), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2750, 2, &[(-10.0, -15.2), (-7.5, -13.1), (-5.0, -9.8), (-2.5, -7.8), (0.0, -5.2), (2.5, -2.8), (5.0, -0.4), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2750, 3, &[(-10.0, -15.2), (-7.5, -12.8), (-5.0, -10.4), (-2.5, -8.1), (0.0, -5.6), (2.5, -3.0), (5.0, -0.6), (7.5, 2.1), (10.0, 2.1), (12.5, 2.1), (15.0, 2.1), (17.5, 2.1), (20.0, 2.1), (22.5, 2.1), (25.0, 2.1), (27.5, 2.1), (30.0, 2.1), (32.5, 2.1), (35.0, 2.1), (37.5, 2.1), (40.0, 2.1), (50.0, 2.1)]), // fsk
    (2750, 4, &[(-7.5, -12.6), (-5.0, -10.1), (-2.5, -7.6), (0.0, -5.2), (2.5, -3.4), (5.0, -0.5), (7.5, 1.9), (10.0, 4.7), (12.5, 7.0), (15.0, 7.7), (17.5, 7.7), (20.0, 7.7), (22.5, 7.7), (25.0, 7.7), (27.5, 7.7), (30.0, 7.7), (32.5, 7.7), (35.0, 7.7), (37.5, 7.7), (40.0, 7.7), (50.0, 7.7)]), // fsk
    (2750, 5, &[(-5.0, -8.4), (-2.5, -5.7), (0.0, -2.6), (2.5, -1.1), (5.0, 1.3), (7.5, 4.6), (10.0, 7.1), (12.5, 9.6), (15.0, 11.7), (17.5, 14.4), (20.0, 15.5), (22.5, 18.4), (25.0, 19.1), (27.5, 20.6), (30.0, 22.3), (32.5, 23.1), (35.0, 23.2), (37.5, 24.1), (40.0, 24.6), (50.0, 24.8)]), // psk
    (2750, 6, &[(-2.5, -3.5), (0.0, -2.8), (2.5, 0.3), (5.0, 2.5), (7.5, 6.7), (10.0, 6.9), (12.5, 11.3), (15.0, 13.4), (17.5, 14.9), (20.0, 17.4), (22.5, 19.5), (25.0, 21.8), (27.5, 23.6), (30.0, 24.2), (32.5, 25.4), (35.0, 26.0), (37.5, 26.2), (40.0, 26.6), (50.0, 27.0)]), // psk
    (2750, 7, &[(-2.5, -3.6), (0.0, -0.3), (2.5, 1.8), (5.0, 5.3), (7.5, 8.6), (10.0, 9.7), (12.5, 11.8), (15.0, 13.8), (17.5, 17.6), (20.0, 19.3), (22.5, 22.2), (25.0, 22.3), (27.5, 25.1), (30.0, 26.5), (32.5, 27.5), (35.0, 28.4), (37.5, 28.5), (40.0, 29.1), (50.0, 29.6)]), // psk
    (2750, 8, &[(0.0, -0.3), (2.5, 1.7), (5.0, 5.0), (7.5, 8.8), (10.0, 10.1), (12.5, 11.7), (15.0, 15.5), (17.5, 16.5), (20.0, 19.7), (22.5, 21.2), (25.0, 22.6), (27.5, 25.4), (30.0, 27.0), (32.5, 28.4), (35.0, 29.5), (37.5, 29.9), (40.0, 30.3), (50.0, 31.0)]), // psk
    (2750, 9, &[(0.0, -0.4), (2.5, 3.0), (5.0, 4.2), (7.5, 6.9), (10.0, 10.8), (12.5, 12.3), (15.0, 14.7), (17.5, 16.3), (20.0, 19.8), (22.5, 20.0), (25.0, 21.4), (27.5, 22.6), (30.0, 23.4), (32.5, 23.5), (35.0, 23.1), (37.5, 24.0), (40.0, 23.8), (50.0, 23.7)]), // psk
    (2750, 10, &[(2.5, 2.2), (5.0, 4.3), (7.5, 8.2), (10.0, 9.1), (12.5, 12.8), (15.0, 14.6), (17.5, 17.6), (20.0, 18.8), (22.5, 19.7), (25.0, 22.2), (27.5, 21.3), (30.0, 21.7), (32.5, 21.9), (35.0, 21.4), (37.5, 21.5), (40.0, 21.7), (50.0, 21.9)]), // psk
    (2750, 11, &[(5.0, 6.3), (7.5, 8.9), (10.0, 9.8), (12.5, 13.6), (15.0, 15.9), (17.5, 18.2), (20.0, 20.0), (22.5, 23.3), (25.0, 25.2), (27.5, 27.2), (30.0, 30.0), (32.5, 31.4), (35.0, 33.4), (37.5, 34.7), (40.0, 35.6), (50.0, 38.0)]), // ofdm
    (2750, 12, &[(7.5, 7.8), (10.0, 10.5), (12.5, 13.3), (15.0, 15.4), (17.5, 19.3), (20.0, 20.3), (22.5, 21.9), (25.0, 25.8), (27.5, 26.8), (30.0, 30.1), (32.5, 30.9), (35.0, 33.1), (37.5, 34.3), (40.0, 35.7), (50.0, 37.8)]), // ofdm
    (2750, 13, &[(10.0, 9.5), (12.5, 13.4), (15.0, 14.9), (17.5, 18.8), (20.0, 20.9), (22.5, 23.6), (25.0, 26.3), (27.5, 28.4), (30.0, 30.1), (32.5, 31.5), (35.0, 34.0), (37.5, 35.5), (40.0, 36.2), (50.0, 38.1)]), // ofdm
    (2750, 14, &[(10.0, 11.8), (12.5, 12.1), (15.0, 16.0), (17.5, 19.0), (20.0, 21.4), (22.5, 22.8), (25.0, 26.1), (27.5, 27.7), (30.0, 29.7), (32.5, 31.1), (35.0, 33.5), (37.5, 34.9), (40.0, 36.2), (50.0, 38.3)]), // ofdm
    (2750, 15, &[(12.5, 11.4), (15.0, 14.0), (17.5, 15.7), (20.0, 18.8), (22.5, 21.3), (25.0, 23.2), (27.5, 26.0), (30.0, 27.8), (32.5, 30.2), (35.0, 31.7), (37.5, 33.1), (40.0, 34.4), (50.0, 36.5)]), // ofdm
    (2750, 16, &[(12.5, 14.8), (15.0, 17.3), (17.5, 20.0), (20.0, 22.2), (22.5, 25.0), (25.0, 26.9), (27.5, 29.9), (30.0, 31.1), (32.5, 33.1), (35.0, 33.7), (37.5, 35.0), (40.0, 35.3), (50.0, 36.5)]), // qam
    (2750, 17, &[(15.0, 17.8), (17.5, 19.8), (20.0, 23.1), (22.5, 26.1), (25.0, 28.0), (27.5, 28.9), (30.0, 31.3), (32.5, 33.2), (35.0, 34.8), (37.5, 35.4), (40.0, 36.5), (50.0, 37.7)]), // qam
];

/// The `SN` lines' smoothing undone: the reading of each good frame from the reported S/N
/// (the reported value is the mean of the previous reading and this one when this one is
/// higher, else this one).
#[derive(Clone, Debug, Default)]
pub struct Unsmooth {
    prev: Option<f64>,
}

impl Unsmooth {
    /// The reading behind the next reported S/N `v`.
    pub fn reading(&mut self, v: f64) -> f64 {
        let r = match self.prev {
            Some(p) if v > p => 2.0 * v - p,
            _ => v,
        };
        self.prev = Some(r);
        r
    }
}

/// One direction as the test saw it.
#[derive(Clone, Debug, Default)]
pub struct WayFacts {
    pub fm: bool,
    pub bw: String,
    pub t_start: f64,
    pub t_end: f64,
    /// When the sender stopped writing (what follows is the queue draining; None: not known).
    pub t_cut: Option<f64>,
    /// Time at each level, s.
    pub levels: Vec<(u32, f64)>,
    /// Level changes: (t, from, to).
    pub changes: Vec<(f64, u32, u32)>,
    /// The level at the start (None: not known).
    pub first: Option<u32>,
    /// Times of failed (repeated) frames.
    pub fails: Vec<f64>,
    pub frames: u32,
    pub bad: u32,
    /// The receiver's S/N: (t, dB) on this station's clock (HF: on the channel's scale, `channel_snr`).
    pub snr: Vec<(f64, f64)>,
    /// (min, median, max, n) when only the summary is known.
    pub sn: Option<(f64, f64, f64, u32)>,
    pub avg_bps: f64,
    pub queue_empty_pct: Option<f64>,
    /// The calling station's call is not registered.
    pub unregistered: bool,
}

/// What limited a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Top,
    Unregistered,
    Data,
    Failures,
    Climbing,
    Snr,
    /// FM: frames were lost and the receiving side's rule after a loss held the level.
    Losses,
    Choice,
    Unknown,
}

impl Limit {
    pub fn code(self) -> &'static str {
        match self {
            Limit::Top => "top",
            Limit::Unregistered => "unregistered",
            Limit::Data => "data",
            Limit::Failures => "failures",
            Limit::Climbing => "climbing",
            Limit::Snr => "snr",
            Limit::Losses => "losses",
            Limit::Choice => "choice",
            Limit::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct WayInsight {
    pub top: u32,
    pub top_bps: f64,
    /// The highest level this link could use (the top, or an unregistered call's cap).
    pub possible: u32,
    pub sn: Option<(f64, f64, f64, u32)>,
    pub supported: Option<u32>,
    pub reached: Option<u32>,
    pub last: Option<u32>,
    pub limit: Limit,
    pub why: String,
    pub tw_level: Option<f64>,
    pub at_supported_pct: Option<f64>,
    pub of_supported_pct: Option<f64>,
    pub of_top_pct: Option<f64>,
    /// (t, from, to, reason)
    pub changes: Vec<(f64, u32, u32, Option<String>)>,
}

/// The S/N sample at or before `t` (else the first after).
fn snr_at(s: &[(f64, f64)], t: f64) -> Option<f64> {
    s.iter().rev().find(|p| p.0 <= t).or(s.first()).map(|p| p.1)
}

/// Time at each level over `[t_start, t1)` from the first level and the changes.
fn level_times(f: &WayFacts, t1: f64) -> Option<Vec<(u32, f64)>> {
    let mut l = f.first?;
    let mut at = f.t_start;
    let mut m: std::collections::BTreeMap<u32, f64> = Default::default();
    for &(t, _, to) in f.changes.iter().filter(|c| c.0 < t1) {
        *m.entry(l).or_default() += (t - at).max(0.0);
        l = to;
        at = t;
    }
    *m.entry(l).or_default() += (t1 - at).max(0.0);
    Some(m.into_iter().collect())
}

pub fn way(f: &WayFacts) -> WayInsight {
    let (fm, bw) = (f.fm, f.bw.as_str());
    // the sending time only: the queue draining after it lowers the level by design
    let cut = f.t_cut.filter(|&c| c > f.t_start && c < f.t_end);
    let trimmed;
    let f = if let Some(c) = cut {
        let mut g = f.clone();
        g.levels = level_times(f, c).unwrap_or_else(|| f.levels.clone());
        g.changes.retain(|x| x.0 < c);
        g.fails.retain(|&x| x < c);
        g.t_end = c;
        trimmed = g;
        &trimmed
    } else {
        f
    };
    let top = mode_top(fm, bw);
    let possible = if f.unregistered { top.min(if fm { UNREGISTERED_TOP.0 } else { UNREGISTERED_TOP.1 }) } else { top };
    let sn = if f.snr.is_empty() {
        f.sn
    } else {
        RxStats::sn_summary(&f.snr.iter().map(|p| p.1).collect::<Vec<_>>())
    };
    let supported = sn.map(|s| supported(fm, bw, s.1).min(possible));
    let used: Vec<&(u32, f64)> = f.levels.iter().filter(|p| p.1 >= 0.05).collect();
    let total: f64 = used.iter().map(|p| p.1).sum();
    let reached = f.levels.iter().filter(|p| p.1 > 0.0).map(|p| p.0).max().or(f.changes.iter().map(|c| c.2).max()).or(f.first);
    let last = f.changes.last().map(|c| c.2).or(f.first);
    let tw_level = (total > 0.0).then(|| used.iter().map(|p| p.0 as f64 * p.1).sum::<f64>() / total);
    let at_supported_pct = match (supported, total > 0.0) {
        (Some(s), true) => Some(used.iter().filter(|p| p.0 >= s).map(|p| p.1).sum::<f64>() * 100.0 / total),
        _ => None,
    };
    let top_bps = level_bps(fm, bw, top);
    let of_supported_pct = supported.map(|s| level_bps(fm, bw, s)).filter(|&b| b > 0.0).map(|b| f.avg_bps * 100.0 / b);
    let of_top_pct = (top_bps > 0.0).then(|| f.avg_bps * 100.0 / top_bps);
    let changes = f.changes.iter().map(|&(t, a, b)| {
        let s = snr_at(&f.snr, t);
        let why = if b < a {
            if f.fails.iter().any(|&x| x <= t && t - x <= 8.0) {
                Some("after a failed frame".to_string())
            } else {
                s.filter(|&v| v < need_db(fm, bw, a))
                    .map(|v| format!("S/N {v:.1} dB is under L{a}'s {:.1} dB", need_db(fm, bw, a)))
            }
        } else {
            s.filter(|&v| v >= need_db(fm, bw, b)).map(|v| format!("S/N {v:.1} dB clears L{b}'s {:.1} dB", need_db(fm, bw, b)))
        };
        (t, a, b, why)
    }).collect::<Vec<_>>();
    let dur = (f.t_end - f.t_start).max(0.0);
    let bad_pct = if f.frames > 0 { f.bad as f64 * 100.0 / f.frames as f64 } else { 0.0 };
    let downs_after_fail = changes.iter().filter(|c| c.2 < c.1 && c.3.as_deref() == Some("after a failed frame")).count();
    let last_up = f.changes.iter().rev().find(|c| c.2 > c.1).map(|c| c.0);
    let down_after_up = last_up.is_some_and(|u| f.changes.iter().any(|c| c.0 > u && c.2 < c.1));
    let ceiling = supported.unwrap_or(possible);
    let (limit, why) = match (reached, last) {
        (None, _) | (_, None) => (Limit::Unknown, "no level reports".to_string()),
        (Some(r), Some(l)) => {
            if r >= top {
                (Limit::Top, format!("reached the mode's top level, L{top}"))
            } else if r >= possible {
                (Limit::Unregistered, format!("an unregistered call's link is held to L{possible}"))
            } else if f.queue_empty_pct.is_some_and(|q| q >= QUEUE_EMPTY_PCT) {
                (Limit::Data, format!("not enough data queued: the sender had nothing queued for {:.0} % of its time",
                                      f.queue_empty_pct.unwrap_or(0.0)))
            } else if f.bad >= 2 && bad_pct >= PUSH_PCT && (downs_after_fail > 0 || l < r) {
                (Limit::Failures, format!("repeats pushed it down: {} of {} frames failed ({bad_pct:.0} %), L{r} reached, L{l} at the end",
                                          f.bad, f.frames))
            } else if last_up.is_some_and(|u| f.t_end - u <= (0.3 * dur).max(10.0)) && !down_after_up && l == r && r < ceiling {
                (Limit::Climbing, format!("the test ended while the level was still climbing (L{l} from +{:.0} s of {:.0} s)",
                                          last_up.unwrap_or(0.0) - f.t_start, dur))
            } else if let (Some(s), Some(sv)) = (supported, sn) {
                if r >= s {
                    let next = (s + 1).min(top);
                    (Limit::Snr, format!("S/N too low for the next level: L{next} needs {:.1} dB, the median S/N was {:.1} dB",
                                         need_db(fm, bw, next), sv.1))
                } else if fm && f.bad > 0 {
                    (Limit::Losses, format!("below what the S/N supports (L{r} of L{s}) after {} lost: once a frame is lost the receiving station climbs one level at a time, and not at all until it has 12 good frames for each lost one at the highest level it has heard",
                                            plural(f.bad, "frame", "frames")))
                } else {
                    (Limit::Choice, format!("below what the S/N supports (L{r} of L{s}): the level choice held it back"))
                }
            } else {
                (Limit::Unknown, "no S/N reports for this direction".to_string())
            }
        }
    };
    WayInsight { top, top_bps, possible, sn, supported, reached, last, limit, why, tw_level, at_supported_pct,
                 of_supported_pct, of_top_pct, changes }
}

impl WayInsight {
    pub fn json(&self, fm: bool, bw: &str) -> Value {
        let r1 = |v: f64| (v * 10.0).round() / 10.0;
        json!({
            "mode_top_level": self.top, "mode_top_bps": self.top_bps, "possible_level": self.possible,
            "snr": self.sn.map(|s| json!({"min": r1(s.0), "med": r1(s.1), "max": r1(s.2), "n": s.3})),
            "snr_level": self.supported, "snr_level_bps": self.supported.map(|s| level_bps(fm, bw, s)),
            "next_need_db": self.supported.filter(|&s| s < self.top).map(|s| need_db(fm, bw, s + 1)),
            "reached_level": self.reached, "final_level": self.last,
            "limit": {"code": self.limit.code(), "text": self.why},
            "tw_level": self.tw_level.map(|v| (v * 100.0).round() / 100.0),
            "at_snr_level_pct": self.at_supported_pct.map(r1),
            "of_snr_pct": self.of_supported_pct.map(r1),
            "of_top_pct": self.of_top_pct.map(r1),
            "changes": self.changes.iter().map(|(t, a, b, w)| json!({"t": t, "from": a, "to": b, "why": w})).collect::<Vec<_>>(),
        })
    }
}

// ---- suggestions -------------------------------------------------------------------------------

/// Who a suggestion is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    This,
    Other,
    /// The path between the stations.
    Link,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub id: &'static str,
    /// `station`: the radio, audio or machine; `test`: the test or the modem.
    pub kind: &'static str,
    pub who: Who,
    pub text: String,
    pub evidence: String,
}

impl Suggestion {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "kind": self.kind,
               "who": match self.who { Who::This => "this", Who::Other => "other", Who::Link => "link" },
               "text": self.text, "evidence": self.evidence})
    }
}

/// One direction for the suggestions: who sent it, what its receiver measured, how it went.
pub struct WayView<'a> {
    /// This station sent it.
    pub ours: bool,
    pub rx: Option<&'a RxStats>,
    pub insight: &'a WayInsight,
    pub label: &'a str,
    /// (transmissions answered, not with a whole ACK) when the sender counted them, else
    /// (frames heard, failed).
    pub answered: (u32, u32),
}

fn whom(w: Who, this: &str, other: &str) -> String {
    match w {
        Who::This => this.to_string(),
        Who::Other => other.to_string(),
        Who::Link => "the link".into(),
    }
}

/// The other station's reply after a transmission ends, s (FM: the FM turnaround, ~0.09 s; HF: the
/// turnaround).
pub fn reply_gap(fm: bool) -> f64 {
    if fm { 0.09 } else { 0.115 }
}

/// A receiver silent (or thumping) this long after the end of its station's audio loses the
/// start of the reply, s.
pub fn deaf_limit(fm: bool) -> f64 {
    if fm { DEAF_FM_S } else { DEAF_HF_S }
}

/// HF: the other station's turnaround suggested for a slow receiver: its silence plus this,
/// rounded up to 0.05 s, s ...
pub const TURNAROUND_MARGIN_S: f64 = 0.05;
/// ... if no more than this (an answer that late still starts inside the caller's reply window
/// after a connect request, 0.58 s, with the radios' own delays), s.
pub const TURNAROUND_MAX_S: f64 = 0.4;

/// The receive level under which the signal is far too low, RMS dBFS (HF: the burst gate's
/// 0.02 RMS is -34 dBFS).
pub fn low_db(fm: bool) -> f64 {
    if fm { LOW_FM_DB } else { LOW_HF_DB }
}

/// `v` rounded up to a multiple of `step`.
fn round_up(v: f64, step: f64) -> f64 {
    (v / step - 1e-9).ceil() * step
}

fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The station's receiver silent after its transmissions (`deaf_limit` or more over
/// `DEAF_N` transmissions).
fn slow(fm: bool, o: Option<&Own>) -> Option<(f64, usize)> {
    o?.deaf.filter(|d| d.1 >= DEAF_N && d.0 >= deaf_limit(fm))
}

/// The suggestions from both stations' figures (`fm`: the mode; `ours` / `theirs` each
/// station's own; `ways` the directions with their receivers' figures).
pub fn suggest(fm: bool, bw: &str, ours: Option<&Own>, theirs: Option<&Own>, ways: &[WayView]) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    let mut push = |s: Suggestion| match out.iter_mut().find(|o| o.id == s.id && o.who == s.who) {
        Some(o) => {
            if !o.evidence.contains(&s.evidence) {
                o.evidence = format!("{}; {}", o.evidence, s.evidence);
            }
        }
        None => out.push(s),
    };
    let name = |w: Who| whom(w, "this station", "the other station");
    let own_of = |w: Who| if w == Who::This { ours } else { theirs };
    // per station
    for (who, own) in [(Who::This, ours), (Who::Other, theirs)] {
        let Some(o) = own else { continue };
        if let Some((d, n)) = slow(fm, own) {
            let vox = o.hw_ptt == Some(false);
            // HF: the other station's answers can wait for it (within the protocol's reply windows)
            let wait = (!fm).then(|| round_up(d + TURNAROUND_MARGIN_S, 0.05)).filter(|&t| t <= TURNAROUND_MAX_S);
            push(Suggestion { id: "slow_switch", kind: "station", who,
                text: format!("Make {}'s radio return to receive sooner: its receive audio is silent or disturbed for {d:.2} s after the end of each of its transmissions, and the other station answers about {:.2} s after, so the start of each reply is lost. {}{}", name(who), reply_gap(fm),
                              if vox { "It has no hardware PTT: shorten the VOX delay (hang time), or key the radio by a PTT line" }
                              else { "Candidates: the radio's slow switch back to receive (a data port usually recovers faster than the speaker/microphone path), a PTT that releases later than the engine knows (set the PTT latency), or a long PTT tail" },
                              wait.map(|t| format!(". Or set {} turnaround (modem.turnaround) to {t:.2} s, so its answers start after this one is back on receive", whom(if who == Who::This { Who::Other } else { Who::This }, "this station's", "the other station's"))).unwrap_or_default()),
                evidence: format!("receive audio silent (digital zero or a low-frequency thump) until {d:.2} s after the end of its audio: median over {}", plural(n as u64, "transmission", "transmissions")) });
        }
        if o.gaps >= 1 {
            push(Suggestion { id: "dropouts", kind: "station", who,
                text: format!("{}'s sound card input drops out: check its USB connection (a direct port, not a hub), USB power saving and the machine's load", cap(&name(who))),
                evidence: format!("{} of digital silence with sound on both sides (longest {:.0} ms)", plural(o.gaps, "gap", "gaps"), o.gap_ms) });
        }
        if let Some(h) = o.health {
            if h.underruns > 0 || h.late > 0 || h.out_lost > 0 {
                push(Suggestion { id: "underruns", kind: "station", who,
                    text: format!("{}'s sound output can't keep up: close other programs, use a larger output buffer or another sound device", cap(&name(who))),
                    evidence: format!("{}, {}, {} during the test", plural(h.underruns, "underrun", "underruns"), plural(h.late, "late burst", "late bursts"),
                                      plural(h.out_lost, "output device loss", "output device losses")) });
            }
            if h.in_lost > 0 {
                push(Suggestion { id: "dropouts", kind: "station", who,
                    text: format!("{}'s sound card input was lost during the test: check its USB connection and power saving", cap(&name(who))),
                    evidence: plural(h.in_lost, "input device loss", "input device losses") });
            }
        }
        if let Some(l) = o.lag_s.filter(|&l| l >= LAG_S) {
            let cores = o.lag_cores.unwrap_or(1).max(1);
            let busy = o.lag_sys.is_some_and(|v| v >= SATURATED_PCT)
                || o.lag_cpu.is_some_and(|v| v >= SATURATED_PCT * cores as f64);
            let cpu = match (o.lag_cpu, o.lag_sys) {
                (None, None) => "its CPU at the time not measured".to_string(),
                (c, m) => format!("at the time the engine used {} of one core ({} for its decoding) and the machine {} of its CPU",
                                  c.map_or("?".into(), |v| format!("{v:.0} %")), plural(cores as u64, "core", "cores"),
                                  m.map_or("?".into(), |v| format!("{v:.0} %"))),
            };
            let text = if busy {
                format!("{}'s machine is short of processing for this mode: close other programs, or use a faster machine", cap(&name(who)))
            } else {
                format!("{}'s receiver fell behind its input while decoding, so its answers can go out late: this is the modem's own receive time, not the machine (its CPU was not saturated)",
                        cap(&name(who)))
            };
            push(Suggestion { id: "rx_lag", kind: "station", who, text,
                evidence: format!("its receiver ran up to {l:.1} s behind the input; {cpu}") });
        }
    }
    // per direction: the receiver's input and the sender's signal as it arrives
    // HF: the readings on the channel's scale where the receiver sent them
    let sn_med = |w: &WayView| w.rx.and_then(|r| if r.snc.is_empty() { r.sn.map(|s| s.1) } else {
        crate::linkmeter::median(&r.snc.iter().map(|p| p.1).collect::<Vec<_>>())
    }).or(w.insight.sn.map(|s| s.1));
    for (i, w) in ways.iter().enumerate() {
        let (tx, rxw) = if w.ours { (Who::This, Who::Other) } else { (Who::Other, Who::This) };
        let Some(r) = w.rx else { continue };
        let rx_own = own_of(rxw);
        // HF: the signal arrives off frequency (either radio can be retuned)
        if let Some((m, sp, n)) = r.offset.filter(|o| !fm && o.2 >= OFFSET_N && o.0.abs() >= RETUNE_HZ) {
            push(Suggestion { id: "retune", kind: "station", who: Who::Link,
                text: format!("Retune one radio by about {:.0} Hz: {}'s signal arrives {:.0} Hz {} at {}. The receiver follows up to about ±{:.0} Hz, so little is left for drift",
                              m.abs(), name(tx), m.abs(), if m > 0.0 { "high" } else { "low" }, name(rxw), crate::offset::TOLERANCE_HZ),
                evidence: format!("{}: frequency offset median {m:+.1} Hz, spread ±{sp:.1} Hz over {}", w.label, plural(n, "burst received", "bursts received")) });
        }
        // the receiver's own faults: silent after transmitting, dropouts, a lost input
        let mut fault = slow(fm, rx_own).is_some()
            || rx_own.is_some_and(|o| o.gaps >= 1 || o.health.is_some_and(|h| h.in_lost > 0));
        // samples at full scale, while the signal was on (or with no signal level to tell)
        let clipped = r.clip_pct.is_some_and(|c| c >= CLIP_PCT)
            && (r.level_db.is_none() || r.full_pct.is_some_and(|f| f >= FULL_PCT));
        // the signal itself near full scale (not only noise peaks)
        let loud = r.level_db.is_some_and(|l| l >= LOUD_DB);
        if clipped {
            if loud || r.level_db.is_none_or(|_| r.crest_db.is_some_and(|c| c < CREST_LOW_DB)) {
                fault = true;
            }
            let gain = rx_own.and_then(|o| o.gain_db).filter(|g| *g > 0.05);
            push(Suggestion { id: "rx_clip", kind: "station", who: rxw,
                text: format!("Turn down the receive audio into {}'s sound card (the radio's audio output or the interface's level){}: the input reaches full scale", name(rxw),
                              if gain.is_some() { ", and set its input gain to 0 dB" } else { "" }),
                evidence: format!("{:.2} % of input samples at full scale while receiving{}{}", r.clip_pct.unwrap_or(0.0),
                                  r.level_db.map(|l| format!("; the signal at {l:.0} dBFS RMS")).unwrap_or_default(),
                                  gain.map(|g| format!("; input gain {g:+.1} dB")).unwrap_or_default()) });
        }
        if let Some(l) = r.level_db.filter(|&l| !clipped && l < low_db(fm)) {
            fault = true;
            push(Suggestion { id: "rx_low", kind: "station", who: rxw,
                text: format!("Raise the receive audio into {}'s sound card (the radio's audio output or the interface's level; aim for about -20 dBFS)", name(rxw)),
                evidence: format!("the other station's signal arrives at {l:.0} dBFS RMS") });
        }
        if let Some(s) = r.silent_pct.filter(|&s| s >= SILENT_PCT) {
            push(Suggestion { id: "squelch", kind: "station", who: rxw,
                text: format!("Open {}'s squelch (or turn off a noise gate on its receive audio): between signals its receive audio is digital silence, so the start of each signal waits on the squelch opening", name(rxw)),
                evidence: format!("{s:.0} % of the time between signals was digital silence") });
        }
        let limited = fm && !clipped && r.level_db.is_some() && r.crest_db.is_some_and(|c| c < CREST_LOW_DB);
        if limited {
            fault = true;
            let drv = own_of(tx).and_then(|o| o.drive_db);
            push(Suggestion { id: "tx_limited", kind: "station", who: tx,
                text: format!("Lower {}'s transmit level: its signal arrives flattened, so its audio is clipped or at the radio's deviation limiter. Raise its drive until the tone at the far end stops getting louder (the limiter), then back off 4-6 dB", name(tx)),
                evidence: format!("its signal's block peaks are {:.1} dB over its RMS at the far end (an unclipped signal: about 9 dB){}{}",
                                  r.crest_db.unwrap_or(0.0),
                                  r.mer_hi_db.map(|m| format!("; constellation error ratio {m:.1} dB at the top level heard")).unwrap_or_default(),
                                  drv.map(|d| format!("; drive {d:.0} dB")).unwrap_or_default()) });
        }
        // the two directions: a weaker transmitter (lower S/N and a lower level at the far end)
        if let Some(o) = ways.get(1 - i.min(1)).filter(|_| ways.len() == 2 && !fault) {
            if let (Some(a), Some(b), Some(orx), Some(la)) = (sn_med(w), sn_med(o), o.rx, r.level_db) {
                if let Some(lb) = orx.level_db.filter(|&lb| a + ASYM_DB <= b && la + ASYM_DB <= lb) {
                    fault = true;
                    let drv = own_of(tx).and_then(|o| o.drive_db);
                    push(Suggestion { id: "tx_low", kind: "station", who: tx,
                        text: format!("Raise {}'s transmit level: its frames arrive weaker than the other way's. Raise its drive until the tone at the far end stops getting louder (the limiter), then back off 4-6 dB", name(tx)),
                        evidence: format!("{}: S/N {a:.1} dB, signal {la:.0} dBFS; the other way: S/N {b:.1} dB, {lb:.0} dBFS{}", w.label,
                                          drv.map(|d| format!("; its drive {d:.0} dB")).unwrap_or_default()) });
                }
            }
        }
        // the sender's frames arrive with their end (start) carrying no signal: its PTT
        // released before its audio had played (keyed after it had started)
        let edge = |c: Option<(u32, f64)>| c.filter(|c| c.0 >= EDGE_N && c.0 * EDGE_SHARE >= r.edged.max(1));
        if let Some((n, s)) = edge(r.cut_tail) {
            fault = true;
            push(Suggestion { id: "ptt_tail", kind: "station", who: tx,
                text: format!("Lengthen {}'s PTT tail by at least {:.2} s: its transmitter stops before its audio has finished playing (its sound output's latency is longer than the engine knows), so the end of each frame is lost. Long frames survive that, the short first frame of each turn does not, and each lost frame holds the receiving station's level down", name(tx), round_up(s + EDGE_SYM, 0.01)),
                evidence: format!("{}: {n} of {} frames heard with their last {:.0} ms (median) carrying no signal", w.label, r.edged, s * 1e3) });
        }
        if let Some((n, s)) = edge(r.cut_head) {
            fault = true;
            push(Suggestion { id: "ptt_lead", kind: "station", who: tx,
                text: format!("Lengthen {}'s PTT lead by at least {:.2} s: its transmitter keys up after its audio has started, so the start of each frame is lost", name(tx), round_up(s + EDGE_SYM, 0.01)),
                evidence: format!("{}: {n} of {} frames heard with their first {:.0} ms (median) carrying no signal", w.label, r.edged, s * 1e3) });
        }
        // repeats at a good S/N with nothing wrong in the received audio
        let (fr, bad) = w.answered;
        let fail_pct = if fr > 0 { bad as f64 * 100.0 / fr as f64 } else { 0.0 };
        let used = w.insight.reached.unwrap_or(1);
        if !fault && fr >= 5 && fail_pct >= FAIL_PCT {
            if let Some(s) = sn_med(w).filter(|&s| s >= need_db(fm, bw, used) + 3.0) {
                fault = true;
                push(Suggestion { id: "frames_fail", kind: "station", who: tx,
                    text: format!("{}'s transmissions fail at a good S/N with nothing wrong in the received audio. Candidates: its PTT releases before its audio has finished playing (lengthen its PTT tail, or set its audio output latency), or its transmitter keys up late (lengthen its PTT lead)", cap(&name(tx))),
                    evidence: format!("{}: {bad} of {fr} transmissions not fully acknowledged ({fail_pct:.0} %) at a median S/N of {s:.1} dB (L{used} needs {:.1} dB)",
                                      w.label, need_db(fm, bw, used)) });
            }
        }
        // the S/N itself limits the speed (not when the way stayed below what its S/N supports)
        let ins = w.insight;
        let below = matches!(ins.limit, Limit::Choice | Limit::Losses | Limit::Data | Limit::Climbing);
        if let (Some(s), Some(sn)) = (ins.supported, ins.sn) {
            if !fault && !below && s < ins.possible {
                push(Suggestion { id: "snr_low", kind: "station", who: Who::Link,
                    text: "The S/N limits the speed: a better antenna, more power or a quieter receiving site raises it".to_string(),
                    evidence: format!("{}: median S/N {:.1} dB supports up to L{s} of L{}; L{} needs {:.1} dB", w.label, sn.1, ins.possible,
                                      s + 1, need_db(fm, bw, s + 1)) });
            }
        }
    }
    // the test and the modem
    for w in ways {
        let ins = w.insight;
        match ins.limit {
            Limit::Climbing => push(Suggestion { id: "longer_test", kind: "test", who: Who::Link,
                text: "Run a longer test: the level was still climbing when the test ended".into(),
                evidence: format!("{}: {}", w.label, ins.why) }),
            Limit::Choice => push(Suggestion { id: "level_choice", kind: "test", who: Who::Link,
                text: "The modem's level choice held the link below what the S/N supports (no fault measured)".into(),
                evidence: format!("{}: {}", w.label, ins.why) }),
            _ => {}
        }
    }
    out
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(mode_top(true, "narrow"), 11);
        assert_eq!(mode_top(true, "wide"), 13);
        assert_eq!(mode_top(false, "2300 Hz"), 16);
        assert_eq!(mode_top(false, "500 Hz"), 13);
        assert_eq!(mode_top(false, "2750 Hz"), 17);
        assert_eq!(level_bps(false, "2300 Hz", 16), 7050.0);
        assert!((level_bps(true, "narrow", 11) - 12750.0).abs() < 30.0, "{}", level_bps(true, "narrow", 11));
        // narrow L11 needs 24.0 + 1; wide L13 27.2 + 1.7 + 1
        assert_eq!(need_db(true, "narrow", 11), 25.0);
        assert!((need_db(true, "wide", 13) - 29.9).abs() < 1e-9);
        assert_eq!(supported(true, "narrow", 30.0), 11);
        assert_eq!(supported(true, "narrow", 12.0), 5);
        assert_eq!(supported(true, "narrow", -5.0), 1);
        // HF 2300 L16 17.1 + 3
        assert_eq!(supported(false, "2300 Hz", 20.2), 16);
        assert_eq!(supported(false, "2300 Hz", 10.0), 10);
    }

    #[test]
    fn unsmooth_gives_back_the_readings() {
        let mut sm = verityrf_modem::snr::Smoother::new();
        let mut un = Unsmooth::default();
        for r in [7.7, 24.9, 36.0, 37.4, 30.2, 35.0, 12.0, 12.0, 20.4] {
            let v = (sm.update(r) * 10.0).round() / 10.0;
            assert!((un.reading(v) - r).abs() <= 0.15, "{r}");
        }
    }

    #[test]
    fn hf_readings_on_the_channel_scale() {
        // a clean 2300 link: the handshake's FSK L4 frame and the first PSK L5 frame read at
        // their ceilings: lower bounds; L5's is above what L16 needs
        let (c, low) = channel_snr(2300, 4, 7.7);
        assert!(low && (9.0..14.0).contains(&c), "{c}");
        let (c, low) = channel_snr(2300, 5, 24.9);
        assert!(low && c >= need_db(false, "2300 Hz", 16), "{c}");
        assert_eq!(supported(false, "2300 Hz", channel_snr(2300, 5, 24.9).0), 16);
        // the same channel read on different levels below their ceilings gives the same S/N
        for (l, r) in [(5u32, 12.4), (8, 14.0), (11, 14.5), (15, 18.1)] {
            let (c, low) = channel_snr(2300, l, r);
            assert!(!low && (c - 15.0).abs() <= 2.0, "L{l} {r}: {c}");
        }
        // FSK L1-L3 stop at 2.1 dB
        let (c, low) = channel_snr(500, 2, 2.1);
        assert!(low && c > 3.0, "{c}");
        // a reading under the curve's first point keeps its offset there
        let (c, low) = channel_snr(2750, 1, -30.0);
        assert!(!low && c < -20.0);
        // a level with no curve: the reading as it is
        assert_eq!(channel_snr(2300, 17, 9.0), (9.0, false));
        // monotonic
        for bw in [500, 2300, 2750] {
            for l in chain(false, &format!("{bw} Hz")) {
                let mut last = f64::NEG_INFINITY;
                for i in -40..80 {
                    let c = channel_snr(bw, l, i as f64 * 0.5).0;
                    assert!(c >= last - 1e-9, "{bw} L{l}");
                    last = c;
                }
            }
        }
    }

    fn facts(levels: &[(u32, f64)], changes: &[(f64, u32, u32)], snr: f64) -> WayFacts {
        WayFacts { fm: true, bw: "narrow".into(), t_start: 0.0, t_end: 60.0, levels: levels.to_vec(),
                   changes: changes.to_vec(), first: Some(1), frames: 10, snr: vec![(5.0, snr), (30.0, snr)],
                   avg_bps: 3000.0, ..Default::default() }
    }

    #[test]
    fn limits() {
        // climbed at +55 s of 60: still climbing
        let w = way(&facts(&[(1, 10.0), (4, 45.0), (7, 5.0)], &[(10.0, 1, 4), (55.0, 4, 7)], 30.0));
        assert_eq!(w.limit, Limit::Climbing, "{}", w.why);
        assert_eq!(w.supported, Some(11));
        // held at L7 for 50 s at 30 dB: the level choice
        let w = way(&facts(&[(1, 10.0), (7, 50.0)], &[(10.0, 1, 7)], 30.0));
        assert_eq!(w.limit, Limit::Choice, "{}", w.why);
        assert!((w.at_supported_pct.unwrap()).abs() < 1e-9);
        // at 12 dB L5 is all the S/N supports
        let w = way(&facts(&[(1, 10.0), (5, 50.0)], &[(10.0, 1, 5)], 12.0));
        assert_eq!(w.limit, Limit::Snr, "{}", w.why);
        assert!(w.why.contains("L6 needs 12.8 dB"), "{}", w.why);
        // failures pushed it down
        let mut f = facts(&[(1, 10.0), (6, 20.0), (4, 30.0)], &[(10.0, 1, 6), (30.0, 6, 4)], 30.0);
        f.fails = vec![28.0, 29.0, 40.0];
        f.bad = 3;
        let w = way(&f);
        assert_eq!(w.limit, Limit::Failures, "{}", w.why);
        assert_eq!(w.changes[1].3.as_deref(), Some("after a failed frame"));
        let w = way(&facts(&[(11, 60.0)], &[], 30.0));
        assert_eq!(w.limit, Limit::Top);
        // FM at L1 for the whole way at 23 dB after one lost frame: the rule after a loss held it
        let mut f = facts(&[(1, 60.0)], &[], 23.0);
        f.bad = 1;
        let w = way(&f);
        assert_eq!(w.limit, Limit::Losses, "{}", w.why);
        assert!(w.why.contains("after 1 frame lost"), "{}", w.why);
        let w = way(&WayFacts { fm: false, bw: "2300 Hz".into(), ..f.clone() });
        assert_ne!(w.limit, Limit::Losses);
    }

    fn rx(sn: f64, lvl: f64, cr: f64) -> RxStats {
        RxStats { sn: Some((sn - 1.0, sn, sn + 1.0, 4)), level_db: Some(lvl), crest_db: Some(cr), clip_pct: Some(0.0),
                  frames: 10, silent_pct: Some(0.0), ..Default::default() }
    }

    fn ids(s: &[Suggestion]) -> Vec<(&'static str, Who)> {
        s.iter().filter(|s| s.kind == "station").map(|s| (s.id, s.who)).collect()
    }

    #[test]
    fn retune() {
        let ins = way(&WayFacts { fm: false, bw: "2300 Hz".into(), ..facts(&[(5, 60.0)], &[], 25.0) });
        let own = Own { deaf: Some((0.03, 10)), health: Some(Default::default()), lag_s: Some(0.05), ..Default::default() };
        let v = |a: &RxStats, b: &RxStats, fm: bool| -> Vec<Suggestion> {
            let ways = [WayView { ours: true, rx: Some(a), insight: &ins, label: "A", answered: (a.frames, a.bad) },
                        WayView { ours: false, rx: Some(b), insight: &ins, label: "B", answered: (b.frames, b.bad) }];
            suggest(fm, if fm { "narrow" } else { "2300 Hz" }, Some(&own), Some(&own), &ways)
        };
        let ok = rx(25.0, -16.0, 8.5);
        let on = |o: Option<(f64, f64, u32)>| RxStats { offset: o, ..ok.clone() };
        // near frequency, or too few bursts: nothing
        assert!(ids(&v(&on(Some((2.0, 0.5, 20))), &on(Some((-2.0, 0.5, 20))), false)).is_empty());
        assert!(ids(&v(&on(Some((30.0, 1.0, 20))), &on(Some((-30.0, 1.0, 20))), false)).is_empty());
        assert!(ids(&v(&on(Some((60.0, 1.0, 2))), &on(None), false)).is_empty());
        // 60 Hz off each way: one suggestion for the link, quoting both ways
        let s = v(&on(Some((-60.2, 1.1, 14))), &on(Some((60.0, 0.9, 12))), false);
        assert_eq!(ids(&s), vec![("retune", Who::Link)], "{s:?}");
        assert!(s[0].text.contains("about 60 Hz") && s[0].text.contains("this station's signal arrives 60 Hz low at the other station"), "{}", s[0].text);
        assert!(s[0].evidence.contains("A: frequency offset median -60.2 Hz, spread ±1.1 Hz over 14 bursts received")
                && s[0].evidence.contains("B: frequency offset median +60.0 Hz"), "{}", s[0].evidence);
        // FM: never
        assert!(ids(&v(&on(Some((60.0, 1.0, 20))), &on(None), true)).is_empty());
    }

    #[test]
    fn suggestions() {
        let ins = way(&facts(&[(11, 60.0)], &[], 30.0));
        let own = Own { deaf: Some((0.03, 10)), health: Some(Default::default()), lag_s: Some(0.05), ..Default::default() };
        let (a, b) = (rx(30.0, -16.0, 8.5), rx(30.0, -16.0, 8.5));
        let v = |a: &RxStats, b: &RxStats, ins: &WayInsight| -> Vec<Suggestion> {
            let ways = [WayView { ours: true, rx: Some(a), insight: ins, label: "A", answered: (a.frames, a.bad) },
                        WayView { ours: false, rx: Some(b), insight: ins, label: "B", answered: (b.frames, b.bad) }];
            suggest(true, "narrow", Some(&own), Some(&own), &ways)
        };
        assert!(v(&a, &b, &ins).is_empty());
        // the other station's frames clipped at this station's input
        let c = RxStats { clip_pct: Some(3.0), crest_db: Some(2.0), level_db: Some(-5.0), full_pct: Some(20.0), ..b.clone() };
        assert_eq!(ids(&v(&a, &c, &ins)), vec![("rx_clip", Who::This)]);
        // flattened before the air
        let c = RxStats { crest_db: Some(2.5), ..b.clone() };
        assert_eq!(ids(&v(&a, &c, &ins)), vec![("tx_limited", Who::Other)]);
        // this station's frames weak at the other station
        let c = RxStats { sn: Some((14.0, 15.0, 16.0, 4)), level_db: Some(-26.0), ..a.clone() };
        let s = v(&c, &b, &ins);
        assert_eq!(ids(&s), vec![("tx_low", Who::This)], "{s:?}");
        // a lower S/N alone (another level, another receiver) says nothing
        let c = RxStats { sn: Some((14.0, 15.0, 16.0, 4)), ..a.clone() };
        assert!(ids(&v(&c, &b, &ins)).is_empty());
        // noise peaks clipping the input: the clipping and the S/N's limit both
        let ins8 = way(&facts(&[(1, 10.0), (2, 50.0)], &[(10.0, 1, 2)], 4.5));
        let c = RxStats { clip_pct: Some(5.0), level_db: None, crest_db: None, sn: Some((4.0, 4.5, 5.0, 4)), ..b.clone() };
        assert_eq!(ids(&v(&a, &c, &ins8)), vec![("snr_low", Who::Link), ("rx_clip", Who::This)]);
        // a low level, and the S/N's limit
        let ins12 = way(&facts(&[(1, 10.0), (5, 50.0)], &[(10.0, 1, 5)], 12.0));
        let c = RxStats { level_db: Some(-50.0), ..b.clone() };
        assert_eq!(ids(&v(&a, &c, &ins)), vec![("rx_low", Who::This)]);
        assert_eq!(ids(&v(&a, &b, &ins12)), vec![("snr_low", Who::Link)]);
        // at L1 while 20 dB supports L9: the level choice, not the S/N, limits it
        let ins20 = way(&facts(&[(1, 60.0)], &[], 20.0));
        assert_eq!(ins20.limit, Limit::Choice, "{}", ins20.why);
        let c = RxStats { sn: Some((19.0, 20.0, 21.0, 4)), ..b.clone() };
        assert!(ids(&v(&c, &c, &ins20)).is_empty(), "{:?}", ids(&v(&c, &c, &ins20)));
        // still climbing below what the S/N supports
        let insc = way(&facts(&[(1, 10.0), (4, 45.0), (6, 5.0)], &[(10.0, 1, 4), (55.0, 4, 6)], 20.0));
        assert_eq!(insc.limit, Limit::Climbing, "{}", insc.why);
        assert!(ids(&v(&c, &c, &insc)).is_empty());
        // stations: silence after transmitting, dropouts, underruns, lag
        let slow = Own { deaf: Some((0.3, 8)), ..own.clone() };
        // the other station's own silence explains a lower S/N of this station's frames there
        let c = RxStats { sn: Some((14.0, 15.0, 16.0, 4)), level_db: Some(-26.0), ..a.clone() };
        let ways2 = [WayView { ours: true, rx: Some(&c), insight: &ins, label: "A", answered: (10, 0) },
                     WayView { ours: false, rx: Some(&b), insight: &ins, label: "B", answered: (10, 0) }];
        assert_eq!(ids(&suggest(true, "narrow", Some(&own), Some(&slow), &ways2)), vec![("slow_switch", Who::Other)]);
        let ways = [WayView { ours: true, rx: Some(&a), insight: &ins, label: "A", answered: (10, 0) },
                    WayView { ours: false, rx: Some(&b), insight: &ins, label: "B", answered: (10, 0) }];
        assert_eq!(ids(&suggest(true, "narrow", Some(&own), Some(&slow), &ways)), vec![("slow_switch", Who::Other)]);
        let bad = Own { gaps: 2, gap_ms: 120.0, health: Some(crate::linkmeter::Health { underruns: 3, ..Default::default() }),
                        lag_s: Some(1.5), ..own.clone() };
        assert_eq!(ids(&suggest(true, "narrow", Some(&bad), Some(&own), &ways)),
                   vec![("dropouts", Who::This), ("underruns", Who::This), ("rx_lag", Who::This)]);
        // the lag on an idle machine is the modem's own; on a saturated one, the machine's
        let lag = |cpu: f64, sys: f64| {
            let o = Own { lag_s: Some(1.6), lag_cpu: Some(cpu), lag_sys: Some(sys), lag_cores: Some(8), ..own.clone() };
            suggest(true, "narrow", Some(&o), Some(&own), &ways).into_iter().find(|s| s.id == "rx_lag").unwrap()
        };
        let s = lag(44.0, 16.0);
        assert!(s.text.contains("modem's own receive time") && !s.text.contains("close other programs"), "{}", s.text);
        assert!(s.evidence.contains("44 % of one core") && s.evidence.contains("machine 16 %"), "{}", s.evidence);
        assert!(lag(60.0, 92.0).text.contains("close other programs"));
        assert!(lag(700.0, 50.0).text.contains("close other programs"));
        assert!(!lag(300.0, 50.0).text.contains("close other programs"));
        // frames failing at a good S/N with clean audio: candidates on the sender
        let c = RxStats { frames: 10, bad: 4, ..b.clone() };
        assert_eq!(ids(&v(&a, &c, &ins)), vec![("frames_fail", Who::Other)]);
        // the other station's frames arrive with their last 48 ms missing: its PTT tail (and
        // not frames_fail besides)
        let c = RxStats { frames: 10, bad: 4, edged: 12, cut_tail: Some((7, 0.048)), ..b.clone() };
        let s = v(&a, &c, &ins);
        assert_eq!(ids(&s), vec![("ptt_tail", Who::Other)]);
        assert!(s[0].text.contains("by at least 0.08 s") && s[0].evidence.contains("7 of 12 frames") && s[0].evidence.contains("48 ms"),
                "{s:?}");
        // this station's frames' first symbol missing at the other station: its PTT lead
        let c = RxStats { edged: 12, cut_head: Some((5, 0.024)), ..a.clone() };
        assert_eq!(ids(&v(&c, &b, &ins)), vec![("ptt_lead", Who::This)]);
        // a few frames among many (a fade, a click) say nothing
        let c = RxStats { edged: 40, cut_tail: Some((3, 0.048)), ..b.clone() };
        assert!(ids(&v(&a, &c, &ins)).is_empty());
        let c = RxStats { edged: 4, cut_tail: Some((2, 0.048)), ..b.clone() };
        assert!(ids(&v(&a, &c, &ins)).is_empty());
        let ins_hf = way(&WayFacts { fm: false, bw: "2300 Hz".into(), ..facts(&[(16, 60.0)], &[], 25.0) });
        let ways = [WayView { ours: true, rx: Some(&a), insight: &ins_hf, label: "A", answered: (10, 0) }];
        let lo = RxStats { level_db: Some(-33.0), ..a.clone() };
        let ways_lo = [WayView { ours: true, rx: Some(&lo), insight: &ins_hf, label: "A", answered: (10, 0) }];
        assert!(ids(&suggest(false, "2300 Hz", Some(&own), Some(&own), &ways)).is_empty());
        assert_eq!(ids(&suggest(false, "2300 Hz", Some(&own), Some(&own), &ways_lo)), vec![("rx_low", Who::Other)]);
        // HF: a receiver back 0.17 s after its transmissions: the other station's turnaround
        // named with the time; too slow for any turnaround the peer waits for: not named; FM: not
        // named
        let slow = Own { deaf: Some((0.17, 8)), ..own.clone() };
        let s = suggest(false, "500 Hz", Some(&own), Some(&slow), &ways);
        assert_eq!(ids(&s), vec![("slow_switch", Who::Other)]);
        assert!(s[0].text.contains("set this station's turnaround (modem.turnaround) to 0.25 s"), "{}", s[0].text);
        let s = suggest(false, "500 Hz", Some(&slow), Some(&own), &ways);
        assert!(s[0].text.contains("set the other station's turnaround (modem.turnaround) to 0.25 s"), "{}", s[0].text);
        let s = suggest(false, "500 Hz", Some(&own), Some(&Own { deaf: Some((0.5, 8)), ..own.clone() }), &ways);
        assert!(!s[0].text.contains("turnaround"), "{}", s[0].text);
        let s = suggest(true, "narrow", Some(&own), Some(&slow), &ways);
        assert!(!s[0].text.contains("turnaround"), "{}", s[0].text);
    }
}
