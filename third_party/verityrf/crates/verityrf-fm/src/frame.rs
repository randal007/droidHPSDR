//! FM frame bodies.
//!
//! Data, short, start and broadcast frames: payload (when not full: a 0x14 terminator and
//! zero fill), a control byte (compressed, queue hint, last, full), a trailer (the lead report;
//! the start frame adds the offered level; with digipeaters a chain S/N byte), CRC-16.
//! The connect request (record 0, 39 bytes): a head byte (kind, hop, registered, wide), four
//! 8-byte call fields (source, via 1, via 2, target: 7 space-padded characters and an SSID
//! code), a zero, a flags byte (encryption, compression), a control byte, the chain S/N, CRC.

use crate::codec::{crc_ok, seal};
use crate::level::Record;

/// Marks the end of a payload shorter than the frame's room.
pub const TERMINATOR: u8 = 0x14;
/// Bytes of a connect request.
pub const CONNECT_LEN: usize = 39;

/// Byte positions in a connect request.
mod connect_at {
    /// The head byte ([`super::Head`]).
    pub const HEAD: usize = 0;
    /// The first of the four 8-byte call fields (source, via 1, via 2, target).
    pub const CALLS: usize = 1;
    /// Bytes of a call field.
    pub const CALL_LEN: usize = 8;
    /// The flags byte ([`super::Flags`]), after the call fields and a zero byte.
    pub const FLAGS: usize = 34;
    pub const CONTROL: usize = 35;
    pub const CHAIN_SNR: usize = 36;
}

/// A connect request's head byte: kind (bits 5-6), digipeater hops (bits 3-4), registered
/// (bit 2), wide (bit 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    kind: Kind,
    hop: u8,
    registered: bool,
    wide: bool,
}

impl Head {
    const fn byte(self) -> u8 {
        (self.kind as u8) << 5 | (self.hop & 3) << 3 | (self.registered as u8) << 2 | (self.wide as u8) << 1
    }

    fn from_byte(b: u8) -> Head {
        Head {
            kind: [Kind::Connect, Kind::AutoTune, Kind::Ping, Kind::Reply][usize::from((b >> 5) & 3)],
            hop: (b >> 3) & 3,
            registered: b & 4 != 0,
            wide: b & 2 != 0,
        }
    }
}

/// A connect request's flags byte: encrypted (bit 6), [`Flags::ALWAYS`] set, compression
/// (bits 1-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flags {
    encrypted: bool,
    /// 0 off, 1 TEXT, 2 FILES.
    compression: u8,
}

impl Flags {
    /// Set in every request.
    const ALWAYS: u8 = 0x08;
    /// Bit 7: carried unchanged when a received request is restamped.
    const KEPT: u8 = 0x80;

    const fn byte(self) -> u8 {
        (self.encrypted as u8) << 6 | Self::ALWAYS | (self.compression & 3) << 1
    }

    const fn from_byte(b: u8) -> Flags {
        Flags { encrypted: b & 0x40 != 0, compression: (b >> 1) & 3 }
    }
}

const fn overhead(r: Record, vias: bool) -> usize {
    match r {
        Record::CONNECT => 4,
        Record::BROADCAST => 3,
        Record::START => 5 + vias as usize,
        _ => 4 + vias as usize,
    }
}

/// Payload room of a frame of `frame_len` bytes.
pub const fn payload_len(r: Record, frame_len: usize, vias: bool) -> Option<usize> {
    frame_len.checked_sub(overhead(r, vias))
}

/// The control byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Control {
    pub compressed: bool,
    /// The sender's queue hint (0-7).
    pub hint: u8,
    pub last: bool,
    pub full: bool,
}

impl Control {
    pub const fn byte(self) -> u8 {
        ((self.compressed as u8) << 5) | ((self.hint & 7) << 2) | ((self.last as u8) << 1) | self.full as u8
    }

    pub const fn from_byte(b: u8) -> Self {
        Self { compressed: b & 0x20 != 0, hint: (b >> 2) & 7, last: b & 2 != 0, full: b & 1 != 0 }
    }
}

/// The bytes after the control byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trailer {
    /// The first lead-in row this station heard of the peer's last control frame (NO_LEAD_ROW:
    /// none).
    pub lead_report: u8,
    /// Start frame: the level the receiver may start the next turn at (0: none).
    pub level: u8,
    /// With digipeaters: the chain S/N byte.
    pub chain_snr: Option<u8>,
}

