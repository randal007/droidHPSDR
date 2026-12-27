//! The radio's controls for the Radio page: which of the controls below the open rig offers
//! ([`PanelCaps`], read from Hamlib at open: for NET rigctl, what rigctld reported), their last
//! values ([`PanelValues`]) and a change ([`Control`]).
//!
//! The levels, functions and meters are a fixed list with the page's labels and groups; a rig
//! shows those its Hamlib backend can read or set. Float levels are fractions (0-1) unless
//! their range says otherwise; a float level whose range Hamlib leaves empty is taken as 0-1.

use std::collections::BTreeMap;

use serde::Serialize;
use verityrf_hamlib_sys as h;

/// Where a control sits on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Receive,
    Transmit,
    Tuning,
}

/// How a level's value reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A fraction 0-1, shown as a percentage.
    Frac,
    /// One of `choices` (preamp and attenuator dB, AGC).
    Choice,
    /// Hz.
    Hz,
    /// Milliseconds, or tenths of a second for VOX delay (as the rig counts).
    Count,
    /// Words per minute.
    Wpm,
}

/// How a meter reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MeterKind {
    /// dB relative to S9 (S-units below, +dB above).
    S,
    /// A fraction 0-1 of full scale.
    Frac,
    Watts,
    Swr,
    Volts,
    Amps,
    Celsius,
    /// A high-SWR alarm, not a reading: 1 fine, over 1.5 high.
    SwrFlag,
}

struct LevelDef {
    name: &'static str,
    label: &'static str,
    bit: u32,
    group: Group,
    kind: Kind,
}

struct FuncDef {
    name: &'static str,
    label: &'static str,
    bit: u32,
    group: Group,
}

struct MeterDef {
    name: &'static str,
    label: &'static str,
    bit: u32,
    /// Read while transmitting (else while receiving).
    tx: bool,
    kind: MeterKind,
}

const fn lv(name: &'static str, label: &'static str, bit: u32, group: Group, kind: Kind) -> LevelDef {
    LevelDef { name, label, bit, group, kind }
}

const fn fd(name: &'static str, label: &'static str, bit: u32, group: Group) -> FuncDef {
    FuncDef { name, label, bit, group }
}

const fn md(name: &'static str, label: &'static str, bit: u32, tx: bool, kind: MeterKind) -> MeterDef {
    MeterDef { name, label, bit, tx, kind }
}

use Group::{Receive as RX, Transmit as TX, Tuning as TU};

/// The levels offered, in page order (Hamlib's `RIG_LEVEL_*` bit numbers).
const LEVELS: &[LevelDef] = &[
    lv("AF", "AF gain", 3, RX, Kind::Frac),
    lv("RF", "RF gain", 4, RX, Kind::Frac),
    lv("SQL", "Squelch", 5, RX, Kind::Frac),
    lv("PREAMP", "Preamp", 0, RX, Kind::Choice),
    lv("ATT", "Attenuator", 1, RX, Kind::Choice),
    lv("AGC", "AGC", 17, RX, Kind::Choice),
    lv("NB", "Noise blanker level", 38, RX, Kind::Frac),
    lv("NR", "Noise reduction level", 8, RX, Kind::Frac),
    lv("IF", "IF shift", 6, RX, Kind::Hz),
    lv("PBT_IN", "Passband, inner", 9, RX, Kind::Frac),
    lv("PBT_OUT", "Passband, outer", 10, RX, Kind::Frac),
    lv("NOTCHF", "Notch frequency", 15, RX, Kind::Hz),
    lv("APF", "Audio peak filter", 7, RX, Kind::Frac),
    lv("USB_AF", "USB / ACC audio out", 50, RX, Kind::Frac),
    lv("RFPOWER", "Power", 12, TX, Kind::Frac),
    lv("MICGAIN", "Mic gain", 13, TX, Kind::Frac),
    lv("USB_AF_INPUT", "USB / ACC audio in", 51, TX, Kind::Frac),
    lv("COMP", "Compressor level", 16, TX, Kind::Frac),
    lv("VOXGAIN", "VOX gain", 21, TX, Kind::Frac),
    lv("VOXDELAY", "VOX delay", 2, TX, Kind::Count),
    lv("MONITOR_GAIN", "Monitor level", 37, TX, Kind::Frac),
    lv("KEYSPD", "Keyer speed", 14, TX, Kind::Wpm),
];

