//! Audio device names on Android. The platform reports every built-in route under the
//! phone's own product name, so they are named here by their device type (and a built-in
//! microphone by its position): Speaker, Earpiece, Bottom microphone, Back microphone; USB and
//! Bluetooth devices by their own product name. Routes an app cannot use for a radio
//! (telephony, remote submix, echo reference, the speaker's safe path) are left out.

/// Android's `AudioDeviceInfo.TYPE_*` values.
pub mod types {
    pub const UNKNOWN: i32 = 0;
    pub const BUILTIN_EARPIECE: i32 = 1;
    pub const BUILTIN_SPEAKER: i32 = 2;
    pub const WIRED_HEADSET: i32 = 3;
    pub const WIRED_HEADPHONES: i32 = 4;
    pub const LINE_ANALOG: i32 = 5;
    pub const LINE_DIGITAL: i32 = 6;
    pub const BLUETOOTH_SCO: i32 = 7;
    pub const BLUETOOTH_A2DP: i32 = 8;
    pub const HDMI: i32 = 9;
    pub const HDMI_ARC: i32 = 10;
    pub const USB_DEVICE: i32 = 11;
    pub const USB_ACCESSORY: i32 = 12;
    pub const DOCK: i32 = 13;
    pub const FM: i32 = 14;
    pub const BUILTIN_MIC: i32 = 15;
    pub const FM_TUNER: i32 = 16;
    pub const TV_TUNER: i32 = 17;
    pub const TELEPHONY: i32 = 18;
    pub const AUX_LINE: i32 = 19;
    pub const IP: i32 = 20;
    pub const BUS: i32 = 21;
    pub const USB_HEADSET: i32 = 22;
    pub const HEARING_AID: i32 = 23;
    pub const BUILTIN_SPEAKER_SAFE: i32 = 24;
    pub const REMOTE_SUBMIX: i32 = 25;
    pub const BLE_HEADSET: i32 = 26;
    pub const BLE_SPEAKER: i32 = 27;
    pub const ECHO_REFERENCE: i32 = 28;
    pub const HDMI_EARC: i32 = 29;
    pub const BLE_BROADCAST: i32 = 30;
    pub const DOCK_ANALOG: i32 = 31;
}

/// The name of an Android audio device of type `kind` (a `TYPE_*` value; -1: a type the
/// platform library does not know), with `address` and `product` as the platform reports
/// them; `input`: a capture device. None: a route left out of the lists.
pub fn label(kind: i32, address: &str, product: &str, input: bool) -> Option<String> {
    use types::*;
    let own = |what: &str| {
        let p = product.trim();
        if p.is_empty() { what.to_string() } else { format!("{what}: {p}") }
    };
    Some(match kind {
        BUILTIN_MIC => match address.trim().to_ascii_lowercase().as_str() {
            "bottom" => "Bottom microphone".into(),
            "back" => "Back microphone".into(),
            "top" => "Top microphone".into(),
            "front" => "Front microphone".into(),
            "" => "Built-in microphone".into(),
            a => format!("Built-in microphone ({a})"),
        },
        BUILTIN_SPEAKER => "Speaker".into(),
        BUILTIN_EARPIECE => "Earpiece".into(),
        WIRED_HEADSET => if input { "Headset microphone".into() } else { "Headset".into() },
        WIRED_HEADPHONES => "Headphones".into(),
        LINE_ANALOG => "Line (analog)".into(),
        LINE_DIGITAL => "Line (digital)".into(),
        AUX_LINE => "Aux line".into(),
        USB_DEVICE | USB_HEADSET | USB_ACCESSORY => own("USB"),
        BLUETOOTH_SCO => own("Bluetooth"),
        BLUETOOTH_A2DP => format!("{} (media)", own("Bluetooth")),
        BLE_HEADSET | BLE_SPEAKER | BLE_BROADCAST => own("Bluetooth LE"),
        HEARING_AID => own("Hearing aid"),
        HDMI | HDMI_ARC | HDMI_EARC => "HDMI".into(),
        DOCK | DOCK_ANALOG => "Dock".into(),
        TELEPHONY | REMOTE_SUBMIX | BUILTIN_SPEAKER_SAFE | ECHO_REFERENCE | FM | FM_TUNER | TV_TUNER | BUS | IP
        | UNKNOWN => return None,
        _ => return None,
    })
}

/// Labels for a list of devices (`kind`, `address`, `product`, `input`), in order: None for
/// a route left out; a label that repeats gets " 2", " 3", … after it.
pub fn labels(devs: &[(i32, String, String, bool)]) -> Vec<Option<String>> {
    let mut seen: std::collections::HashMap<(bool, String), usize> = std::collections::HashMap::new();
    devs.iter().map(|(k, a, p, i)| {
        let l = label(*k, a, p, *i)?;
        let n = seen.entry((*i, l.clone())).or_insert(0);
        *n += 1;
        Some(if *n > 1 { format!("{l} {n}") } else { l })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::types::*;
    use super::*;

    #[test]
    fn pixel_8a_routes() {
        // a phone's route list, every built-in route under the phone's product name
        let p = "Pixel 8a".to_string();
        let devs = vec![
            (BUILTIN_EARPIECE, String::new(), p.clone(), false),
            (BUILTIN_SPEAKER, String::new(), p.clone(), false),
            (TELEPHONY, String::new(), p.clone(), false),
            (BUILTIN_SPEAKER_SAFE, String::new(), p.clone(), false),
            (BUILTIN_MIC, "bottom".into(), p.clone(), true),
            (TELEPHONY, String::new(), p.clone(), true),
            (BUILTIN_MIC, "back".into(), p.clone(), true),
            (REMOTE_SUBMIX, "0".into(), p.clone(), true),
            (-1, String::new(), p.clone(), true),
            (ECHO_REFERENCE, String::new(), p.clone(), true),
        ];
        let l: Vec<Option<String>> = labels(&devs);
        assert_eq!(l, vec![
            Some("Earpiece".into()), Some("Speaker".into()), None, None,
            Some("Bottom microphone".into()), None, Some("Back microphone".into()), None, None, None,
        ]);
    }

    #[test]
    fn external_devices() {
        assert_eq!(label(USB_DEVICE, "card=1;device=0", "USB Audio Device", true).unwrap(), "USB: USB Audio Device");
        assert_eq!(label(USB_HEADSET, "", "", false).unwrap(), "USB");
        assert_eq!(label(BLUETOOTH_SCO, "00:11", "Headset X", true).unwrap(), "Bluetooth: Headset X");
        assert_eq!(label(BLUETOOTH_A2DP, "", "Speaker Y", false).unwrap(), "Bluetooth: Speaker Y (media)");
        assert_eq!(label(WIRED_HEADSET, "", "x", true).unwrap(), "Headset microphone");
        assert_eq!(label(WIRED_HEADSET, "", "x", false).unwrap(), "Headset");
        assert_eq!(label(BUILTIN_MIC, "", "x", true).unwrap(), "Built-in microphone");
        assert_eq!(label(BUILTIN_MIC, "Left", "x", true).unwrap(), "Built-in microphone (left)");
        // two identical USB cards, and the same name on both sides
        let devs = vec![
            (USB_DEVICE, String::new(), "CM108".to_string(), true),
            (USB_DEVICE, String::new(), "CM108".to_string(), true),
            (USB_DEVICE, String::new(), "CM108".to_string(), false),
        ];
        assert_eq!(labels(&devs), vec![Some("USB: CM108".into()), Some("USB: CM108 2".into()), Some("USB: CM108".into())]);
    }
}
