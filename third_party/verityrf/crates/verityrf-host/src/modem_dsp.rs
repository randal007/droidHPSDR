//! The DSP side over verityrf-modem: `ModemDsp` renders every burst the engine and the link
//! machines ask for (control bursts from the link's message book, data frames on the link's
//! preamble stream, the CQ burst, KISS broadcasts, CW IDs), and `ModemMonitor` is the idle
//! monitor over `cq::Monitor` (busy detector, CQ frames, KISS broadcasts heard), reading the
//! input through `InputEar`. Frames are read by a `cq::FrameDecoder` (`NullDecoder` reads
//! none; `FrameRx` with `monitor` set reads them). Listening (`Dsp::hear`, `Dsp::query`) is
//! `hearing::Hearing` over the link's message book.

use std::collections::BTreeMap;

use verityrf_audio::Input;
use verityrf_modem::busy::SpectralBusy;
use verityrf_modem::cq::{self, FrameDecoder, Monitor, Read};
use verityrf_modem::link::{self, Link, PreambleStream};
use verityrf_modem::code;
use verityrf_modem::name::{Name, Sender};
use verityrf_modem::{cwid, kiss_bcast, snr, tx};
use vara_dsp::table_set::TableSet;
use vara_dsp::tables::Tables;

use crate::hearing::Hearing;
use crate::iface::*;

/// The modem's renderer.
pub struct ModemDsp {
    bw: u32,
    setup: LinkSetup,
    link: Option<Link>,
    stream: Option<PreambleStream>,
    /// A frame was drawn from the stream (a later caller change keeps it).
    drawn: bool,
    tables: BTreeMap<u32, Tables>,
    pub hearing: Hearing,
    /// Receivers are warmed when built.
    pub warm: bool,
    /// The last burst heard's frequency offset (`take_offset`).
    offset: Option<crate::offset::Sample>,
    /// The table set of everything sent and heard.
    set: TableSet,
}

impl Default for ModemDsp {
    fn default() -> Self {
        ModemDsp { bw: 2300, setup: LinkSetup::default(), link: None, stream: None, drawn: false,
                   tables: BTreeMap::new(), hearing: Hearing::default(), warm: true, offset: None,
                   set: TableSet::Pre2027 }
    }
}

impl ModemDsp {
    /// A renderer (and its hearing) in table set `set`.
    pub fn with_set(set: TableSet) -> ModemDsp {
        let mut d = ModemDsp { set, ..ModemDsp::default() };
        d.hearing.set = set;
        d
    }

    /// The table set in use.
    pub fn table_set(&self) -> TableSet {
        self.set
    }
}

/// The caller's call a listener's link is drawn with before its caller is known. The connect
/// request, its repeat and the responses do not depend on the caller's call.
const UNKNOWN_CALLER: &str = "N0CALL";

/// The messages heard on a link: a caller hears the listener's (the connect responses and
/// the listener's bursts), a listener the caller's (the request and the caller's bursts) plus
/// the requests to its other calls (`request@CALL` / `caller f0 m26@CALL`). The connect request
/// does not depend on the caller's call, so a request to another call is the link of any caller
/// to it.
pub fn link_book(link: &Link, setup: &LinkSetup) -> Vec<(HeardName, Vec<Vec<usize>>)> {
    let tones = |t: Vec<Vec<u16>>| t.into_iter().map(|s| s.into_iter().map(|v| v as usize).collect()).collect();
    let heard = |n: &Name| match *n {
        Name::Response | Name::ResponseL(_) => setup.we_call,
        Name::Request => !setup.we_call,
        Name::Burst { sender, .. } => (sender == Sender::Listener) == setup.we_call,
    };
    let mut out: Vec<(HeardName, Vec<Vec<usize>>)> = link.all_messages().into_iter()
        .filter(|(n, _)| heard(n))
        .map(|(n, t)| (HeardName::link(n), tones(t)))
        .collect();
    if !setup.we_call {
        for c in &setup.others {
            if let Ok(lk) = Link::new(UNKNOWN_CALLER, c, setup.bw, link.set) {
                for n in [Name::Request, Name::caller(0, code::REQUEST)] {
                    if let Some(t) = lk.message(&n) {
                        out.push((HeardName { msg: n, to: Some(c.clone()) }, tones(t)));
                    }
                }
            }
        }
    }
    out
}

