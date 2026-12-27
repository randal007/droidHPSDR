//! A FLAC writer for 16-bit audio of 1-8 channels: fixed-blocksize frames, each channel coded
//! independently as a CONSTANT, FIXED (orders 0-4, partitioned Rice residual) or VERBATIM
//! subframe, whichever is smallest. STREAMINFO is written at the start with an unknown length
//! and rewritten by [`FlacWriter::finish`] with the sample count and frame sizes (MD5 left
//! unset, which decoders accept).

use std::io::{self, Seek, SeekFrom, Write};

/// Samples per channel in each frame (the last one may be shorter).
pub const BLOCK: usize = 4096;
/// Highest Rice partition order tried.
const MAX_PARTITION_ORDER: u32 = 6;
/// Highest Rice parameter used with the 4-bit parameter field.
const MAX_RICE: u32 = 14;

/// MSB-first bit packing into bytes.
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn new() -> Self {
        Bits { out: Vec::with_capacity(16 * 1024), acc: 0, n: 0 }
    }
    /// The low `bits` bits of `v` (bits <= 32).
    fn put(&mut self, v: u64, bits: u32) {
        if bits == 0 {
            return;
        }
        let v = v & ((1u64 << bits) - 1);
        self.acc = (self.acc << bits) | v;
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
        self.acc &= (1u64 << self.n) - 1;
    }
    /// `q` zeros then a one.
    fn unary(&mut self, mut q: u64) {
        while q >= 32 {
            self.put(0, 32);
            q -= 32;
        }
        self.put(1, q as u32 + 1);
    }
    /// Zero bits up to the next byte boundary.
    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }
}

/// CRC-8, polynomial 0x07 (frame headers).
pub fn crc8(data: &[u8]) -> u8 {
    let mut c = 0u8;
    for &b in data {
        c ^= b;
        for _ in 0..8 {
            c = if c & 0x80 != 0 { (c << 1) ^ 0x07 } else { c << 1 };
        }
    }
    c
}

/// CRC-16, polynomial 0x8005 (whole frames).
pub fn crc16(data: &[u8]) -> u16 {
    let mut c = 0u16;
    for &b in data {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x8005 } else { c << 1 };
        }
    }
    c
}

/// The frame number as FLAC's UTF-8-like variable-length code.
fn utf8_number(v: u64, b: &mut Bits) {
    if v < 0x80 {
        b.put(v, 8);
        return;
    }
    let mut n = 2;
    while n < 7 && v >= 1u64 << (5 * n + 1) {
        n += 1;
    }
    let lead = (0xFFu64 << (8 - n)) & 0xFF;
    b.put(lead | (v >> (6 * (n - 1))), 8);
    for i in (0..n - 1).rev() {
        b.put(0x80 | ((v >> (6 * i)) & 0x3F), 8);
    }
}

/// Zigzag: 0, -1, 1, -2, ... to 0, 1, 2, 3, ...
fn fold(r: i64) -> u64 {
    ((r << 1) ^ (r >> 63)) as u64
}

/// The residual of FIXED predictor `order` over `x` (from sample `order` on).
fn fixed_residual(x: &[i32], order: usize) -> Vec<i64> {
    let s = |i: usize| x[i] as i64;
    (order..x.len())
        .map(|i| match order {
            0 => s(i),
            1 => s(i) - s(i - 1),
            2 => s(i) - 2 * s(i - 1) + s(i - 2),
            3 => s(i) - 3 * s(i - 1) + 3 * s(i - 2) - s(i - 3),
            _ => s(i) - 4 * s(i - 1) + 6 * s(i - 2) - 4 * s(i - 3) + s(i - 4),
        })
        .collect()
}

/// Bits of `u` (folded residuals) Rice-coded with parameter `k`.
fn rice_bits(u: &[u64], k: u32) -> u64 {
    u.iter().map(|&v| (v >> k) + 1 + k as u64).sum()
}

/// The best parameter for one partition: (parameter, bits).
fn best_param(u: &[u64]) -> (u32, u64) {
    if u.is_empty() {
        return (0, 0);
    }
    let mean = u.iter().sum::<u64>() / u.len() as u64;
    let guess = if mean == 0 { 0 } else { (64 - mean.leading_zeros()).saturating_sub(1) }.min(MAX_RICE);
    let mut best = (guess, rice_bits(u, guess));
    for k in [guess.saturating_sub(1), (guess + 1).min(MAX_RICE)] {
        let b = rice_bits(u, k);
        if b < best.1 {
            best = (k, b);
        }
    }
    best
}