/// The functions offered, in page order (Hamlib's `RIG_FUNC_*` bit numbers).
const FUNCS: &[FuncDef] = &[
    fd("NB", "Noise blanker", 1, RX),
    fd("NB2", "Noise blanker 2", 32, RX),
    fd("NR", "Noise reduction", 9, RX),
    fd("ANF", "Auto notch", 8, RX),
    fd("MN", "Manual notch", 13, RX),
    fd("APF", "Audio peak filter", 11, RX),
    fd("AFC", "AFC", 25, RX),
    fd("MUTE", "Mute", 17, RX),
    fd("DUAL_WATCH", "Dual watch", 37, RX),
    fd("COMP", "Compressor", 2, TX),
    fd("VOX", "VOX", 3, TX),
    fd("MON", "Monitor", 12, TX),
    fd("TUNER", "Antenna tuner", 30, TU),
    fd("LOCK", "Dial lock", 16, TU),
    fd("RIT", "RIT", 24, TU),
    fd("XIT", "XIT", 31, TU),
];

/// The meters offered (Hamlib's `RIG_LEVEL_*` bit numbers).
const METERS: &[MeterDef] = &[
    md("STRENGTH", "Signal", 30, false, MeterKind::S),
    md("RFPOWER_METER_WATTS", "Power", 39, true, MeterKind::Watts),
    md("RFPOWER_METER", "Power", 32, true, MeterKind::Frac),
    md("SWR", "SWR", 28, true, MeterKind::Swr),
    md("ALC", "ALC", 29, true, MeterKind::Frac),
    md("COMP_METER", "Compression", 33, true, MeterKind::Frac),
    md("ID_METER", "Drain current", 35, true, MeterKind::Amps),
    md("VD_METER", "Supply", 34, true, MeterKind::Volts),
    md("TEMP_METER", "Temperature", 48, true, MeterKind::Celsius),
];

/// The AGC settings offered when the rig lists none (Hamlib's `agc_level_e`: off, fast, medium,
/// slow, auto).
const AGC_DEFAULT: [i32; 5] = [0, 2, 5, 3, 6];

/// Hamlib models whose backend reports a meter as something else, and what the panel makes of
/// it: the FT-897 and FT-897D (1023, 1043) give their TX meter's power bits, unscaled, as ALC
/// (left out: the power reads as RFPOWER) and only a high-SWR flag as SWR.
const METER_FIXES: &[(&[u32], &str, Option<MeterKind>)] = &[
    (&[1023, 1043], "ALC", None),
    (&[1023, 1043], "SWR", Some(MeterKind::SwrFlag)),
];

/// A choice of a [`Kind::Choice`] level: its value and label ("10 dB", "FAST").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub value: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LevelCap {
    pub name: &'static str,
    pub label: &'static str,
    pub group: Group,
    pub kind: Kind,
    pub get: bool,
    pub set: bool,
    pub min: f64,
    pub max: f64,
    /// 0: any value between.
    pub step: f64,
    /// [`Kind::Choice`]: the values offered (an "off" choice of 0 first for preamp and
    /// attenuator).
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FuncCap {
    pub name: &'static str,
    pub label: &'static str,
    pub group: Group,
    pub get: bool,
    pub set: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeterCap {
    pub name: &'static str,
    pub label: &'static str,
    pub tx: bool,
    pub kind: MeterKind,
}

/// What the open rig offers of the controls above.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PanelCaps {
    pub levels: Vec<LevelCap>,
    pub funcs: Vec<FuncCap>,
    pub meters: Vec<MeterCap>,
    /// The largest RIT and XIT, Hz (0: none).
    pub rit_max_hz: i64,
    pub xit_max_hz: i64,
    /// The tuning steps, Hz (empty: none to choose).
    pub steps_hz: Vec<i64>,
    /// The VFOs to choose between ("VFOA", "VFOB", "Main", "Sub"; empty: the radio does not
    /// select one).
    pub vfos: Vec<String>,
    /// The radio toggles between VFO A and B (a single A/B button).
    pub vfo_toggle: bool,
    /// What the radio reads back: the VFO, RIT, XIT, tuning step.
    pub read_vfo: bool,
    pub read_rit: bool,
    pub read_xit: bool,
    pub read_step: bool,
    /// The radio reports whether it is transmitting (keyed at the radio as well).
    pub read_ptt: bool,
    /// The modes the radio has (Hamlib's names), voice and data first.
    pub modes: Vec<String>,
}

