//! Deterministic foundations shared by every sim crate.
//!
//! Rules (enforced by review, see docs/REDESIGN.md §2.9):
//! - no `f32`/`f64` in sim state, no `HashMap` iteration, no wall-clock time;
//! - all randomness comes from [`Rng`] streams derived with [`stream_seed`].

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

pub use fixed;

/// Sim scalar: signed Q32.32 fixed point. Distances are metres, times seconds.
pub type Fx = fixed::types::I32F32;

pub const ZERO: Fx = Fx::ZERO;
pub const ONE: Fx = Fx::ONE;

/// Build a fixed-point value from a ratio of integers, e.g. `fx(13, 10)` = 1.3.
#[inline]
pub fn fx(num: i64, den: i64) -> Fx {
    Fx::from_num(num) / Fx::from_num(den)
}

/// Square root of a non-negative fixed-point value: exactly `Fx::sqrt`
/// (the floor of the true root, to the last bit), computed with integer
/// `u128::isqrt`, which is two to three times faster. Soldiers' steps take
/// a square root each, so this is most of a resolved battle's time.
#[inline]
pub fn isqrt_fx(v: Fx) -> Fx {
    let raw = v.to_bits();
    assert!(raw >= 0, "square root of negative number");
    Fx::from_bits(isqrt_u128((raw as u128) << 32) as i64)
}

/// Floor of the square root of `n` (below 2^126): exactly `u128::isqrt`.
/// A floating-point estimate, then integer correction to the exact floor,
/// costs a few multiplies where `u128::isqrt` loops: about three times faster.
#[inline]
pub fn isqrt_u128(n: u128) -> u64 {
    // Hardware u64 <-> f64 conversions only: the u128 ones are slow library calls.
    let est = ((n >> 64) as u64 as f64) * 18_446_744_073_709_551_616.0 + (n as u64 as f64);
    let mut r = est.sqrt() as u64 as u128;
    // The estimate is off by at most a few units; walk to the exact floor.
    while r * r > n {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r as u64
}

/// `a / fxi(n)`, exactly, with an `i64` division instead of an `i128` one.
/// Dividing the raw bits by `n` gives the same truncated result.
#[inline]
pub fn div_int(a: Fx, n: i64) -> Fx {
    Fx::from_bits(a.to_bits() / n)
}

#[inline]
pub fn fxi(v: i64) -> Fx {
    Fx::from_num(v)
}

/// 2D vector in the horizontal plane (x east, y north), metres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct V2 {
    pub x: Fx,
    pub y: Fx,
}

impl V2 {
    pub const ZERO: V2 = V2 { x: Fx::ZERO, y: Fx::ZERO };

    #[inline]
    pub const fn new(x: Fx, y: Fx) -> V2 {
        V2 { x, y }
    }
    #[inline]
    pub fn from_int(x: i64, y: i64) -> V2 {
        V2::new(fxi(x), fxi(y))
    }
    #[inline]
    pub fn dot(self, o: V2) -> Fx {
        self.x * o.x + self.y * o.y
    }
    #[inline]
    pub fn len_sq(self) -> Fx {
        // M9: on the 60 km island a squared distance can pass Q32.32's
        // 2^31; saturate rather than wrap so comparisons stay right.
        self.x.saturating_mul(self.x).saturating_add(self.y.saturating_mul(self.y))
    }
    pub fn len(self) -> Fx {
        // Beyond 30 km a side, measure in units of 64 m so the square fits.
        let big = fxi(30_000);
        if self.x.abs() > big || self.y.abs() > big {
            let k = fxi(64);
            let (x, y) = (self.x / k, self.y / k);
            return (x * x + y * y).sqrt() * k;
        }
        isqrt_fx(self.len_sq())
    }
    pub fn dist(self, o: V2) -> Fx {
        (self - o).len()
    }
    /// Is `o` closer than `r` (r under 40 km)? No square root: a box test,
    /// then squared lengths.
    #[inline]
    pub fn within(self, o: V2, r: Fx) -> bool {
        let d = self - o;
        d.x.abs() < r && d.y.abs() < r && d.len_sq() < r * r
    }
    /// Unit vector, or zero if the vector is (nearly) zero.
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l <= fx(1, 1000) { V2::ZERO } else { V2::new(self.x / l, self.y / l) }
    }
    #[inline]
    pub fn scale(self, s: Fx) -> V2 {
        V2::new(self.x * s, self.y * s)
    }
    /// Rotate 90° counter-clockwise (left of the facing direction).
    #[inline]
    pub fn perp(self) -> V2 {
        V2::new(-self.y, self.x)
    }
    /// Express a local offset (`right`, `forward`) in world space given a unit facing.
    #[inline]
    pub fn local_to_world(facing: V2, right: Fx, forward: Fx) -> V2 {
        let r = V2::new(facing.y, -facing.x); // facing rotated 90° clockwise
        r.scale(right) + facing.scale(forward)
    }
    /// Move toward `target` by at most `step`.
    pub fn approach(self, target: V2, step: Fx) -> V2 {
        let d = target - self;
        let l = d.len();
        if l <= step || l == Fx::ZERO { target } else { self + d.scale(step / l) }
    }
    pub fn to_f32(self) -> (f32, f32) {
        (self.x.to_num(), self.y.to_num())
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
}
impl AddAssign for V2 {
    fn add_assign(&mut self, o: V2) {
        *self = *self + o;
    }
}
impl SubAssign for V2 {
    fn sub_assign(&mut self, o: V2) {
        *self = *self - o;
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        V2::new(-self.x, -self.y)
    }
}
impl Mul<Fx> for V2 {
    type Output = V2;
    fn mul(self, s: Fx) -> V2 {
        self.scale(s)
    }
}

