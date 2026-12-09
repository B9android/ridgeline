//! Integer value noise. Output range is roughly ±32768 (1.0 = 32768).

use rl_core::lattice;

/// Smoothstep on 0..=65536.
#[inline]
fn smooth(t: i64) -> i64 {
    // 3t² - 2t³ with t in 16.16
    let t2 = (t * t) >> 16;
    let t3 = (t2 * t) >> 16;
    3 * t2 - 2 * t3
}

/// Value noise with the given wavelength in metres at point (x, y) metres.
pub fn value_noise(seed: u64, x: i64, y: i64, wavelength: i64) -> i64 {
    let gx = x.div_euclid(wavelength);
    let gy = y.div_euclid(wavelength);
    let fx = (x.rem_euclid(wavelength) << 16) / wavelength;
    let fy = (y.rem_euclid(wavelength) << 16) / wavelength;
    let sx = smooth(fx);
    let sy = smooth(fy);
    let a = lattice(seed, gx, gy);
    let b = lattice(seed, gx + 1, gy);
    let c = lattice(seed, gx, gy + 1);
    let d = lattice(seed, gx + 1, gy + 1);
    let top = a + (((b - a) * sx) >> 16);
    let bot = c + (((d - c) * sx) >> 16);
    top + (((bot - top) * sy) >> 16)
}

/// Fractal sum of `octaves` value-noise layers, each half the wavelength and amplitude.
pub fn fbm(seed: u64, x: i64, y: i64, wavelength: i64, octaves: u32) -> i64 {
    let mut sum = 0;
    let mut amp = 32_768;
    let mut norm = 0;
    let mut wl = wavelength;
    for o in 0..octaves {
        sum += (value_noise(seed.wrapping_add(o as u64 * 0x9E37), x, y, wl.max(2)) * amp) >> 15;
        norm += amp;
        amp /= 2;
        wl /= 2;
    }
    sum * 32_768 / norm.max(1)
}