const fn bit(n: u32) -> u64 {
    1u64 << n
}

impl PanelCaps {
    /// Read from an open rig (no I/O: Hamlib's record of the rig).
    pub fn read(rig: &h::Rig) -> PanelCaps {
        let (gl, sl) = (rig.has(h::Has::GetLevel), rig.has(h::Has::SetLevel));
        let (gf, sf) = (rig.has(h::Has::GetFunc), rig.has(h::Has::SetFunc));
        let mut levels = Vec::new();
        for d in LEVELS {
            let b = bit(d.bit);
            let (get, set) = (gl & b != 0, sl & b != 0);
            if !get && !set {
                continue;
            }
            let g = rig.level_gran(b).unwrap_or(h::Gran { float: true, min: 0.0, max: 0.0, step: 0.0 });
            let (mut min, mut max) = (g.min, g.max);
            if min == 0.0 && max == 0.0 && g.float {
                max = 1.0;
            }
            let choices = match d.name {
                "PREAMP" | "ATT" => {
                    let l = rig.list(if d.name == "PREAMP" { h::List::Preamp } else { h::List::Attenuator });
                    if l.is_empty() {
                        continue;
                    }
                    std::iter::once(0).chain(l).map(|db| Choice {
                        value: db as f64,
                        label: if db == 0 { "Off".into() } else { format!("{db} dB") },
                    }).collect()
                }
                "AGC" => {
                    let l = rig.list(h::List::Agc);
                    let l = if l.is_empty() { AGC_DEFAULT.to_vec() } else { l };
                    l.into_iter().map(|a| Choice { value: a as f64, label: agc_label(&h::agc_name(a)) }).collect()
                }
                _ => Vec::new(),
            };
            if let Some(c) = choices.first() {
                min = c.value;
                max = choices.iter().map(|c| c.value).fold(min, f64::max);
            }
            if d.kind == Kind::Hz && min == 0.0 && max == 0.0 {
                // an IF shift or notch with no range given: the rig's IF-shift limit, else none
                let m = if d.name == "IF" { rig.max_ifshift() } else { 0 };
                if m == 0 && !matches!(d.name, "NOTCHF") {
                    continue;
                }
                (min, max) = if d.name == "IF" { (-(m as f64), m as f64) } else { (0.0, 4000.0) };
            }
            levels.push(LevelCap { name: d.name, label: d.label, group: d.group, kind: d.kind, get, set,
                                   min, max, step: g.step.max(0.0), choices });
        }
        let funcs = FUNCS.iter().filter_map(|d| {
            let b = bit(d.bit);
            let (get, set) = (gf & b != 0, sf & b != 0);
            (get || set).then_some(FuncCap { name: d.name, label: d.label, group: d.group, get, set })
        }).collect();
        let mut meters: Vec<MeterCap> = METERS.iter().filter(|d| gl & bit(d.bit) != 0)
            .map(|d| MeterCap { name: d.name, label: d.label, tx: d.tx, kind: d.kind }).collect();
        for (models, name, fix) in METER_FIXES {
            if models.contains(&rig.model()) {
                match fix {
                    None => meters.retain(|m| m.name != *name),
                    Some(k) => meters.iter_mut().filter(|m| m.name == *name).for_each(|m| m.kind = *k),
                }
            }
        }
        // one power meter: watts when the rig gives them
        if meters.iter().any(|m| m.name == "RFPOWER_METER_WATTS") {
            meters.retain(|m| m.name != "RFPOWER_METER");
        }
        // a power level the rig reads but does not set is its power meter (the FT-897's)
        if !meters.iter().any(|m| m.name.starts_with("RFPOWER_METER"))
            && levels.iter().any(|l: &LevelCap| l.name == "RFPOWER" && l.get && !l.set) {
            levels.retain(|l| l.name != "RFPOWER");
            meters.insert(1.min(meters.len()), MeterCap { name: "RFPOWER", label: "Power", tx: true, kind: MeterKind::Frac });
        }
        let v = rig.vfo_list();
        let vfos: Vec<String> = [(h::VFO_A, "VFOA"), (h::VFO_B, "VFOB"), (h::VFO_MAIN, "Main"), (h::VFO_SUB, "Sub")]
            .iter().filter(|(b, _)| v & b != 0).map(|(_, n)| n.to_string()).collect();
        let pair = |a: &str, b: &str| vfos.iter().any(|x| x == a) && vfos.iter().any(|x| x == b);
        let vfos = if !rig.can(h::Can::SetVfo) {
            Vec::new()
        } else if pair("VFOA", "VFOB") {
            vec!["VFOA".into(), "VFOB".into()]
        } else if pair("Main", "Sub") {
            vec!["Main".into(), "Sub".into()]
        } else {
            Vec::new()
        };
        let ab = pair("VFOA", "VFOB");
        PanelCaps {
            levels, funcs, meters,
            rit_max_hz: if rig.can(h::Can::SetRit) { rig.max_offset(h::Offset::Rit) } else { 0 },
            xit_max_hz: if rig.can(h::Can::SetXit) { rig.max_offset(h::Offset::Xit) } else { 0 },
            steps_hz: rig.tuning_steps(),
            vfo_toggle: vfos.is_empty() && ab && rig.can(h::Can::VfoToggle),
            read_vfo: !vfos.is_empty() && rig.can(h::Can::GetVfo),
            read_rit: rig.can(h::Can::GetRit),
            read_xit: rig.can(h::Can::GetXit),
            read_step: rig.can(h::Can::GetStep),
            read_ptt: rig.can(h::Can::GetPtt),
            modes: mode_names(rig.mode_list(), &crate::hamlib::model_modes(rig.model())),
            vfos,
        }
    }

