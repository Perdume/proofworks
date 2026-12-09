//! Small deterministic PRNG (xoshiro256**, seeded by SplitMix64).
//!
//! Every search result depends only on the problem, the options and the seed.

/// xoshiro256** by Blackman and Vigna, seeded with SplitMix64.
#[derive(Clone, Debug)]
pub struct Rng {
    s: [u64; 4],
}

#[inline]
fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Rng {
    /// Creates a generator from a 64-bit seed.
    pub fn new(seed: u64) -> Self {
        let mut x = seed;
        Rng { s: [splitmix(&mut x), splitmix(&mut x), splitmix(&mut x), splitmix(&mut x)] }
    }

    /// Next 64 random bits.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform integer in `0..n` (`n > 0`), by Lemire's multiply-shift.
    #[inline]
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next_u64() as u128 * n as u128) >> 64) as usize
    }

    /// Uniform float in `[0, 1)`.
    #[inline]
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

/// `e^-x` for `x >= 0` without `std` (relative error below 1e-9), used for
/// Metropolis acceptance.
pub fn exp_neg(x: f64) -> f64 {
    if x.is_nan() || x > 700.0 {
        return 0.0;
    }
    if x <= 0.0 {
        return 1.0;
    }
    // e^-x = 2^-(x / ln 2) = 2^-i * 2^-f with f in [0, 1)
    let y = x * core::f64::consts::LOG2_E;
    let i = y as i64;
    let f = y - i as f64;
    // 2^-f = e^(-f ln 2), |f ln 2| < 0.7: Taylor series to degree 14
    let z = -f * core::f64::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    for n in 1..15 {
        term *= z / n as f64;
        sum += term;
    }
    let mut p = 1.0;
    let mut b = 0.5f64;
    let mut e = i;
    while e > 0 {
        if e & 1 == 1 {
            p *= b;
        }
        b *= b;
        e >>= 1;
    }
    sum * p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_neg_matches_std() {
        for i in 0..2000 {
            let x = i as f64 * 0.013;
            let want = (-x).exp();
            let got = exp_neg(x);
            assert!((got - want).abs() <= 1e-9 * want.max(1e-300), "x={x} got={got} want={want}");
        }
    }

    #[test]
    fn below_in_range() {
        let mut r = Rng::new(7);
        for n in 1..50 {
            for _ in 0..100 {
                assert!(r.below(n) < n);
            }
        }
    }
}