impl ModemDsp {
    fn tables(&mut self) -> &Tables {
        let (bw, set) = (self.bw, self.set);
        self.tables.entry(bw).or_insert_with(|| Tables::new_in(&bw.to_string(), set).expect("mode tables"))
    }

    fn pieces(&mut self, b: &BurstSpec, amp: f64, out: &mut Vec<f64>, marks: &mut Vec<(usize, String)>) {
        let rate = tx::RATE;
        match b {
            BurstSpec::Control { name } => {
                let a = name.parse::<Name>().ok()
                    .and_then(|n| self.link.as_ref().and_then(|l| tx::render_control(l, &n, rate, amp)));
                match a {
                    Some(a) => out.extend(a),
                    None => log::warn!("no control burst {name} on this link"),
                }
            }
            BurstSpec::Frame { level, bytes, second, skip } => {
                if self.stream.is_none() {
                    log::warn!("a frame with no link");
                    return;
                }
                self.tables();
                let t = &self.tables[&self.bw];
                let p = t.level(*level as usize);
                let st = self.stream.as_mut().unwrap();
                st.skip(*skip as usize);
                self.drawn = true;
                match tx::render_frame(bytes, second.as_deref(), p, t, st, rate, amp) {
                    Ok(a) => out.extend(a),
                    Err(e) => log::warn!("frame L{level}: {e}"),
                }
            }
            BurstSpec::Cq { call, bw } => {
                marks.push((out.len() + cq::LEAD_SAMPLES, "BITRATE (1)  18 bps TX".into()));
                out.extend(cq::cq_audio_bw(call, *bw, rate, amp, self.set));
            }
            BurstSpec::Broadcast { content } => match kiss_bcast::broadcast_audio(content, rate, amp, self.set) {
                Ok((a, level, starts)) => {
                    let line = format!("BITRATE ({level})  {} bps TX", kiss_bcast::bps(level).unwrap_or(0));
                    let back = kiss_bcast::LEAD_GAP * rate / 48000;
                    for s in starts {
                        marks.push((out.len() + s.saturating_sub(back), line.clone()));
                    }
                    out.extend(a);
                }
                Err(e) => log::warn!("broadcast: {e:?}"),
            },
            BurstSpec::CwId { call, lead } => out.extend(cwid::after(*lead, call, rate, amp)),
            BurstSpec::Concat(v) => {
                for x in v {
                    self.pieces(x, amp, out, marks);
                }
            }
            BurstSpec::Silence(s) => out.extend(std::iter::repeat_n(0.0, (s * rate as f64) as usize)),
        }
    }
}

impl ModemDsp {
    /// The frequency offset of `h`: a good frame's correction, or a named control burst's
    /// offset ([`snr::control_offset_hz`]) when it is one of this link's messages.
    fn offset_of(&mut self, input: &Input, h: &Heard) -> Option<crate::offset::Sample> {
        use crate::offset::{Kind, Sample};
        let t = verityrf_audio::now();
        match h {
            Heard::Frame { frame: Some(f), snr, .. } if f.crc_ok => {
                let hz = self.hearing.frxs.get_mut(&self.bw)?.last_df.take()?;
                Some(Sample { t, hz, kind: Kind::Frame, snr: *snr })
            }
            Heard::Control { name, start, reading, .. } if name.on_link().is_some() => {
                let nm = name.msg;
                let tones = self.link.as_ref()?.message(&nm)?;
                let cls = snr::control_class(&nm, self.bw)?;
                let fam = crate::hearing::burst_family(&nm) as usize;
                let len = (tones.len() + 2) * snr::CTL_SYM48;
                let mut x: Vec<f64> = input.audio(*start, *start + len as i64).into_iter().map(|v| v as f64).collect();
                x.resize(len, 0.0);
                let hz = snr::control_offset_hz(&x, 0, &tones, fam, cls, verityrf_audio::RATE as usize)?;
                Some(Sample { t, hz: (hz * 100.0).round() / 100.0, kind: Kind::Control, snr: reading.map(|r| r.0) })
            }
            _ => None,
        }
    }
}

