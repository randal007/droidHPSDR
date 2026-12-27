//! A Digirig sound card's mixer set to the levels a modem wants: the output ("Speaker") at
//! [`SPEAKER_DB`], the microphone capture at [`CAPTURE_DB`], the card's "Auto Gain Control"
//! off and the microphone's monitor (its playback path to the output) muted. Levels are chosen
//! by dB, the step closest to the target, since CM108-family cards differ in their steps and
//! ranges.
//!
//! Linux: the ALSA card's simple mixer controls. Windows: the master volume and mute of the
//! card's output and input endpoints, within each endpoint's range (an endpoint has no AGC or
//! monitor control: those are left as they are). Other platforms: nothing is set.

use crate::digirig::Digirig;

/// The output level, dB.
pub const SPEAKER_DB: f64 = -20.0;
/// The microphone capture level, dB.
pub const CAPTURE_DB: f64 = 9.0;

/// The step in `lo..=hi` whose level (`db_of`, dB) is closest to `target`, with that level; the
/// lower step on a tie. None when no step has a level.
pub fn closest_step(lo: i64, hi: i64, target: f64, db_of: impl Fn(i64) -> Option<f64>) -> Option<(i64, f64)> {
    let mut best: Option<(i64, f64)> = None;
    for v in lo..=hi {
        let Some(db) = db_of(v) else { continue };
        if best.is_none_or(|(_, b)| (db - target).abs() < (b - target).abs()) {
            best = Some((v, db));
        }
    }
    best
}

/// The level closest to `target` of a volume that runs from `min` to `max` dB in steps of
/// `inc` dB (`inc` ≤ 0: any level in the range).
pub fn closest_level(min: f64, max: f64, inc: f64, target: f64) -> f64 {
    let (min, max) = if min <= max { (min, max) } else { (max, min) };
    let t = target.clamp(min, max);
    if inc <= 0.0 || !inc.is_finite() {
        return t;
    }
    let top = ((max - min) / inc + 1e-9).floor();
    min + ((t - min) / inc).round().clamp(0.0, top) * inc
}

/// A mixer control's direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    Playback,
    Capture,
}

impl Dir {
    fn word(self) -> &'static str {
        match self {
            Dir::Playback => "playback",
            Dir::Capture => "capture",
        }
    }
}

/// A sound card's mixer, as [`apply`] sets it.
pub trait Mixer {
    /// Sets control `name`'s `dir` volume to its step closest to `db`: Ok(Some(the level set,
    /// dB)), Ok(None) when the card has no such volume.
    fn volume(&mut self, name: &str, dir: Dir, db: f64) -> Result<Option<f64>, String>;
    /// Sets control `name`'s `dir` switch (on: unmuted / enabled): Ok(false) when the card has
    /// no such switch.
    fn switch(&mut self, name: &str, dir: Dir, on: bool) -> Result<bool, String>;
}

/// What [`apply`] did.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Applied {
    /// The settings made, e.g. `Speaker playback -19.9 dB`.
    pub set: Vec<String>,
    /// The controls the card does not have.
    pub missing: Vec<String>,
    /// The settings that failed, with the reason.
    pub failed: Vec<String>,
}

impl Applied {
    /// One line: what was set, what the card lacks, what failed.
    pub fn describe(&self) -> String {
        let mut s = if self.set.is_empty() { "nothing set".to_string() } else { self.set.join(", ") };
        if !self.missing.is_empty() {
            s.push_str(&format!("; not on this card: {}", self.missing.join(", ")));
        }
        if !self.failed.is_empty() {
            s.push_str(&format!("; failed: {}", self.failed.join(", ")));
        }
        s
    }
}