impl Trailer {
    fn from_bytes(r: Record, t: &[u8]) -> Self {
        match r {
            Record::BROADCAST => Trailer::default(),
            Record::START => Trailer { lead_report: t[0], level: t[1], chain_snr: t.get(2).copied() },
            _ => Trailer { lead_report: t[0], level: 0, chain_snr: t.get(1).copied() },
        }
    }

    fn write(self, r: Record, out: &mut Vec<u8>) {
        if r != Record::BROADCAST {
            out.push(self.lead_report);
            if r == Record::START {
                out.push(self.level);
            }
            out.extend(self.chain_snr);
        }
    }

    /// The trailer of a frame.
    pub fn read(r: Record, frame: &[u8], vias: bool) -> Option<Self> {
        let p = payload_len(r, frame.len(), vias)?;
        (r != Record::CONNECT).then(|| Self::from_bytes(r, &frame[p + 1..frame.len() - 2]))
    }

    /// `frame` with this trailer in place of its own, CRC renewed.
    pub fn restamp(self, r: Record, frame: &[u8]) -> Option<Vec<u8>> {
        let p = payload_len(r, frame.len(), self.chain_snr.is_some() && r != Record::BROADCAST)?;
        let mut out = frame[..=p].to_vec();
        self.write(r, &mut out);
        Some(seal(out))
    }
}

/// A parsed data frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFrame {
    pub data: Vec<u8>,
    pub control: Control,
    pub trailer: Trailer,
}

/// A data frame of `frame_len` bytes carrying as much of `data` as fits.
pub fn build_data(r: Record, frame_len: usize, data: &[u8], compressed: bool, hint: u8, last: bool,
                  trailer: Trailer) -> Vec<u8> {
    assert!(r != Record::CONNECT, "the connect request has its own layout");
    let vias = trailer.chain_snr.is_some() && r != Record::BROADCAST;
    let room = payload_len(r, frame_len, vias).expect("frame too short");
    let n = data.len().min(room);
    let full = n == room;
    let mut out = Vec::with_capacity(frame_len);
    out.extend_from_slice(&data[..n]);
    if !full {
        out.push(TERMINATOR);
        out.resize(room, 0);
    }
    out.push(Control { compressed, hint, last, full }.byte());
    trailer.write(r, &mut out);
    seal(out)
}

/// A CRC-good data frame's payload, control byte and trailer.
pub fn parse_data(r: Record, frame: &[u8], vias: bool) -> Option<DataFrame> {
    if r == Record::CONNECT {
        return None;
    }
    let p = payload_len(r, frame.len(), vias)?;
    if !crc_ok(frame) {
        return None;
    }
    let control = Control::from_byte(frame[p]);
    let n = if control.full { p } else { frame[..p].iter().rposition(|&b| b == TERMINATOR)? };
    let trailer = Trailer::from_bytes(r, &frame[p + 1..frame.len() - 2]);
    Some(DataFrame { data: frame[..n].to_vec(), control, trailer })
}

/// The SSID code of an SSID text (T, R, X, L or 0-15).
pub fn ssid_code(ssid: &str) -> Option<u8> {
    Some(match ssid {
        "T" => 0x10,
        "R" => 0x11,
        "X" => 0x12,
        "L" => 0x13,
        _ => ssid.parse().ok()?,
    })
}

pub fn with_ssid(base: String, code: u8) -> String {
    match code {
        0 => base,
        0x10 => base + "-T",
        0x11 => base + "-R",
        0x12 => base + "-X",
        0x13 => base + "-L",
        n => format!("{base}-{n}"),
    }
}

fn call_field(call: &str) -> Option<[u8; 8]> {
    let base = call.split('-').next().unwrap_or("").to_ascii_uppercase();
    if base.len() > 7 || !base.is_ascii() {
        return None;
    }
    let mut f = [b' '; 8];
    f[..base.len()].copy_from_slice(base.as_bytes());
    f[7] = call.split_once('-').map_or(Some(0), |(_, s)| ssid_code(s))?;
    Some(f)
}

fn read_call(f: &[u8]) -> String {
    if f[0] == 0 {
        return String::new();
    }
    let base: String = f[..7].iter().map(|&b| b as char).collect::<String>().trim_end().to_string();
    with_ssid(base, f[7])
}

/// Steps of the chain S/N byte per dB.
pub const CHAIN_SNR_STEPS_PER_DB: f64 = 7.0;
/// The highest S/N the chain S/N byte carries, in dB.
pub const CHAIN_SNR_MAX_DB: f64 = 35.0;