/// SplitMix64: tiny, fast, and identical on every platform.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng { state: seed }
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.state)
    }
    /// Uniform integer in `0..n` (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        ((self.next_u64() as u128 * n as u128) >> 64) as u64
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> Fx {
        Fx::from_bits((self.next_u64() >> 32) as i64)
    }
    /// Uniform in [-1, 1).
    pub fn signed(&mut self) -> Fx {
        self.unit() * fxi(2) - ONE
    }
    pub fn chance(&mut self, p: Fx) -> bool {
        self.unit() < p
    }
}

#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Named RNG streams. Adding a stream never shifts the values of another.
#[derive(Clone, Copy, Debug)]
#[repr(u64)]
pub enum Stream {
    WorldShape = 1,
    WorldDetail = 2,
    Settlements = 3,
    Scenario = 4,
    Drill = 5,
    Fire = 6,
    Morale = 7,
    Command = 8,
    Weather = 9,
}

/// Seed for one stream of one entity: `(world_seed, stream, id)`.
pub fn stream_seed(world_seed: u64, stream: Stream, id: u64) -> u64 {
    mix64(world_seed ^ mix64((stream as u64).wrapping_mul(0x1000_0000_01B3) ^ mix64(id.wrapping_add(0x51ED))))
}

/// Integer lattice hash for noise: deterministic value in [-32768, 32767].
#[inline]
pub fn lattice(seed: u64, x: i64, y: i64) -> i64 {
    let h = mix64(seed ^ (x as u64).wrapping_mul(0x9E37_79B1) ^ (y as u64).wrapping_mul(0x85EB_CA77_C2B2_AE63));
    ((h >> 48) as i64) - 32768
}

/// FNV-1a 64-bit hasher for canonical state hashes.
#[derive(Clone, Debug)]
pub struct StateHasher(u64);

impl Default for StateHasher {
    fn default() -> Self {
        StateHasher(0xcbf2_9ce4_8422_2325)
    }
}

impl StateHasher {
    pub fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= x as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn fx(&mut self, v: Fx) {
        self.u64(v.to_bits() as u64);
    }
    pub fn v2(&mut self, v: V2) {
        self.fx(v.x);
        self.fx(v.y);
    }
    pub fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_reproducible() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..1000 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn unit_is_in_range() {
        let mut r = Rng::new(7);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!(u >= ZERO && u < ONE);
        }
    }

    #[test]
    fn integer_sqrt_matches_fixed_sqrt() {
        let mut r = Rng::new(9);
        for i in 0..200_000u64 {
            let bits = (r.next_u64() >> (1 + i % 40)) as i64;
            let x = Fx::from_bits(bits);
            assert_eq!(isqrt_fx(x), x.sqrt(), "{x}");
        }
        for b in 0..10_000 {
            let x = Fx::from_bits(b);
            assert_eq!(isqrt_fx(x), x.sqrt());
        }
    }

    #[test]
    fn vector_basics() {
        let v = V2::from_int(3, 4);
        assert_eq!(v.len(), fxi(5));
        let n = v.norm();
        assert!((n.len() - ONE).abs() < fx(1, 10_000));
        let w = V2::local_to_world(V2::from_int(0, 1), fxi(1), ZERO);
        assert_eq!(w, V2::from_int(1, 0), "right of north-facing is east");
    }

    #[test]
    fn streams_are_independent() {
        assert_ne!(stream_seed(1, Stream::Fire, 0), stream_seed(1, Stream::Morale, 0));
        assert_ne!(stream_seed(1, Stream::Fire, 0), stream_seed(2, Stream::Fire, 0));
    }
}

#[cfg(test)]
mod fast_math_tests {
    use super::*;

    #[test]
    fn isqrt_u128_matches_std() {
        let mut rng = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            rng = mix64(rng.wrapping_add(0x9E37_79B9_7F4A_7C15));
            rng
        };
        for e in 0..96u32 {
            let base = 1u128 << e;
            for n in [base - 1, base, base + 1] {
                assert_eq!(isqrt_u128(n) as u128, n.isqrt(), "n = {n}");
            }
        }
        for r in [1u128, 2, 3, 46_340, 1 << 20, (1 << 47) - 1, 1 << 47] {
            for n in [r * r - 1, r * r, r * r + 1] {
                assert_eq!(isqrt_u128(n) as u128, n.isqrt(), "n = {n}");
            }
        }
        for _ in 0..200_000 {
            let n = ((next() as u128) << 32 | next() as u128 >> 32) >> (next() % 64);
            assert_eq!(isqrt_u128(n) as u128, n.isqrt(), "n = {n}");
        }
    }

    #[test]
    fn div_int_matches_fixed_division() {
        let mut rng = 7u64;
        for _ in 0..200_000 {
            rng = mix64(rng.wrapping_add(1));
            let a = Fx::from_bits((rng as i64) >> (rng % 40));
            for n in [2i64, 3, 100, 1000, 32_768] {
                assert_eq!(div_int(a, n), a / fxi(n), "{a} / {n}");
            }
        }
    }
}
