//! The FM constellations per bits per cell: BPSK, QPSK (differential levels), 8PSK-like
//! 8-point, square 16/64 QAM with Gray-coded axes, the 32-point cross, 128 (folded corners)
//! and 256. Amplitudes are rounded to single precision as the transmitter computes them.

use std::f64::consts::SQRT_2;
use std::sync::OnceLock;

use num_complex::Complex64;

/// Inverse Gray code.
const fn gray_inv(mut n: u32) -> u32 {
    let mut s = 1;
    while s < 8 {
        n ^= n >> s;
        s <<= 1;
    }
    n
}

fn amp(scale: f64, peak: f64, x: i32) -> f64 {
    (scale * x as f64 / (peak * SQRT_2)) as f32 as f64
}

fn square(bps: u32, scale: f64, peak: f64) -> Vec<Complex64> {
    let half = bps / 2;
    let m = (1 << half) - 1;
    let axis = |g: u32| 2 * gray_inv(g) as i32 - m as i32;
    (0..1u32 << bps)
        .map(|v| Complex64::new(amp(scale, peak, axis(v >> half)), amp(scale, peak, axis(v & m))))
        .collect()
}

fn signed(v: u32, si: u32, sq: u32, x: i32, y: i32, scale: f64, peak: f64) -> Complex64 {
    let sx = if v & si != 0 { -x } else { x };
    let sy = if v & sq != 0 { -y } else { y };
    Complex64::new(amp(scale, peak, sx), amp(scale, peak, sy))
}

fn bit(v: u32, b: u32) -> u32 {
    (v >> b) & 1
}

fn build() -> [Vec<Complex64>; 9] {
    let c = Complex64::new;
    let a = std::f64::consts::FRAC_1_SQRT_2 as f32 as f64;
    let p8 = [(-1, -1), (-1, 0), (0, -1), (-1, 1), (1, 0), (1, 1), (1, -1), (0, 1)];
    let q32 = [(1, 1), (3, 1), (3, 5), (5, 1), (1, 3), (3, 3), (1, 5), (5, 3)];
    let p128 = |v: u32| {
        let x = 2 * gray_inv(bit(v, 3) << 2 | bit(v, 2) << 1 | bit(v, 0)) as i32 + 1;
        let y = 2 * gray_inv(bit(v, 4) << 1 | bit(v, 1)) as i32 + 1;
        let (x, y) = if x >= 13 { if y <= 3 { (x - 8, y + 8) } else { (16 - x, 16 - y) } } else { (x, y) };
        signed(v, 64, 32, x, y, 1.8, 11.0)
    };
    let p256 = |v: u32| {
        let x = 2 * gray_inv(bit(v, 4) << 2 | bit(v, 2) << 1 | bit(v, 0)) as i32 + 1;
        let y = 2 * gray_inv(bit(v, 5) << 2 | bit(v, 3) << 1 | bit(v, 1)) as i32 + 1;
        signed(v, 128, 64, x, y, 1.7, 15.0)
    };
    [
        vec![],
        vec![c(1.0, 0.0), c(-1.0, 0.0)],
        vec![c(1.0, 0.0), c(0.0, 1.0), c(0.0, -1.0), c(-1.0, 0.0)],
        p8.iter().map(|&(i, q)| c(a * i as f64, a * q as f64)).collect(),
        square(4, 1.1, 3.0),
        (0..32).map(|v| signed(v, 16, 8, q32[v as usize & 7].0, q32[v as usize & 7].1, 1.5, 5.0)).collect(),
        square(6, 1.6, 7.0),
        (0..128).map(p128).collect(),
        (0..256).map(p256).collect(),
    ]
}

/// The constellation of `bps` bits per cell (empty for an unknown size).
pub fn constellation(bps: u32) -> &'static [Complex64] {
    static T: OnceLock<[Vec<Complex64>; 9]> = OnceLock::new();
    T.get_or_init(build).get(bps as usize).map_or(&[], Vec::as_slice)
}

/// The next `n` bits of `bits` from `*pos` as a number, MSB first (missing bits are 0).
pub fn take_bits(bits: &[u8], pos: &mut usize, n: u32) -> usize {
    let mut v = 0;
    for _ in 0..n {
        v = 2 * v + bits.get(*pos).copied().unwrap_or(0) as usize;
        *pos += 1;
    }
    v
}