impl Dsp for ModemDsp {
    fn set_mode(&mut self, bw: u32) {
        self.bw = bw;
        self.hearing.use_mode(bw, self.warm);
    }

    fn link(&mut self, setup: &LinkSetup) {
        let first = self.setup.bw != setup.bw || self.setup.listener != setup.listener
            || self.setup.we_call != setup.we_call || !self.drawn;
        self.bw = setup.bw;
        let caller = if setup.caller.is_empty() { UNKNOWN_CALLER } else { setup.caller.as_str() };
        self.link = Link::new(caller, &setup.listener, setup.bw, self.set).ok();
        if first || self.stream.is_none() {
            self.drawn = false;
            self.stream = if setup.we_call {
                PreambleStream::new(caller, setup.bw, self.set).ok()
            } else {
                let who = if setup.caller.is_empty() { setup.listener.as_str() } else { caller };
                link::listener_link_state(who, setup.bw, self.set).ok().map(PreambleStream::with_state)
            };
        }
        self.setup = setup.clone();
        self.hearing.use_mode(setup.bw, self.warm);
        if setup.we_call || setup.caller.is_empty() {
            // a new link: its own S/N smoothing and weak-link state
            self.hearing.new_link();
        }
        if let Some(l) = &self.link {
            self.hearing.set_book(link_book(l, setup));
        }
        self.hearing.link = self.link.clone();
    }

    fn render(&mut self, burst: &BurstSpec, amp: f32) -> Rendered {
        let mut a = Vec::new();
        let mut marks = Vec::new();
        self.pieces(burst, amp as f64, &mut a, &mut marks);
        Rendered { audio: a.into_iter().map(|x| x as f32).collect(), marks }
    }

    fn take_points(&mut self) -> Option<Constellation> {
        self.hearing.take_points()
    }

    fn take_offset(&mut self) -> Option<crate::offset::Sample> {
        self.offset.take()
    }

    fn take_behind(&mut self) -> Option<i64> {
        self.hearing.take_behind()
    }

    fn hear(&mut self, input: &Input, req: &HearRequest, abort: &dyn Fn() -> bool) -> Option<Heard> {
        if req.levels.is_empty() && req.frames {
            log::warn!("hear: frames asked for with no levels");
            return None;
        }
        let t0 = verityrf_audio::now();
        if let Some(f) = self.hearing.frxs.get_mut(&self.bw) {
            f.last_df = None;
        }
        let got = self.hearing.hear(input, req, abort);
        self.offset = got.as_ref().and_then(|h| self.offset_of(input, h));
        if log::log_enabled!(log::Level::Debug) {
            // one line per window: what was heard, how long after its end it was known, and
            // the window's own time (waiting for the audio included)
            let t1 = verityrf_audio::now();
            let late = |end: i64| t1 - input.time_of(end);
            match &got {
                None => log::debug!("rx: nothing heard, window {:.3} s", t1 - t0),
                Some(Heard::Control { name, start, end, score, .. }) =>
                    log::debug!("rx: control {name} {start}..{end} score {score:.3}, known {:.3} s after its end, window {:.3} s",
                                late(*end), t1 - t0),
                Some(Heard::Frame { frame, b0, b1, snr, tried, short, pair, .. }) => {
                    let what = match (frame, short) {
                        (Some(f), _) if f.crc_ok => format!("frame L{} decoded, {} B", f.level, f.data.len()),
                        (Some(f), _) => format!("frame L{} CRC failed", f.level),
                        (None, Some(s)) => format!("burst too short for a frame ({s:.2} s)"),
                        (None, None) => "burst heard, no frame decoded".into(),
                    };
                    log::debug!("rx: {what} {b0}..{b1} snr {snr:?} tried {tried:?} levels {:?} prefer {:?} pair {}, known {:.3} s after its end, window {:.3} s",
                                req.levels, req.prefer, pair.is_some(), late(*b1), t1 - t0)
                }
            }
        }
        got
    }

