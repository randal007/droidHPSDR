//! The host protocol's fixed parts: the VERSION line, the BITRATE table, call validity, the
//! line codec (latin-1, CR-terminated lines; CR or LF ends a client line), and the host's
//! timing constants.

/// The VARA HF host protocol version this modem implements, reported as the third word of the
/// VERSION answer in HF mode.
pub const HF_PROTOCOL_VERSION: &str = "4.9.1";
/// The VARA FM host protocol version this modem implements, reported as the third word of the
/// VERSION answer in FM mode.
pub const FM_PROTOCOL_VERSION: &str = "4.4.1";

/// The answer to `VERSION` in the current mode (`fm`): `VERSION VerityRF HF v4.9.1` or
/// `VERSION VerityRF FM v4.4.1`, the product name, the mode and the host protocol version it
/// implements. The product's own version is not part of it.
pub fn version_answer(fm: bool) -> String {
    if fm {
        format!("VERSION VerityRF FM v{FM_PROTOCOL_VERSION}")
    } else {
        format!("VERSION VerityRF HF v{HF_PROTOCOL_VERSION}")
    }
}
/// The sample rate of everything sent and heard, Hz.
pub const RATE: u32 = verityrf_audio::RATE;

/// s after this station's burst ends for a reply to start.
pub const ONSET_WAIT: f64 = 1.0;
/// s after a data frame (the caller polls when no answer started by then).
pub const DATA_WAIT: f64 = 1.4;
/// s after an f0 poll for the answer to start.
pub const REQUEST_WAIT: f64 = 1.8;
/// s from the end of an unanswered connect request to the next attempt (WINLINK SESSION).
pub const CALL_WAIT: f64 = 1.27;
/// The caller's reply windows after a connect request are counted in ticks of 1/750 s.
const REPLY_TICKS_PER_S: f64 = 750.0;
/// Ticks of the reply window after a connect request.
const REQUEST_REPLY_TICKS: f64 = 438.0;
/// Ticks of that window with P2P SESSION or CHAT ON.
const REQUEST_REPLY_P2P_TICKS: f64 = 850.0;
/// s after a connect request's end within which the caller takes the answer's start
/// (P2P SESSION / CHAT ON add `P2P_EXTRA`).
pub const REQUEST_REPLY: f64 = REQUEST_REPLY_TICKS / REPLY_TICKS_PER_S;
/// s P2P SESSION / CHAT ON add to the reply window after a request.
pub const P2P_EXTRA: f64 = (REQUEST_REPLY_P2P_TICKS - REQUEST_REPLY_TICKS) / REPLY_TICKS_PER_S;
/// s between a KISS frame's persistence draws.
pub const PERSIST_SLOT: f64 = 0.2;
/// The KISS p-persistence.
pub const PERSISTENCE: f64 = 0.4;
/// s after the busy detector clears before a KISS frame may go at 500 Hz.
pub const PERSIST_HOLD: f64 = 2.0;
/// s without input samples: MISSING SOUNDCARD.
pub const AUDIO_STALL: f64 = 3.0;
/// The gap from the other station's burst end at this station's input to its answer on the air.
pub const LISTENER_TURNAROUND: f64 = 0.115;
pub const CALLER_TURNAROUND: f64 = 0.115;
pub const REPLY_MAX: f64 = 1.3;
/// s from DISCONNECTED to BUSY OFF when the other side closed the link.
pub const BUSY_OFF_HEARD: f64 = 1.34;
/// s after MYCALL to its REGISTERED line.
pub const REGISTER_DELAY: f64 = 5.0;
/// s between IAMALIVE lines.
pub const ALIVE_EVERY: f64 = 60.0;
/// Delivery delays of received data (caller's turn / listener's, after PTT ON).
pub const DELIVER_CALLER: f64 = 0.15;
pub const DELIVER_LISTENER: f64 = 0.1;