/// Sets the Digirig levels on `m`: "Speaker" playback at [`SPEAKER_DB`] and on, "Mic" capture
/// at [`CAPTURE_DB`] and on, "Auto Gain Control" off, "Mic" playback (the monitor) off. A
/// control the card lacks or that fails is noted and the rest still set.
pub fn apply(m: &mut dyn Mixer) -> Applied {
    let mut a = Applied::default();
    for (name, dir, db) in [("Speaker", Dir::Playback, SPEAKER_DB), ("Mic", Dir::Capture, CAPTURE_DB)] {
        let what = format!("{name} {}", dir.word());
        match m.volume(name, dir, db) {
            Ok(Some(got)) => a.set.push(format!("{what} {got:.1} dB")),
            Ok(None) => a.missing.push(format!("{what} volume")),
            Err(e) => a.failed.push(format!("{what} volume: {e}")),
        }
        match m.switch(name, dir, true) {
            Ok(true) => a.set.push(format!("{what} on")),
            Ok(false) => {}
            Err(e) => a.failed.push(format!("{what} switch: {e}")),
        }
    }
    // the AGC is a capture switch on some drivers, a playback switch on others
    let agc = "Auto Gain Control";
    match m.switch(agc, Dir::Capture, false).and_then(|c| if c { Ok(true) } else { m.switch(agc, Dir::Playback, false) }) {
        Ok(true) => a.set.push(format!("{agc} off")),
        Ok(false) => a.missing.push(agc.into()),
        Err(e) => a.failed.push(format!("{agc}: {e}")),
    }
    match m.switch("Mic", Dir::Playback, false) {
        Ok(true) => a.set.push("Mic playback (monitor) off".into()),
        Ok(false) => a.missing.push("Mic playback (monitor) switch".into()),
        Err(e) => a.failed.push(format!("Mic playback (monitor) switch: {e}")),
    }
    a
}

/// Sets the Digirig levels on the sound card of `d`. Err: the mixer could not be opened (or
/// this platform has none here); Ok with `failed` entries: some settings failed.
pub fn set(d: &Digirig) -> Result<Applied, String> {
    if d.mixer.is_empty() {
        return Err("no mixer known for its sound card".into());
    }
    open_and_apply(&d.mixer)
}

#[cfg(all(target_os = "linux", feature = "cpal"))]
fn open_and_apply(mixer: &[String]) -> Result<Applied, String> {
    let mut m = alsa_mixer::Alsa::open(&mixer[0])?;
    Ok(apply(&mut m))
}

#[cfg(windows)]
fn open_and_apply(mixer: &[String]) -> Result<Applied, String> {
    let (out, inp) = match mixer {
        [o, i, ..] => (o.clone(), i.clone()),
        _ => return Err("its output and input endpoints are not both known".into()),
    };
    // COM is set up on a thread of its own, leaving the caller's apartment as it is
    std::thread::spawn(move || {
        let mut m = endpoints::Endpoints::open(&out, &inp)?;
        let a = apply(&mut m);
        log::debug!("Digirig levels: Windows endpoints have no Auto Gain Control or monitor control; left as they are");
        Ok(a)
    }).join().map_err(|_| "the endpoint thread panicked".to_string())?
}

#[cfg(not(any(all(target_os = "linux", feature = "cpal"), windows)))]
fn open_and_apply(_mixer: &[String]) -> Result<Applied, String> {
    Err("this platform's sound card mixer is not set here".into())
}

#[cfg(all(target_os = "linux", feature = "cpal"))]
mod alsa_mixer {
    use super::{closest_step, Dir, Mixer};
    use alsa::mixer::{Selem, SelemId};

    /// An ALSA card's simple mixer.
    pub struct Alsa {
        m: alsa::mixer::Mixer,
    }

    impl Alsa {
        /// Opens the mixer of `name` (hw:CARD=ID).
        pub fn open(name: &str) -> Result<Self, String> {
            alsa::mixer::Mixer::new(name, false).map(|m| Self { m }).map_err(|e| format!("ALSA mixer {name}: {e}"))
        }

