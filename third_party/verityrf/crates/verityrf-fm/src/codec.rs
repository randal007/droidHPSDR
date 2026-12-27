//! Frame bytes to the coded bits on the air and back: MSB-first bits padded to k, whitened,
//! turbo coded (two 8-state recursive codes, punctured to the record's rate, 12 tail bits)
//! and channel-interleaved; decoding is the reverse with the turbo decoder stopping at the
//! first CRC-good hard decision.

use vara_dsp::fec::{crc16_genibus, encode_codeword_raw, turbo_decode_raw, Trellis};

use crate::level::{Bandwidth, Record};
use vara_dsp::table_set::TableSet;

use crate::tables::{record_tables_in, whitening};

/// Turbo iterations at most.
pub const ITERATIONS: usize = 10;

/// A decoded frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub bytes: Vec<u8>,
    pub ok: bool,
    pub iterations: usize,
}

/// CRC-16/GENIBUS over all but the last two bytes equals them (big-endian).
pub fn crc_ok(frame: &[u8]) -> bool {
    let n = frame.len();
    n >= 3 && crc16_genibus(&frame[..n - 2]).to_be_bytes() == frame[n - 2..]
}

/// Append the CRC.
pub fn seal(mut frame: Vec<u8>) -> Vec<u8> {
    let c = crc16_genibus(&frame);
    frame.extend(c.to_be_bytes());
    frame
}

fn info_bits(frame: &[u8], k: usize) -> Vec<i8> {
    let w = whitening();
    let mut bits: Vec<i8> = frame.iter().flat_map(|&b| (0..8).rev().map(move |i| ((b >> i) & 1) as i8)).collect();
    bits.resize(k, 0);
    for (b, &x) in bits.iter_mut().zip(w) {
        *b ^= x as i8;
    }
    bits
}

fn bytes_of(bits: &[i8], nbytes: usize) -> Vec<u8> {
    let w = whitening();
    bits[..nbytes * 8]
        .chunks(8)
        .zip(w.chunks(8))
        .map(|(b, wb)| b.iter().zip(wb).fold(0u8, |v, (&x, &y)| (v << 1) | ((x as u8 ^ y) & 1)))
        .collect()
}

/// The coded bits of `frame` (shorter frames are zero-padded) in air order.
pub fn encode(bw: Bandwidth, r: Record, frame: &[u8]) -> Vec<u8> {
    encode_in(bw, r, frame, TableSet::Pre2027)
}

/// [`encode`] with the tables of `set`.
pub fn encode_in(bw: Bandwidth, r: Record, frame: &[u8], set: TableSet) -> Vec<u8> {
    let p = bw.params(r);
    let t = record_tables_in(bw, r, set);
    let w = info_bits(frame, p.k());
    let c = encode_codeword_raw(&w, p.n(), p.rate as usize, &t.turbo, Trellis::default_code());
    t.chan.iter().map(|&i| c[i] as u8).collect()
}

/// Decode the LLRs of a frame's coded bits in air order (positive: bit 0).
pub fn decode(bw: Bandwidth, r: Record, llr: &[f64]) -> Decoded {
    decode_in(bw, r, llr, TableSet::Pre2027)
}

/// [`decode`] with the tables of `set`.
pub fn decode_in(bw: Bandwidth, r: Record, llr: &[f64], set: TableSet) -> Decoded {
    let p = bw.params(r);
    let t = record_tables_in(bw, r, set);
    assert_eq!(llr.len(), t.chan.len(), "LLRs and channel interleaver differ in length");
    let mut soft = vec![0.0; p.n()];
    for (&c, &l) in t.chan.iter().zip(llr) {
        soft[c] = l;
    }
    let nbytes = p.frame_bytes();
    let mut accept = |bits: &[i8]| crc_ok(&bytes_of(bits, nbytes));
    let res = turbo_decode_raw(&soft, p.k(), p.n(), p.rate as usize, &t.turbo, Trellis::default_code(),
                               Some(&mut accept), ITERATIONS);
    let bytes = bytes_of(&res.bits, nbytes);
    let ok = crc_ok(&bytes);
    Decoded { bytes, ok, iterations: res.iterations }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_round_trip() {
        for bw in [Bandwidth::Narrow, Bandwidth::Wide] {
            for i in [0, 1, 5, 15, 16] {
                let r = Record::new(i).unwrap();
                let p = bw.params(r);
                let body: Vec<u8> = (0..p.frame_bytes() - 2).map(|j| (j * 37 + i) as u8).collect();
                let f = seal(body);
                let bits = encode(bw, r, &f);
                let llr: Vec<f64> = bits.iter().map(|&b| if b == 0 { 3.0 } else { -3.0 }).collect();
                let d = decode(bw, r, &llr);
                assert!(d.ok, "{bw:?} {i}");
                assert_eq!(d.bytes, f);
            }
        }
    }
}