/// The residual's partitioned Rice coding: (partition order, parameters, bits incl. headers).
fn plan_residual(u: &[u64], block: usize, order: usize) -> (u32, Vec<u32>, u64) {
    let mut best: Option<(u32, Vec<u32>, u64)> = None;
    for po in 0..=MAX_PARTITION_ORDER {
        let parts = 1usize << po;
        if block % parts != 0 || block / parts <= order {
            break;
        }
        let plen = block / parts;
        let mut params = Vec::with_capacity(parts);
        let mut bits = 2 + 4; // method, partition order
        let mut at = 0usize;
        for p in 0..parts {
            let n = if p == 0 { plen - order } else { plen };
            let (k, b) = best_param(&u[at..at + n]);
            params.push(k);
            bits += 4 + b;
            at += n;
        }
        if best.as_ref().is_none_or(|b| bits < b.2) {
            best = Some((po as u32, params, bits));
        }
    }
    best.unwrap_or((0, vec![0], u64::MAX))
}

/// One channel's subframe for a block.
fn subframe(x: &[i32], b: &mut Bits) {
    let n = x.len();
    if x.iter().all(|&v| v == x[0]) {
        b.put(0, 1);
        b.put(0b000000, 6);
        b.put(0, 1);
        b.put(x[0] as u32 as u64, 16);
        return;
    }
    let verbatim = 16 * n as u64;
    let mut best: Option<(usize, Vec<u64>, u32, Vec<u32>, u64)> = None;
    for order in 0..=4usize {
        if n <= order {
            break;
        }
        let u: Vec<u64> = fixed_residual(x, order).into_iter().map(fold).collect();
        let (po, params, bits) = plan_residual(&u, n, order);
        let total = bits.saturating_add(16 * order as u64);
        if best.as_ref().is_none_or(|b| total < b.4) {
            best = Some((order, u, po, params, total));
        }
    }
    match best {
        Some((order, u, po, params, total)) if total < verbatim => {
            b.put(0, 1);
            b.put(0b001000 | order as u64, 6);
            b.put(0, 1);
            for &v in &x[..order] {
                b.put(v as u32 as u64, 16);
            }
            b.put(0b00, 2);
            b.put(po as u64, 4);
            let plen = n >> po;
            let mut at = 0usize;
            for (p, &k) in params.iter().enumerate() {
                let len = if p == 0 { plen - order } else { plen };
                b.put(k as u64, 4);
                for &v in &u[at..at + len] {
                    b.unary(v >> k);
                    b.put(v, k);
                }
                at += len;
            }
        }
        _ => {
            b.put(0, 1);
            b.put(0b000001, 6);
            b.put(0, 1);
            for &v in x {
                b.put(v as u32 as u64, 16);
            }
        }
    }
}

/// The 4-bit sample-rate code and the bits that follow the header for it.
fn rate_code(rate: u32) -> (u64, Option<(u64, u32)>) {
    match rate {
        8000 => (0b0100, None),
        16000 => (0b0101, None),
        22050 => (0b0110, None),
        24000 => (0b0111, None),
        32000 => (0b1000, None),
        44100 => (0b1001, None),
        48000 => (0b1010, None),
        96000 => (0b1011, None),
        r if r % 1000 == 0 && r / 1000 <= 255 => (0b1100, Some(((r / 1000) as u64, 8))),
        r if r <= 65535 => (0b1101, Some((r as u64, 16))),
        r if r % 10 == 0 && r / 10 <= 65535 => (0b1110, Some(((r / 10) as u64, 16))),
        _ => (0b0000, None),
    }
}

/// One frame: `chans[c]` holds channel c's samples (all the same length, 1..=65536).
pub fn encode_frame(number: u64, rate: u32, chans: &[Vec<i32>]) -> Vec<u8> {
    let n = chans[0].len();
    let mut b = Bits::new();
    b.put(0b11111111111110, 14);
    b.put(0, 1); // reserved
    b.put(0, 1); // fixed blocksize
    let (bs_code, bs_tail) = if n == BLOCK { (0b1100u64, None) } else { (0b0111u64, Some(((n - 1) as u64, 16))) };
    let (sr_code, sr_tail) = rate_code(rate);
    b.put(bs_code, 4);
    b.put(sr_code, 4);
    b.put((chans.len() - 1) as u64, 4); // independent channels
    b.put(0b100, 3); // 16 bits per sample
    b.put(0, 1);
    utf8_number(number, &mut b);
    if let Some((v, w)) = bs_tail {
        b.put(v, w);
    }
    if let Some((v, w)) = sr_tail {
        b.put(v, w);
    }
    let c8 = crc8(&b.out);
    b.put(c8 as u64, 8);
    for x in chans {
        subframe(x, &mut b);
    }
    b.align();
    let c16 = crc16(&b.out);
    b.put(c16 as u64, 16);
    b.out
}