        fn selem(&self, name: &str) -> Option<Selem<'_>> {
            self.m.find_selem(&SelemId::new(name, 0))
        }
    }

    impl Mixer for Alsa {
        fn volume(&mut self, name: &str, dir: Dir, db: f64) -> Result<Option<f64>, String> {
            let Some(s) = self.selem(name) else { return Ok(None) };
            let (has, (lo, hi)) = match dir {
                Dir::Playback => (s.has_playback_volume(), s.get_playback_volume_range()),
                Dir::Capture => (s.has_capture_volume(), s.get_capture_volume_range()),
            };
            if !has {
                return Ok(None);
            }
            let ask = |v: i64| match dir {
                Dir::Playback => s.ask_playback_vol_db(v),
                Dir::Capture => s.ask_capture_vol_db(v),
            }.ok().map(|mb| mb.0 as f64 / 100.0);
            let (v, got) = closest_step(lo, hi, db, ask).ok_or("no dB scale")?;
            match dir {
                Dir::Playback => s.set_playback_volume_all(v),
                Dir::Capture => s.set_capture_volume_all(v),
            }.map_err(|e| e.to_string())?;
            Ok(Some(got))
        }

        fn switch(&mut self, name: &str, dir: Dir, on: bool) -> Result<bool, String> {
            let Some(s) = self.selem(name) else { return Ok(false) };
            match dir {
                Dir::Playback if s.has_playback_switch() => s.set_playback_switch_all(on as i32),
                Dir::Capture if s.has_capture_switch() => s.set_capture_switch_all(on as i32),
                _ => return Ok(false),
            }.map_err(|e| e.to_string())?;
            Ok(true)
        }
    }
}

#[cfg(windows)]
mod endpoints {
    use super::{closest_level, Dir, Mixer};
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eAll, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

    /// The output and input endpoints' volumes ("Speaker" is the output, "Mic" capture the
    /// input).
    pub struct Endpoints {
        out: Option<IAudioEndpointVolume>,
        inp: Option<IAudioEndpointVolume>,
        com: bool,
    }

    impl Drop for Endpoints {
        fn drop(&mut self) {
            self.out = None;
            self.inp = None;
            if self.com {
                // SAFETY: paired with the successful CoInitializeEx in `open` on this thread
                unsafe { CoUninitialize() };
            }
        }
    }