/// The BITRATE figures per bandwidth and level (bps).
pub fn bps(bw: u32, level: u32) -> u32 {
    const B2300: [u32; 16] = [18, 41, 82, 175, 270, 363, 549, 735, 922, 2011, 2682, 3219, 4025,
                              4830, 5872, 7050];
    const B500: [u32; 13] = [18, 41, 61, 88, 177, 270, 441, 588, 705, 884, 1060, 1286, 1543];
    const B2750: [u32; 17] = [18, 41, 82, 175, 270, 363, 549, 735, 922, 1203, 2423, 3230, 3875,
                              4848, 5817, 7074, 8489];
    let t: &[u32] = match bw {
        500 => &B500,
        2750 => &B2750,
        _ => &B2300,
    };
    if level == 0 {
        return 0;
    }
    t.get(level as usize - 1).copied().unwrap_or(0)
}

/// `BITRATE (L)  N bps TX|RX` (two spaces).
pub fn bitrate(level: u32, bw: u32, way: &str) -> String {
    format!("BITRATE ({level})  {} bps {way}", bps(bw, level))
}

/// Command whitespace: the characters a command line's words are separated by and its ends
/// trimmed of. Of latin-1: TAB, LF, VT, FF, CR, the separators FS, GS, RS and US (0x1C-0x1F),
/// space, NEL (0x85) and no-break space (0xA0).
pub fn is_command_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\x1c' | '\x1d' | '\x1e' | '\x1f' | ' '
                | '\u{85}' | '\u{a0}')
}

/// Upper-cased words of a command line, split on runs of [`is_command_space`].
pub fn upper_words(text: &str) -> Vec<String> {
    text.to_uppercase().split(is_command_space).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A latin-1 byte line as text.
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// Lines as one write: each ends in CR (latin-1; anything outside it as '?').
pub fn encode_lines(lines: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in lines {
        out.extend(l.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }));
        out.push(b'\r');
    }
    out
}

/// Splits the command stream into lines: CR or LF ends one, each line is trimmed of
/// [`is_command_space`], and lines left empty are dropped.
#[derive(Default)]
pub struct LineReader {
    buf: Vec<u8>,
}

