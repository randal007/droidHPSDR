//! Devices the engine could not open at start (the sound card, the PTT or CAT port, a
//! Digirig, rigctld). The engine then runs degraded: the status port, the web interface, its
//! `/api` and the VARA host ports serve as usual, the modem neither transmits nor receives
//! (the host interface reports `MISSING SOUNDCARD` and answers CONNECT with `OK` +
//! `DISCONNECTED`), and each missing device is looked for again every few seconds; the engine
//! restarts on its own once they are all there.

use serde::Serialize;

/// One device the engine could not open.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Fault {
    /// `audio_input`, `audio_output`, `audio_monitor`, `audio_backend`, `trusdx`, `digirig`, `ptt` (serial,
    /// CM108, rigctld) or `rig` (Hamlib's CAT port).
    pub what: String,
    /// The device as configured: an audio device's name, a port, an address.
    pub device: String,
    /// Why it could not be opened (`not found` when it is not present).
    pub error: String,
    /// The Settings section that chooses it (`audio` or `ptt`).
    pub section: String,
    /// One line for a banner: what is missing and where to choose another.
    pub text: String,
}

impl Fault {
    pub fn new(what: &str, device: &str, error: &str) -> Fault {
        let section = match what {
            "audio_input" | "audio_output" | "audio_monitor" | "audio_backend" | "trusdx" => "audio",
            "digirig" => "audio",
            _ => "ptt",
        };
        let name = match what {
            "audio_input" => "Audio input",
            "audio_output" => "Audio output",
            "audio_monitor" => "Audio monitor",
            "audio_backend" => "Audio backend",
            "trusdx" => "(tr)uSDX port",
            "digirig" => "Digirig",
            "rig" => "Radio CAT port",
            _ => "PTT device",
        };
        let place = if section == "audio" { "Settings → Audio" } else { "Settings → PTT" };
        let dev = if device.is_empty() { String::new() } else { format!(" '{device}'") };
        Fault {
            what: what.into(),
            device: device.into(),
            error: error.into(),
            section: section.into(),
            text: format!("{name}{dev} {}: choose a device in {place}", if error == NOT_FOUND { "not found".to_string() } else { format!("failed: {error}") }),
        }
    }
}

/// The error of a device that is not present.
pub const NOT_FOUND: &str = "not found";

/// The faults as one log line.
pub fn summary(faults: &[Fault]) -> String {
    faults.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        let f = Fault::new("audio_input", "USB PnP Sound Device", NOT_FOUND);
        assert_eq!(f.text, "Audio input 'USB PnP Sound Device' not found: choose a device in Settings → Audio");
        assert_eq!(f.section, "audio");
        let f = Fault::new("ptt", "/dev/ttyUSB0", "permission denied");
        assert_eq!(f.text, "PTT device '/dev/ttyUSB0' failed: permission denied: choose a device in Settings → PTT");
        assert_eq!(Fault::new("rig", "usb:0403:6001", NOT_FOUND).section, "ptt");
    }
}