    pub fn level(&self, name: &str) -> Option<&LevelCap> {
        self.levels.iter().find(|l| l.name == name)
    }

    pub fn func(&self, name: &str) -> Option<&FuncCap> {
        self.funcs.iter().find(|f| f.name == name)
    }

    /// Everything the panel reads in turn, apart from the meters.
    pub fn reads(&self) -> Vec<Read> {
        let mut v: Vec<Read> = self.levels.iter().filter(|l| l.get).map(|l| Read::Level(l.name)).collect();
        v.extend(self.funcs.iter().filter(|f| f.get).map(|f| Read::Func(f.name)));
        if self.rit_max_hz > 0 && self.read_rit {
            v.push(Read::Rit);
        }
        if self.xit_max_hz > 0 && self.read_xit {
            v.push(Read::Xit);
        }
        if !self.steps_hz.is_empty() && self.read_step {
            v.push(Read::Step);
        }
        if self.read_vfo {
            v.push(Read::Vfo);
        }
        v
    }
}

/// The page's order of modes: these first, the rest after in Hamlib's order.
const MODE_ORDER: &[&str] = &["USB", "LSB", "PKTUSB", "PKTLSB", "CW", "CWR", "AM", "PKTAM", "FM", "PKTFM", "FMN",
                              "PKTFMN", "WFM", "RTTY", "RTTYR"];