/// A FLAC stream being written to `W`.
pub struct FlacWriter<W: Write + Seek> {
    w: W,
    rate: u32,
    channels: usize,
    /// Samples per channel waiting for a whole block.
    pending: Vec<Vec<i32>>,
    frames: u64,
    samples: u64,
    bytes: u64,
    min_frame: u32,
    max_frame: u32,
}

/// Size of "fLaC" plus the STREAMINFO block with its header.
const HEADER: u64 = 4 + 4 + 34;

impl<W: Write + Seek> FlacWriter<W> {
    pub fn new(mut w: W, rate: u32, channels: usize) -> io::Result<Self> {
        assert!((1..=8).contains(&channels));
        w.write_all(&Self::header(rate, channels, 0, 0, 0))?;
        Ok(FlacWriter { w, rate, channels, pending: vec![Vec::with_capacity(BLOCK); channels], frames: 0,
                        samples: 0, bytes: HEADER, min_frame: 0, max_frame: 0 })
    }

    fn header(rate: u32, channels: usize, samples: u64, min_frame: u32, max_frame: u32) -> Vec<u8> {
        let mut b = Bits::new();
        b.out.extend_from_slice(b"fLaC");
        b.put(1, 1); // last metadata block
        b.put(0, 7); // STREAMINFO
        b.put(34, 24);
        b.put(BLOCK as u64, 16);
        b.put(BLOCK as u64, 16);
        b.put(min_frame as u64, 24);
        b.put(max_frame as u64, 24);
        b.put(rate as u64, 20);
        b.put((channels - 1) as u64, 3);
        b.put(15, 5);
        b.put(samples >> 32, 4);
        b.put(samples & 0xFFFF_FFFF, 32);
        for _ in 0..4 {
            b.put(0, 32); // MD5 unset
        }
        b.out
    }

    /// Bytes written so far (whole frames; samples waiting for a block not counted).
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Samples per channel taken so far.
    pub fn samples(&self) -> u64 {
        self.samples + self.pending[0].len() as u64
    }

    /// Interleaved frames (`channels` samples each).
    pub fn write(&mut self, interleaved: &[i16]) -> io::Result<()> {
        for f in interleaved.chunks_exact(self.channels) {
            for (c, &v) in f.iter().enumerate() {
                self.pending[c].push(v as i32);
            }
            if self.pending[0].len() == BLOCK {
                self.flush_block()?;
            }
        }
        Ok(())
    }

    fn flush_block(&mut self) -> io::Result<()> {
        let n = self.pending[0].len();
        if n == 0 {
            return Ok(());
        }
        let frame = encode_frame(self.frames, self.rate, &self.pending);
        self.w.write_all(&frame)?;
        let len = frame.len() as u32;
        self.min_frame = if self.frames == 0 { len } else { self.min_frame.min(len) };
        self.max_frame = self.max_frame.max(len);
        self.frames += 1;
        self.samples += n as u64;
        self.bytes += frame.len() as u64;
        for p in &mut self.pending {
            p.clear();
        }
        Ok(())
    }

    /// The whole frames so far handed to the writer's destination (STREAMINFO still says length
    /// unknown).
    pub fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }

    /// The last (short) block, STREAMINFO rewritten with the totals; the writer back.
    pub fn finish(mut self) -> io::Result<W> {
        self.flush_block()?;
        self.w.flush()?;
        let end = self.w.stream_position()?;
        self.w.seek(SeekFrom::Start(0))?;
        self.w.write_all(&Self::header(self.rate, self.channels, self.samples, self.min_frame, self.max_frame))?;
        self.w.seek(SeekFrom::Start(end))?;
        self.w.flush()?;
        Ok(self.w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crcs() {
        // CRC-8/SMBUS and CRC-16/UMTS (FLAC's) of "123456789"
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn frame_numbers() {
        let enc = |v: u64| {
            let mut b = Bits::new();
            utf8_number(v, &mut b);
            b.out
        };
        assert_eq!(enc(0x41), vec![0x41]);
        assert_eq!(enc(0x80), vec![0xC2, 0x80]);
        assert_eq!(enc(0x7FF), vec![0xDF, 0xBF]);
        assert_eq!(enc(0x800), vec![0xE0, 0xA0, 0x80]);
        assert_eq!(enc(0x10000), vec![0xF0, 0x90, 0x80, 0x80]);
    }

    #[test]
    fn constant_and_noise_are_small_and_bounded() {
        let mut seed = 1u64;
        let noise: Vec<i32> = (0..BLOCK)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((seed >> 48) as i64 - 32768) as i32
            })
            .collect();
        let f = encode_frame(0, 12000, &[vec![0; BLOCK], vec![32767; BLOCK], noise]);
        // two constant subframes (3 bytes each) and a verbatim one at most
        assert!(f.len() <= 16 + 6 + 2 * BLOCK + 4, "{}", f.len());
    }
}