    impl Endpoints {
        /// The endpoints whose IDs end `out` and `inp` (the IDs as the device tree has them,
        /// `{0.0.0.00000000}.{GUID}`; compared without case).
        pub fn open(out: &str, inp: &str) -> Result<Self, String> {
            // SAFETY: COM calls on this thread with interfaces released before CoUninitialize
            unsafe {
                let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                let mut me = Self { out: None, inp: None, com };
                let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("audio endpoints: {e}"))?;
                let all = e.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE).map_err(|e| format!("audio endpoints: {e}"))?;
                for i in 0..all.GetCount().unwrap_or(0) {
                    let Ok(dev) = all.Item(i) else { continue };
                    let Ok(p) = dev.GetId() else { continue };
                    let id = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    let slot = if id.eq_ignore_ascii_case(out) {
                        &mut me.out
                    } else if id.eq_ignore_ascii_case(inp) {
                        &mut me.inp
                    } else {
                        continue;
                    };
                    *slot = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
                }
                if me.out.is_none() && me.inp.is_none() {
                    return Err("its audio endpoints were not found".into());
                }
                Ok(me)
            }
        }

        fn of(&self, name: &str, dir: Dir) -> Option<&IAudioEndpointVolume> {
            match (name, dir) {
                ("Speaker", Dir::Playback) => self.out.as_ref(),
                ("Mic", Dir::Capture) => self.inp.as_ref(),
                _ => None,
            }
        }
    }

    impl Mixer for Endpoints {
        fn volume(&mut self, name: &str, dir: Dir, db: f64) -> Result<Option<f64>, String> {
            let Some(v) = self.of(name, dir) else { return Ok(None) };
            let (mut lo, mut hi, mut inc) = (0f32, 0f32, 0f32);
            // SAFETY: the three outputs are written by the call
            unsafe { v.GetVolumeRange(&mut lo, &mut hi, &mut inc) }.map_err(|e| e.to_string())?;
            let got = closest_level(lo as f64, hi as f64, inc as f64, db);
            // SAFETY: a null event context is allowed
            unsafe { v.SetMasterVolumeLevel(got as f32, std::ptr::null()) }.map_err(|e| e.to_string())?;
            Ok(Some(got))
        }

        fn switch(&mut self, name: &str, dir: Dir, on: bool) -> Result<bool, String> {
            let Some(v) = self.of(name, dir) else { return Ok(false) };
            // SAFETY: a null event context is allowed
            unsafe { v.SetMute(BOOL::from(!on), std::ptr::null()) }.map_err(|e| e.to_string())?;
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A CM108 on ALSA: Speaker 0-151 from -28.37 dB in 0.1875 dB steps, Mic capture 0-16 from
    /// -12.81 dB in 1.3594 dB steps.
    fn speaker_db(v: i64) -> Option<f64> {
        Some(-28.37 + v as f64 * 0.1875)
    }

    fn mic_db(v: i64) -> Option<f64> {
        Some(-12.81 + v as f64 * 1.3594)
    }

    #[test]
    fn closest_step_by_db() {
        let (v, db) = closest_step(0, 151, SPEAKER_DB, speaker_db).unwrap();
        assert_eq!(v, 45);
        assert!((db - -19.93).abs() < 0.01, "{db}");
        let (v, db) = closest_step(0, 16, CAPTURE_DB, mic_db).unwrap();
        assert_eq!(v, 16);
        assert!((db - 8.94).abs() < 0.01, "{db}");
        // a coarser variant: 0-30 from -20 dB in 1.5 dB steps → +9.5 (step 19) beats +8.0 (18)
        assert_eq!(closest_step(0, 30, 9.0, |v| Some(-20.0 + v as f64 * 1.5)).unwrap().0, 19);
        // a target off the range takes the end
        assert_eq!(closest_step(0, 10, 40.0, |v| Some(v as f64)).unwrap().0, 10);
        assert_eq!(closest_step(0, 10, -40.0, |v| Some(v as f64)).unwrap().0, 0);
        // steps without a level are passed over; none at all: None
        assert_eq!(closest_step(0, 10, 3.0, |v| (v != 3).then_some(v as f64)).unwrap().0, 2);
        assert_eq!(closest_step(0, 10, 3.0, |_| None), None);
        // a tie takes the lower step
        assert_eq!(closest_step(0, 2, 1.0, |v| Some(v as f64 * 2.0)).unwrap().0, 0);
    }

    #[test]
    fn closest_level_in_a_range() {
        assert_eq!(closest_level(-65.25, 0.0, 0.03125, -20.0), -20.0);
        assert_eq!(closest_level(-46.0, 0.0, 1.5, -20.0), -20.5);
        assert_eq!(closest_level(0.0, 23.0, 1.0, 9.0), 9.0);
        assert_eq!(closest_level(-10.0, 5.0, 1.0, 9.0), 5.0);
        assert_eq!(closest_level(12.0, 30.0, 1.0, 9.0), 12.0);
        assert_eq!(closest_level(-10.0, 0.0, 0.0, -3.3), -3.3);
        // the top of a range that is not a whole number of steps
        assert_eq!(closest_level(0.0, 10.0, 3.0, 10.0), 9.0);
    }

    /// A mixer that holds named controls in memory.
    #[derive(Default)]
    struct Fake {
        /// (name, dir) → (step levels in dB, the step set)
        vols: HashMap<(String, Dir), (Vec<f64>, Option<usize>)>,
        /// (name, dir) → switch
        sws: HashMap<(String, Dir), Option<bool>>,
        broken: Option<String>,
    }

    impl Fake {
        fn cm108() -> Self {
            let mut f = Fake::default();
            f.vols.insert(("Speaker".into(), Dir::Playback), ((0..=151).map(|v| speaker_db(v).unwrap()).collect(), None));
            f.vols.insert(("Mic".into(), Dir::Capture), ((0..=16).map(|v| mic_db(v).unwrap()).collect(), None));
            f.vols.insert(("Mic".into(), Dir::Playback), ((0..=31).map(|v| v as f64 - 31.0).collect(), None));
            for (n, d) in [("Speaker", Dir::Playback), ("Mic", Dir::Capture), ("Mic", Dir::Playback), ("Auto Gain Control", Dir::Playback)] {
                f.sws.insert((n.into(), d), None);
            }
            f
        }
    }

    impl Mixer for Fake {
        fn volume(&mut self, name: &str, dir: Dir, db: f64) -> Result<Option<f64>, String> {
            if self.broken.as_deref() == Some(name) {
                return Err("I/O error".into());
            }
            let Some((steps, set)) = self.vols.get_mut(&(name.to_string(), dir)) else { return Ok(None) };
            let (v, got) = closest_step(0, steps.len() as i64 - 1, db, |v| steps.get(v as usize).copied()).unwrap();
            *set = Some(v as usize);
            Ok(Some(got))
        }

        fn switch(&mut self, name: &str, dir: Dir, on: bool) -> Result<bool, String> {
            if self.broken.as_deref() == Some(name) {
                return Err("I/O error".into());
            }
            let Some(s) = self.sws.get_mut(&(name.to_string(), dir)) else { return Ok(false) };
            *s = Some(on);
            Ok(true)
        }
    }

    #[test]
    fn applies_the_levels_to_a_cm108() {
        let mut f = Fake::cm108();
        let a = apply(&mut f);
        assert!(a.missing.is_empty() && a.failed.is_empty(), "{a:?}");
        assert_eq!(f.vols[&("Speaker".into(), Dir::Playback)].1, Some(45));
        assert_eq!(f.vols[&("Mic".into(), Dir::Capture)].1, Some(16));
        // the monitor's volume is left; its switch is off
        assert_eq!(f.vols[&("Mic".into(), Dir::Playback)].1, None);
        assert_eq!(f.sws[&("Mic".into(), Dir::Playback)], Some(false));
        assert_eq!(f.sws[&("Mic".into(), Dir::Capture)], Some(true));
        assert_eq!(f.sws[&("Speaker".into(), Dir::Playback)], Some(true));
        assert_eq!(f.sws[&("Auto Gain Control".into(), Dir::Playback)], Some(false));
        assert_eq!(a.describe(), "Speaker playback -19.9 dB, Speaker playback on, Mic capture 8.9 dB, Mic capture on, \
                                  Auto Gain Control off, Mic playback (monitor) off");
    }

    #[test]
    fn agc_as_a_capture_switch() {
        let mut f = Fake::cm108();
        f.sws.remove(&("Auto Gain Control".into(), Dir::Playback));
        f.sws.insert(("Auto Gain Control".into(), Dir::Capture), Some(true));
        let a = apply(&mut f);
        assert_eq!(f.sws[&("Auto Gain Control".into(), Dir::Capture)], Some(false));
        assert!(a.missing.is_empty(), "{a:?}");
    }

    #[test]
    fn missing_and_failing_controls_are_noted_and_the_rest_set() {
        let mut f = Fake::default();
        let a = apply(&mut f);
        assert!(a.set.is_empty() && a.failed.is_empty());
        assert_eq!(a.missing, ["Speaker playback volume", "Mic capture volume", "Auto Gain Control", "Mic playback (monitor) switch"]);
        assert!(a.describe().starts_with("nothing set; not on this card: Speaker playback volume"));
        let mut f = Fake::cm108();
        f.broken = Some("Speaker".into());
        let a = apply(&mut f);
        assert_eq!(a.failed, ["Speaker playback volume: I/O error", "Speaker playback switch: I/O error"]);
        assert_eq!(f.vols[&("Mic".into(), Dir::Capture)].1, Some(16));
        assert_eq!(f.sws[&("Auto Gain Control".into(), Dir::Playback)], Some(false));
    }

    #[test]
    fn a_digirig_without_a_mixer_is_an_error() {
        let d = Digirig::default();
        assert!(set(&d).unwrap_err().contains("no mixer"));
    }
}