    fn query(&mut self, input: &Input, q: &DspQuery) -> DspAnswer {
        let h = &mut self.hearing;
        match q {
            DspQuery::NameSpan { a, b } => DspAnswer::Named(h.name_span(input, *a, *b, 4)),
            DspQuery::RequestReading { name, start } => DspAnswer::Reading(h.request_reading(input, name, *start)),
            DspQuery::LastLoud { a, b } => DspAnswer::Sample(h.last_loud(input, *a, *b)),
            DspQuery::LoudFrac { a, b } => DspAnswer::Frac(h.loud_frac(input, *a, *b)),
            DspQuery::QuietFrom { from } => DspAnswer::Sample(h.quiet_from(input, *from)),
        }
    }

    fn snr_thresholds(&self) -> Vec<f64> {
        verityrf_modem::levels::thresholds(self.bw)
    }
}

/// `cq::Ear` over the input, the station's own transmissions and their guards left out: the
/// idle monitor and its busy detector hear other stations only.
pub struct InputEar<'a>(pub &'a Input);

impl cq::Ear for InputEar<'_> {
    fn n(&self) -> i64 {
        self.0.n()
    }
    fn onset(&self, since: i64) -> Option<i64> {
        self.0.onset_heard(since)
    }
    fn audio(&self, a: i64, b: i64) -> Vec<f64> {
        self.0.audio(a, b).into_iter().map(|x| x as f64).collect()
    }
    fn threshold(&self) -> f64 {
        self.0.threshold()
    }
    fn rms(&self, b0: i64, b1: i64) -> Vec<f64> {
        self.0.rms_heard(b0, b1)
    }
}

/// Reads no frame (until the receive side's decoder is given).
#[derive(Default)]
pub struct NullDecoder;

impl FrameDecoder for NullDecoder {
    fn decode(&mut self, _x: &[f64], _b0: usize, _b1: usize, _level: usize, _origin: Option<i64>) -> Option<Read> {
        None
    }
    fn snr_db(&mut self, _x: &[f64], _b0: usize, _b1: usize) -> f64 {
        0.0
    }
}

/// The idle monitor: `cq::Monitor` for CQ frames and broadcasts, and the busy detector
/// (`verityrf_modem::busy`) on the other stations' audio.
pub struct ModemMonitor<D: FrameDecoder + Send> {
    mon: Monitor,
    dec: D,
    busy: SpectralBusy,
    retunes: (u64, u64),
}

/// How far back the busy detector looks at a poll (after a pause in polling), samples.
const BUSY_BACK: i64 = 2 * verityrf_audio::RATE as i64;

impl<D: FrameDecoder + Send> ModemMonitor<D> {
    /// `kiss`: KISS broadcasts are watched for (the KISS port is served); lead-ins of table set
    /// `set` (the decoder's frames must be of the same set).
    pub fn new(dec: D, kiss: bool, set: TableSet) -> Self {
        ModemMonitor { mon: Monitor::new(None, false, kiss, set), dec, busy: SpectralBusy::new(2300), retunes: (0, 0) }
    }
}

impl<D: FrameDecoder + Send> IdleMonitor for ModemMonitor<D> {
    fn poll(&mut self, input: &Input, active: bool, cq_wanted: bool) -> Vec<MonitorEvent> {
        let ear = InputEar(input);
        let mut out: Vec<MonitorEvent> = self.mon.poll(&ear, &mut self.dec, &|| active, cq_wanted).into_iter().filter_map(|e| match e {
            cq::MonitorEvent::Busy(_) => None,
            cq::MonitorEvent::Lines(l) => Some(MonitorEvent::Lines(l)),
            cq::MonitorEvent::Kiss(k) => Some(MonitorEvent::Kiss(k)),
        }).collect();
        if input.retunes() != self.retunes {
            let was = std::mem::replace(&mut self.retunes, input.retunes());
            self.busy.retuned(was.0 == self.retunes.0);
        }
        let n = input.n();
        let audio = |a: i64, b: i64| input.audio(a, b).into_iter().map(|v| v as f64).collect();
        let own = |a: i64, b: i64| {
            let c = input.lock();
            let bl = verityrf_audio::BLOCK as i64;
            (a.div_euclid(bl)..=(b - 1).div_euclid(bl)).any(|k| c.is_own(k))
        };
        if let Some(on) = self.busy.update(n, BUSY_BACK, &audio, &own) {
            out.push(MonitorEvent::Busy(on));
        }
        out
    }

