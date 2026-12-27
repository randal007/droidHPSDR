//! KISS broadcasts on FM: a KISS air message (its header byte, then the packed frame) cut into
//! up to ten broadcast frames (record 16). Every fragment opens with the header byte (bit 7:
//! more follow); the first of several adds a byte of the fragment count minus two and the top
//! five bits of the message's CRC-16 high byte.

use vara_dsp::fec::crc16_genibus;

use crate::frame::{build_data, parse_data, payload_len, Trailer};
use crate::level::{Bandwidth, Record};

/// Fragments of one message at most.
pub const MAX_FRAGMENTS: usize = 10;
/// The CRC bits a multi-fragment message carries.
pub const CRC_MASK: u8 = 0xF8;
/// Largest message received.
pub const RX_BUFFER: usize = 5000;
const MORE: u8 = 0x80;
/// The queue hint of a broadcast frame.
const HINT: u8 = 1;

fn crc_bits(msg: &[u8]) -> u8 {
    (crc16_genibus(msg) >> 8) as u8 & CRC_MASK
}

/// Bytes of a broadcast frame and of its payload.
pub fn frame_len(bw: Bandwidth) -> usize {
    bw.params(Record::BROADCAST).frame_bytes()
}

pub fn room(bw: Bandwidth) -> usize {
    payload_len(Record::BROADCAST, frame_len(bw), false).expect("broadcast frame too short")
}

/// Fragments a message of `total` bytes needs at `field` bytes a fragment.
pub fn fragment_count(total: usize, field: usize) -> usize {
    if total <= field { 1 } else { (total + 1).saturating_sub(field).div_ceil(field - 1) + 1 }
}

/// The message as fragments of at most `field` bytes.
pub fn split(msg: &[u8], field: usize) -> Vec<Vec<u8>> {
    let Some((&hdr, mut rest)) = msg.split_first() else { return Vec::new() };
    let count = fragment_count(msg.len(), field);
    let mut out = Vec::with_capacity(count);
    while out.is_empty() || !rest.is_empty() {
        let mut f = vec![hdr | MORE];
        if out.is_empty() && count > 1 {
            f.push((count as u8).wrapping_sub(2) | crc_bits(msg));
        }
        let room = field.saturating_sub(f.len());
        if room == 0 && !rest.is_empty() {
            return Vec::new();
        }
        let n = rest.len().min(room);
        f.extend_from_slice(&rest[..n]);
        rest = &rest[n..];
        if rest.is_empty() {
            f[0] &= !MORE;
        }
        out.push(f);
    }
    out
}

/// The broadcast frames of a message (None: empty or more than ten fragments).
pub fn frames(bw: Bandwidth, msg: &[u8]) -> Option<Vec<Vec<u8>>> {
    let field = room(bw);
    if msg.is_empty() || fragment_count(msg.len(), field) > MAX_FRAGMENTS {
        return None;
    }
    let len = frame_len(bw);
    Some(split(msg, field).iter().map(|f| build_data(Record::BROADCAST, len, f, false, HINT, true, Trailer::default())).collect())
}

/// Joins received broadcast frames back into messages.
#[derive(Clone, Debug, Default)]
pub struct Reassembler {
    buf: Vec<u8>,
    nfrag: usize,
    count: u8,
    overflow: bool,
}

impl Reassembler {
    pub fn reset(&mut self) {
        self.buf.clear();
        self.nfrag = 0;
        self.overflow = false;
    }

    /// A CRC-good broadcast frame; returns a complete message.
    pub fn push(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let d = parse_data(Record::BROADCAST, frame, false)?.data;
        if let (Some(&a), Some(&b)) = (self.buf.first(), d.first()) {
            if (a ^ b) & 0x7F != 0 {
                self.reset();
            }
        }
        let (&h, _) = d.split_first()?;
        let more = h & MORE != 0;
        if self.overflow {
            self.overflow = more;
            return None;
        }
        let mut start = 1;
        if self.buf.is_empty() {
            if more {
                self.count = *d.get(1)?;
                start = 2;
            }
            self.nfrag = 0;
            self.buf.push(h);
        }
        let tail = &d[start.min(d.len())..];
        if self.buf.len() + tail.len() > RX_BUFFER {
            self.reset();
            self.overflow = more;
            return None;
        }
        self.buf.extend_from_slice(tail);
        self.nfrag += 1;
        if more {
            return None;
        }
        let mut out = std::mem::take(&mut self.buf);
        out[0] = h;
        if self.nfrag >= 2 && crc_bits(&out) != self.count & CRC_MASK {
            return None;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
            for n in [1usize, 50, 106, 107, 300, 900] {
                let msg: Vec<u8> = std::iter::once(0x41).chain((1..n).map(|i| (i * 13) as u8 & 0x7F)).collect();
                let fr = frames(bw, &msg).unwrap();
                assert!(fr.iter().all(|f| f.len() == frame_len(bw)));
                let mut r = Reassembler::default();
                let got: Vec<_> = fr.iter().filter_map(|f| r.push(f)).collect();
                assert_eq!(got, vec![msg], "{bw:?} {n}");
            }
        }
    }
}
