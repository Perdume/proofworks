//! The few float functions the estimator needs, without std (core has no
//! `ln` or `powi`): natural and decimal logarithm, whole powers, binomial
//! coefficients the way zxcvbn computes them, and round half to even (what
//! Python's `round` does).

const LN2: f64 = core::f64::consts::LN_2;
const LN10: f64 = core::f64::consts::LN_10;
const SQRT2: f64 = core::f64::consts::SQRT_2;

fn abs(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

/// Natural logarithm of a positive, finite or infinite `x` (NaN below zero,
/// −∞ at zero). Error about one unit in the last place.
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return f64::INFINITY;
    }
    let mut v = x;
    let mut e: i64 = 0;
    if v < f64::MIN_POSITIVE {
        // subnormal: scale into the normal range first
        v *= 18014398509481984.0; // 2^54
        e -= 54;
    }
    let bits = v.to_bits();
    e += ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > SQRT2 {
        m *= 0.5;
        e += 1;
    }
    // ln m = 2 atanh(s), s = (m - 1) / (m + 1), |s| < 0.172
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut term = s;
    let mut sum = 0.0;
    let mut k = 1.0;
    while abs(term) > 1e-30 * abs(s) + f64::MIN_POSITIVE {
        sum += term / k;
        term *= s2;
        k += 2.0;
    }
    2.0 * sum + e as f64 * LN2
}

/// `log(x, 10)` as Python's `math.log` computes it: `ln x / ln 10`.
pub fn log10(x: f64) -> f64 {
    ln(x) / LN10
}

/// `x` to a whole power (repeated multiplication, as `pow(float, int)` would
/// be computed exactly enough for guess counts).
pub fn powi(x: f64, n: u32) -> f64 {
    let mut r = 1.0;
    for _ in 0..n {
        r *= x;
    }
    r
}

/// 10^0 ..= 10^300, each by one more multiplication than the last.
const POW10: [f64; 301] = {
    let mut t = [1.0; 301];
    let mut i = 1;
    while i < 301 {
        t[i] = t[i - 1] * 10.0;
        i += 1;
    }
    t
};

/// 10^n, saturating at 1e300 (guess counts never need more).
pub fn pow10(n: usize) -> f64 {
    POW10[n.min(300)]
}

/// zxcvbn's `nCk` (scoring.py): `r *= n; r /= d` in floats, 0 when k > n.
pub fn n_ck(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    if k == 0 {
        return 1.0;
    }
    let mut n = n as f64;
    let mut r = 1.0;
    for d in 1..=k {
        r *= n;
        r /= d as f64;
        n -= 1.0;
    }
    r
}

/// l! as a float.
pub fn factorial(l: usize) -> f64 {
    let mut r = 1.0;
    for i in 2..=l {
        r *= i as f64;
    }
    r
}

/// Round half to even, like Python's `round(x)`.
pub fn round_half_even(x: f64) -> f64 {
    let f = floor(x);
    let d = x - f;
    let odd = floor(f / 2.0) * 2.0 != f;
    if d > 0.5 || (d == 0.5 && odd) { f + 1.0 } else { f }
}

/// Largest whole number not above `x` (|x| < 2^52 or already whole).
pub fn floor(x: f64) -> f64 {
    if !x.is_finite() || abs(x) >= 4503599627370496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs() {
        for (x, want) in [
            (1.0, 0.0),
            (10.0, 1.0),
            (1000.0, 3.0),
            (2.0, core::f64::consts::LOG10_2),
            (1e300, 300.0),
            (12345.678, 4.091514945509202),
        ] {
            assert!(abs(log10(x) - want) < 1e-12, "{x}: {} vs {want}", log10(x));
        }
        assert!(abs(ln(core::f64::consts::E) - 1.0) < 1e-15);
        assert!(abs(ln(5e-320) - (-735.2178029785398)) < 1e-9);
    }

    #[test]
    fn rounding() {
        assert_eq!(round_half_even(0.5), 0.0);
        assert_eq!(round_half_even(1.5), 2.0);
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(2.6), 3.0);
        assert_eq!(round_half_even(7.0), 7.0);
        assert_eq!(n_ck(5, 2), 10.0);
        assert_eq!(n_ck(2, 5), 0.0);
        assert_eq!(factorial(5), 120.0);
    }
}