/// The names of the modes in Hamlib mode mask `mask` and in `model` (the model's modes with
/// their data variants, as the Monitor and Settings offer them), each once, in `MODE_ORDER`.
fn mode_names(mask: u64, model: &[String]) -> Vec<String> {
    let mut all: Vec<String> = model.to_vec();
    all.extend((0..64).map(|b| 1u64 << b).filter(|b| mask & b != 0).map(h::mode_name).filter(|n| !n.is_empty()));
    let mut seen = std::collections::HashSet::new();
    all.retain(|n| seen.insert(n.clone()));
    all.sort_by_key(|n| MODE_ORDER.iter().position(|o| o == n).unwrap_or(MODE_ORDER.len()));
    all
}

/// Hamlib's AGC name as the page shows it ("MEDIUM" → "Medium").
fn agc_label(n: &str) -> String {
    let mut c = n.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c.flat_map(|x| x.to_lowercase())).collect(),
        None => "?".into(),
    }
}

/// One of the panel's reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    Level(&'static str),
    Func(&'static str),
    Rit,
    Xit,
    Step,
    Vfo,
}

/// The panel's last values (the names of [`PanelCaps`]); a value the rig refused to read is
/// left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PanelValues {
    pub levels: BTreeMap<String, f64>,
    pub funcs: BTreeMap<String, bool>,
    /// The meters, as last read (receive meters while receiving, transmit meters while
    /// tuning or while the radio reports it is transmitting).
    pub meters: BTreeMap<String, f64>,
    pub rit_hz: Option<i64>,
    pub xit_hz: Option<i64>,
    pub step_hz: Option<i64>,
    pub vfo: Option<String>,
    /// The radio is transmitting, as it reports (keyed by the modem or at the radio; None: not
    /// read).
    pub radio_tx: Option<bool>,
    /// When a meter was last read, s since the Unix epoch (0: never).
    pub meters_at: f64,
}

/// A change from the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Level(String, f64),
    Func(String, bool),
    Rit(i64),
    Xit(i64),
    Step(i64),
    Vfo(String),
    /// Toggle between VFO A and B.
    VfoToggle,
    /// The frequency, Hz.
    Freq(f64),
    /// The mode (Hamlib's name), with the radio's normal passband for it.
    Mode(String),
}

impl Control {
    /// Changes nothing on the air (the audio gain): allowed while the modem is busy.
    pub fn harmless(&self) -> bool {
        matches!(self, Control::Level(n, _) if n == "AF")
    }

    /// Checked against the rig's capabilities and limits: the value to set (a level's value
    /// clamped to its range and step), or why not.
    pub fn check(&self, caps: &PanelCaps) -> Result<Control, String> {
        match self {
            Control::Level(n, x) => {
                let l = caps.level(n).filter(|l| l.set).ok_or_else(|| format!("the radio does not set {n}"))?;
                if l.kind == Kind::Choice {
                    let c = l.choices.iter().find(|c| (c.value - x).abs() < 1e-9)
                        .ok_or_else(|| format!("{}: {x} is not one of the radio's settings", l.label))?;
                    return Ok(Control::Level(n.clone(), c.value));
                }
                if !x.is_finite() {
                    return Err(format!("{}: not a number", l.label));
                }
                let mut v = x.clamp(l.min, l.max);
                if l.step > 0.0 {
                    v = l.min + ((v - l.min) / l.step).round() * l.step;
                    v = v.clamp(l.min, l.max);
                }
                Ok(Control::Level(n.clone(), v))
            }
            Control::Func(n, on) => {
                caps.func(n).filter(|f| f.set).ok_or_else(|| format!("the radio does not set {n}"))?;
                Ok(Control::Func(n.clone(), *on))
            }
            Control::Rit(hz) | Control::Xit(hz) => {
                let (max, what) = if matches!(self, Control::Rit(_)) { (caps.rit_max_hz, "RIT") } else { (caps.xit_max_hz, "XIT") };
                if max == 0 {
                    return Err(format!("the radio has no {what}"));
                }
                let hz = (*hz).clamp(-max, max);
                Ok(if matches!(self, Control::Rit(_)) { Control::Rit(hz) } else { Control::Xit(hz) })
            }
            Control::Step(hz) => {
                if !caps.steps_hz.contains(hz) {
                    return Err(format!("{hz} Hz is not one of the radio's tuning steps"));
                }
                Ok(Control::Step(*hz))
            }
            Control::Vfo(n) => {
                if !caps.vfos.iter().any(|v| v == n) {
                    return Err(format!("the radio has no VFO {n} to choose"));
                }
                Ok(Control::Vfo(n.clone()))
            }
            Control::VfoToggle => {
                if !caps.vfo_toggle {
                    return Err("the radio has no VFO A/B toggle".into());
                }
                Ok(Control::VfoToggle)
            }
            Control::Freq(hz) => {
                crate::hamlib::check_freq(*hz)?;
                Ok(Control::Freq(*hz))
            }
            Control::Mode(m) => {
                if !caps.modes.iter().any(|x| x == m) {
                    return Err(format!("the radio has no mode {m}"));
                }
                Ok(Control::Mode(m.clone()))
            }
        }
    }
}