/// The chain S/N byte of an S/N in dB (at least 1).
pub fn snr_byte(snr_db: f64) -> u8 {
    ((snr_db.clamp(0.0, CHAIN_SNR_MAX_DB) * CHAIN_SNR_STEPS_PER_DB).round_ties_even() as u8).max(1)
}

/// The S/N in dB a chain S/N byte carries.
pub fn snr_of_byte(b: u8) -> f64 {
    b as f64 / CHAIN_SNR_STEPS_PER_DB
}

/// What a record-0 frame asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Connect = 0,
    AutoTune = 1,
    Ping = 2,
    Reply = 3,
}

/// A connect request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectFrame {
    pub kind: Kind,
    /// Digipeater hops taken so far.
    pub hop: u8,
    pub registered: bool,
    pub wide: bool,
    pub source: String,
    pub via1: String,
    pub via2: String,
    pub target: String,
    pub encrypted: bool,
    /// 0 off, 1 TEXT, 2 FILES.
    pub compression: u8,
    pub control: u8,
    pub chain_snr: u8,
}

impl ConnectFrame {
    pub fn connect(source: &str, target: &str, via1: &str, via2: &str, registered: bool, wide: bool) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            via1: via1.into(),
            via2: via2.into(),
            registered,
            wide,
            control: 0x07,
            ..Self::default()
        }
    }

    pub fn vias(&self) -> usize {
        usize::from(!self.via1.is_empty()) + usize::from(!self.via2.is_empty())
    }

    fn head(&self) -> u8 {
        Head { kind: self.kind, hop: self.hop, registered: self.registered, wide: self.wide }.byte()
    }

    fn flags(&self, compression: u8) -> u8 {
        Flags { encrypted: self.encrypted, compression }.byte()
    }

    /// The frame bytes (None: a call does not fit its field). An unregistered request
    /// carries no compression.
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let comp = if self.registered { self.compression } else { 0 };
        let mut f = vec![self.head()];
        for c in [&self.source, &self.via1, &self.via2, &self.target] {
            f.extend(call_field(c)?);
        }
        f.extend([0, self.flags(comp), self.control, self.chain_snr]);
        Some(seal(f))
    }

    /// `raw` (a received request) with this request's head, flags and chain S/N.
    pub fn restamp(&self, raw: &[u8]) -> Vec<u8> {
        use connect_at::*;
        let mut f = raw[..CONNECT_LEN - 2].to_vec();
        f[HEAD] = self.head();
        f[FLAGS] = self.flags(self.compression) | raw[FLAGS] & Flags::KEPT;
        f[CHAIN_SNR] = self.chain_snr;
        seal(f)
    }

    pub fn parse(f: &[u8]) -> Option<Self> {
        if f.len() != CONNECT_LEN || !crc_ok(f) {
            return None;
        }
        use connect_at::*;
        let call = |i: usize| read_call(&f[CALLS + CALL_LEN * i..CALLS + CALL_LEN * (i + 1)]);
        let head = Head::from_byte(f[HEAD]);
        let flags = Flags::from_byte(f[FLAGS]);
        Some(Self {
            kind: head.kind,
            hop: head.hop,
            registered: head.registered,
            wide: head.wide,
            source: call(0),
            via1: call(1),
            via2: call(2),
            target: call(3),
            encrypted: flags.encrypted,
            compression: flags.compression,
            control: f[CONTROL],
            chain_snr: f[CHAIN_SNR],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Bandwidth;

    #[test]
    fn connect_round_trip() {
        let c = ConnectFrame::connect("N0CALL-1", "N1CALL", "", "", true, true);
        let b = c.to_bytes().unwrap();
        assert_eq!(b.len(), CONNECT_LEN);
        let p = ConnectFrame::parse(&b).unwrap();
        assert_eq!(p.source, "N0CALL-1");
        assert_eq!(p.target, "N1CALL");
        assert!(p.wide && p.registered);
    }

    #[test]
    fn data_round_trip() {
        let r = Record::data(3);
        let n = Bandwidth::Narrow.params(r).frame_bytes();
        let t = Trailer { lead_report: 29, level: 0, chain_snr: None };
        let f = build_data(r, n, b"hello", false, 2, true, t);
        let d = parse_data(r, &f, false).unwrap();
        assert_eq!(d.data, b"hello");
        assert!(d.control.last && !d.control.full);
        assert_eq!(d.control.hint, 2);
        assert_eq!(d.trailer, t);
    }
}