    fn set_bw(&mut self, bw: u32) {
        self.busy.set_bw(bw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_detector_hears_other_stations_only() {
        // noise at -58 dBFS; the station's own transmission (the radio's monitor of it, loud)
        // and the receiver's recovery after it (an overshoot over the noise, then a ramp up from
        // 30 dB under it): no BUSY; another station's burst after it: BUSY ON
        let rate = verityrf_audio::RATE as usize;
        let mut seed = 5u64;
        let mut noise = |len: usize, rms: f32| -> Vec<f32> {
            (0..len).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((seed >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 2.0 * 3f32.sqrt() * rms
            }).collect()
        };
        let n = 10f32.powf(-58.0 / 20.0);
        let input = Input::link();
        let mut t = 0.0;
        let feed = |x: &[f32], t: &mut f64| {
            input.feed_at(x, *t);
            *t += x.len() as f64 / rate as f64;
        };
        feed(&noise(15 * rate, n), &mut t);
        let mut mon = ModemMonitor::new(NullDecoder, false, vara_dsp::table_set::TableSet::Pre2027);
        assert!(mon.poll(&input, true, false).is_empty());
        for own_rms in [0.3f32, 1.6e-5] {
            let key = input.n();
            let tx = 3 * rate;
            input.lock().mark_own(key, key + tx as i64);
            feed(&noise(tx, own_rms), &mut t);
            feed(&noise(rate * 3 / 10, 2.0 * n), &mut t);
            for k in 0..90 {
                let db = -30.0 + 30.0 * k as f32 / 89.0;
                feed(&noise(rate / 100, n * 10f32.powf(db / 20.0)), &mut t);
            }
            feed(&noise(3 * rate, n), &mut t);
            let ev = mon.poll(&input, true, false);
            assert!(!ev.contains(&MonitorEvent::Busy(true)), "own {own_rms}: {ev:?}");
        }
        let mut x = noise(rate * 3 / 2, n);
        for (i, s) in x.iter_mut().enumerate() {
            *s += 4.0 * n * 1.414 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / rate as f32).sin();
        }
        feed(&x, &mut t);
        feed(&noise(rate, n), &mut t);
        let ev = mon.poll(&input, true, false);
        assert!(ev.contains(&MonitorEvent::Busy(true)), "{ev:?}");
    }

    #[test]
    fn requests_and_responses_do_not_depend_on_the_caller() {
        for set in [TableSet::Pre2027, TableSet::Y2027] {
            for bw in [500, 2300, 2750] {
                let a = Link::new(UNKNOWN_CALLER, "N1CALL", bw, set).unwrap();
                let b = Link::new("N2CALL-3", "N1CALL", bw, set).unwrap();
                let mut names = vec![Name::Request, Name::caller(0, code::REQUEST), Name::Response];
                names.extend((1..=3).map(Name::ResponseL));
                for n in names {
                    assert_eq!(a.message(&n), b.message(&n), "{set:?} {bw} {n}");
                }
            }
        }
    }

    #[test]
    fn renders() {
        let mut d = ModemDsp::default();
        d.link(&LinkSetup { caller: "N1CALL-1".into(), listener: "N2CALL".into(), bw: 2300, we_call: true,
                            others: vec![] });
        for n in ["request", "caller f0 m26", "caller f2 m14 s4", "caller f1 m56"] {
            let r = d.render(&BurstSpec::Control { name: n.into() }, 0.19);
            assert!(!r.audio.is_empty(), "{n}");
        }
        let r = d.render(&BurstSpec::Concat(vec![BurstSpec::Control { name: "caller f0 m3".into() },
                                                 BurstSpec::CwId { call: "N1CALL".into(), lead: 0.055 }]), 0.19);
        assert!(r.audio.len() > 48000);
        let r = d.render(&BurstSpec::Cq { call: "N2CALL".into(), bw: 500 }, 0.19);
        assert_eq!(r.marks[0].0, cq::LEAD_SAMPLES);
        let body = vec![0u8; 10];
        let r = d.render(&BurstSpec::Frame { level: 4, bytes: body, second: None, skip: 1 }, 0.19);
        assert!(r.audio.len() > 24000);
    }
}