/// A level's, function's or meter's Hamlib bit by its name here.
pub fn level_bit(name: &str) -> Option<u64> {
    LEVELS.iter().find(|d| d.name == name).map(|d| bit(d.bit))
        .or_else(|| METERS.iter().find(|d| d.name == name).map(|d| bit(d.bit)))
}

pub fn func_bit(name: &str) -> Option<u64> {
    FUNCS.iter().find(|d| d.name == name).map(|d| bit(d.bit))
}

/// A VFO name here as Hamlib's VFO.
pub fn vfo_bit(name: &str) -> Option<h::Vfo> {
    Some(match name {
        "VFOA" => h::VFO_A,
        "VFOB" => h::VFO_B,
        "Main" => h::VFO_MAIN,
        "Sub" => h::VFO_SUB,
        _ => return None,
    })
}

/// A Hamlib VFO as a name here (None: not one the panel chooses).
pub fn vfo_label(v: h::Vfo) -> Option<&'static str> {
    Some(match v {
        h::VFO_A => "VFOA",
        h::VFO_B => "VFOB",
        h::VFO_MAIN => "Main",
        h::VFO_SUB => "Sub",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps() -> PanelCaps {
        PanelCaps {
            levels: vec![
                LevelCap { name: "AF", label: "AF gain", group: RX, kind: Kind::Frac, get: true, set: true,
                           min: 0.0, max: 1.0, step: 0.25, choices: vec![] },
                LevelCap { name: "PREAMP", label: "Preamp", group: RX, kind: Kind::Choice, get: true, set: true,
                           min: 0.0, max: 20.0, step: 0.0,
                           choices: vec![Choice { value: 0.0, label: "Off".into() }, Choice { value: 10.0, label: "10 dB".into() }] },
            ],
            funcs: vec![FuncCap { name: "NB", label: "Noise blanker", group: RX, get: true, set: true }],
            meters: vec![], rit_max_hz: 9999, xit_max_hz: 0, steps_hz: vec![10, 100], vfos: vec!["VFOA".into(), "VFOB".into()],
            vfo_toggle: false, read_vfo: true, read_rit: true, read_xit: false, read_step: true, read_ptt: true,
            modes: vec!["USB".into(), "PKTUSB".into()],
        }
    }

    #[test]
    fn controls_are_checked() {
        let c = caps();
        let l = |n: &str, x: f64| Control::Level(n.into(), x).check(&c);
        assert_eq!(l("AF", 0.6), Ok(Control::Level("AF".into(), 0.5)));
        assert_eq!(l("AF", 3.0), Ok(Control::Level("AF".into(), 1.0)));
        assert_eq!(l("PREAMP", 10.0), Ok(Control::Level("PREAMP".into(), 10.0)));
        assert!(l("PREAMP", 5.0).is_err());
        assert!(l("RF", 0.5).is_err());
        assert!(l("AF", f64::NAN).is_err());
        assert_eq!(Control::Func("NB".into(), true).check(&c), Ok(Control::Func("NB".into(), true)));
        assert!(Control::Func("NR".into(), true).check(&c).is_err());
        assert_eq!(Control::Rit(20000).check(&c), Ok(Control::Rit(9999)));
        assert!(Control::Xit(10).check(&c).is_err());
        assert_eq!(Control::Step(100).check(&c), Ok(Control::Step(100)));
        assert!(Control::Step(50).check(&c).is_err());
        assert_eq!(Control::Vfo("VFOB".into()).check(&c), Ok(Control::Vfo("VFOB".into())));
        assert!(Control::Vfo("Sub".into()).check(&c).is_err());
        assert!(Control::VfoToggle.check(&c).is_err());
        assert_eq!(Control::Mode("PKTUSB".into()).check(&c), Ok(Control::Mode("PKTUSB".into())));
        assert!(Control::Mode("CW".into()).check(&c).is_err());
        assert!(Control::Freq(14_105_000.0).check(&c).is_ok() && Control::Freq(-1.0).check(&c).is_err());
        assert!(Control::Level("AF".into(), 0.1).harmless() && !Control::Level("RF".into(), 0.1).harmless());
    }

    #[test]
    fn the_dummy_rig_offers_the_page() {
        if !h::available() {
            return;
        }
        let mut r = h::Rig::new(1).unwrap();
        r.open().unwrap();
        let c = PanelCaps::read(&r);
        for n in ["AF", "RF", "SQL", "PREAMP", "ATT", "AGC", "RFPOWER"] {
            assert!(c.level(n).is_some_and(|l| l.get && l.set), "{n}: {:?}", c.levels.iter().map(|l| l.name).collect::<Vec<_>>());
        }
        assert!(c.level("PREAMP").unwrap().choices.len() >= 2);
        assert!(!c.level("AGC").unwrap().choices.is_empty());
        assert!(c.meters.iter().any(|m| m.name == "STRENGTH" && !m.tx));
        assert!(c.meters.iter().any(|m| m.tx));
        assert!(c.func("NB").is_some());
        assert_eq!(c.vfos, vec!["VFOA".to_string(), "VFOB".to_string()]);
        assert!(c.read_vfo && !c.vfo_toggle);
        assert!(c.rit_max_hz > 0);
        assert!(!c.reads().is_empty());
    }

    #[test]
    fn the_ft897_offers_its_meters() {
        if !h::available() {
            return;
        }
        // Hamlib fills a rig's record at init: no port needed
        let c = PanelCaps::read(&h::Rig::new(1023).unwrap());
        let m: Vec<(&str, bool)> = c.meters.iter().map(|m| (m.name, m.tx)).collect();
        assert_eq!(m, vec![("STRENGTH", false), ("RFPOWER", true), ("SWR", true)]);
        assert_eq!(c.meters[2].kind, MeterKind::SwrFlag);
        assert!(c.level("RFPOWER").is_none());
        assert!(c.func("LOCK").is_some_and(|f| f.set && !f.get));
        // no VFO select or read: the A/B toggle; RIT set but not read
        assert!(c.vfos.is_empty() && c.vfo_toggle && !c.read_vfo, "{c:?}");
        assert!(c.rit_max_hz > 0 && !c.read_rit);
        assert_eq!(&c.modes[..3], &["USB", "LSB", "PKTUSB"]);
        // the data modes the Monitor offers, also where Hamlib's mode list has none (Icom)
        let ic = PanelCaps::read(&h::Rig::new(3081).unwrap());
        for m in ["USB", "PKTUSB", "FM", "PKTFM"] {
            assert!(ic.modes.iter().any(|x| x == m), "IC-9700 {m}: {:?}", ic.modes);
        }
        assert!(crate::hamlib::model_modes(3081).iter().all(|m| ic.modes.contains(m)), "{:?}", ic.modes);
        assert!(c.modes.iter().any(|m| m == "CW") && c.modes.iter().any(|m| m == "FM"), "{:?}", c.modes);
        assert!(!c.reads().iter().any(|r| matches!(r, Read::Vfo | Read::Rit | Read::Step)), "{:?}", c.reads());
    }
}