impl LineReader {
    pub fn feed(&mut self, data: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        while let Some(i) = self.buf.iter().position(|&b| b == b'\r' || b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            let text = latin1(&line[..i]);
            let t = text.trim_matches(is_command_space);
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
        out
    }
}

/// A valid call: 3-7 of A-Z/0-9 with a digit, optional -1..-15, -T or -R.
pub fn valid_call(c: &str) -> bool {
    let (base, ssid) = match c.find('-') {
        Some(i) => (&c[..i], Some(&c[i + 1..])),
        None => (c, None),
    };
    let base_ok = (3..=7).contains(&base.len())
        && base.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let ssid_ok = match ssid {
        None => true,
        Some("T") | Some("R") => true,
        Some(s) => {
            !s.is_empty() && s.len() <= 2 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u32>().map(|v| (1..=15).contains(&v)).unwrap_or(false)
        }
    };
    base_ok && ssid_ok && base.bytes().any(|b| b.is_ascii_digit())
}

/// A command's numeric argument, truncated toward zero (None: not a number).
///
/// The argument, trimmed of [`is_command_space`], is a decimal number:
/// `[+|-] (digits [. [digits]] | . digits) [(e|E) [+|-] digits]`, digits being ASCII 0-9.
/// Single underscores may stand between any two of its characters (they are ignored); an
/// underscore at either end or next to another is not a number. A value too large for an i64
/// saturates.
pub fn parse_number(s: &str) -> Option<i64> {
    let t = s.trim_matches(is_command_space);
    if t.starts_with('_') || t.ends_with('_') || t.contains("__") {
        return None;
    }
    let n: Vec<u8> = t.bytes().filter(|&b| b != b'_').collect();
    let digits = |i: &mut usize| {
        let at = *i;
        while n.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - at
    };
    let mut i = 0;
    if matches!(n.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let mut mantissa = digits(&mut i);
    if n.get(i) == Some(&b'.') {
        i += 1;
        mantissa += digits(&mut i);
    }
    if mantissa == 0 {
        return None;
    }
    if matches!(n.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(n.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return None;
        }
    }
    if i != n.len() {
        return None;
    }
    let v: f64 = std::str::from_utf8(&n).ok()?.parse().ok()?;
    Some(v.trunc() as i64)
}

/// The family (0-2) of a named control burst ('listener f1 m21' -> 1).
pub fn family_of(name: &str) -> Option<u32> {
    let p: Vec<&str> = name.split_whitespace().collect();
    if p.len() >= 2 && p[1].starts_with('f') && p[1].len() > 1 && p[1][1..].bytes().all(|b| b.is_ascii_digit()) {
        return p[1][1..].parse().ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let mut r = LineReader::default();
        assert_eq!(r.feed(b"VERSION\r\nMYC"), vec!["VERSION"]);
        assert_eq!(r.feed(b"ALL N0CALL\r\r  \n LISTEN ON \n"), vec!["MYCALL N0CALL", "LISTEN ON"]);
        assert_eq!(encode_lines(&["OK".into(), "PTT ON".into()]), b"OK\rPTT ON\r");
    }

    #[test]
    fn words() {
        assert_eq!(upper_words("cOnNeCt  n0call\x1fn1call"), vec!["CONNECT", "N0CALL", "N1CALL"]);
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_number("2.7"), Some(2));
        assert_eq!(parse_number("-0.5"), Some(0));
        assert_eq!(parse_number("-5"), Some(-5));
        assert_eq!(parse_number("abc"), None);
        assert_eq!(parse_number("1e2"), Some(100));
        assert_eq!(parse_number("?"), None);
        for (s, v) in [(" +3 ", Some(3)), ("1_0", Some(10)), ("1_.5", Some(1)), ("-_5", Some(-5)), (".5", Some(0)),
                       ("5.", Some(5)), ("1E+2", Some(100)), ("1e400", Some(i64::MAX)), ("_1", None), ("1_", None),
                       ("1__0", None), ("inf", None), ("nan", None), ("-infinity", None), (".", None), ("e5", None),
                       ("1e", None), ("1.2.3", None), ("+-1", None), ("", None), ("0x10", None)] {
            assert_eq!(parse_number(s), v, "{s:?}");
        }
    }

    /// The `VERSION` answer is `VERSION <product> <type> v<protocol version>`: exactly three
    /// words after VERSION. Clients read the second as the modem type (HF or FM) and the third as
    /// the host protocol version, and compare that with the lowest version they accept; another
    /// shape makes them refuse the link.
    #[test]
    fn version_answer_is_product_type_and_protocol_version() {
        assert_eq!(version_answer(false), "VERSION VerityRF HF v4.9.1");
        assert_eq!(version_answer(true), "VERSION VerityRF FM v4.4.1");
        for (fm, ty, v) in [(false, "HF", HF_PROTOCOL_VERSION), (true, "FM", FM_PROTOCOL_VERSION)] {
            let a = version_answer(fm);
            let w: Vec<&str> = a.split(' ').collect();
            assert_eq!(w, ["VERSION", "VerityRF", ty, &format!("v{v}")], "{a:?}");
            let parts: Vec<&str> = v.split('.').collect();
            assert_eq!(parts.len(), 3, "{v}");
            assert!(parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())), "{v}");
        }
    }

    #[test]
    fn reply_windows() {
        assert_eq!(REQUEST_REPLY, 0.584);
        assert_eq!(P2P_EXTRA, 0.5493333333333333);
    }

    #[test]
    fn bitrate_lines() {
        assert_eq!(bitrate(16, 2300, "TX"), "BITRATE (16)  7050 bps TX");
        assert_eq!(bitrate(14, 500, "RX"), "BITRATE (14)  0 bps RX");
        assert_eq!(family_of("listener f1 m21"), Some(1));
        assert_eq!(family_of("response x"), None);
    }
}
