//! Deterministic Mulberry32 PRNG bit-exact with `kuda.mjs`'s `makeRng`.

/// Deterministic PRNG compatible with `makeRng(seed)` in `kuda.mjs`.
#[derive(Clone, Debug)]
pub struct Rng {
    a: u32,
}

impl Rng {
    #[inline]
    pub fn new(seed: i64) -> Self {
        let a = (seed as i32 as u32) ^ 0x6d2b_79f5;
        Self { a }
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.a = self.a.wrapping_add(0x6d2b_79f5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        t ^ (t >> 14)
    }

    /// Returns a uniform random value in `[0.0, 1.0)`.
    #[inline]
    pub fn random_f64(&mut self) -> f64 {
        (self.next_u32() as f64) * (1.0 / 4294967296.0)
    }

    /// Returns a uniform random value in `[0.0, 1.0)` as `f32`.
    #[inline]
    pub fn random_f32(&mut self) -> f32 {
        (self.next_u32() as f32) * (1.0 / 4294967296.0_f32)
    }

    /// Returns a uniform random value in `[lo, hi)` as `f64`.
    #[inline]
    pub fn uniform_f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.random_f64()
    }

    /// Returns a uniform random value in `[lo, hi)` as `f32`.
    #[inline]
    pub fn uniform_f32(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.random_f32()
    }
}

/// Convenience constructor matching `makeRng` in `kuda.mjs`.
#[inline]
pub fn make_rng(seed: i64) -> Rng {
    Rng::new(seed)
}
