//! The few float functions `core` lacks (no libm in a zero-dependency
//! `no_std` crate).

/// Square root (Newton's method from a bit-level first guess; exact to the
/// last bit or one off, which is all the geometry here needs).
pub fn sqrt(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 || x.is_infinite() {
        return x;
    }
    let mut y = f64::from_bits((x.to_bits() >> 1) + (1023u64 << 51));
    for _ in 0..5 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// Length of (x, y).
pub fn hypot(x: f64, y: f64) -> f64 {
    sqrt(x * x + y * y)
}

/// Largest integer value not above `x` (as f64; values beyond 2^52 are
/// already integers).
pub fn floor(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// Nearest integer, halves away from zero (Python's `round` differs only on
/// exact halves, which `round1` below handles the way P26 sorts).
pub fn round(x: f64) -> f64 {
    if x < 0.0 {
        -floor(-x + 0.5)
    } else {
        floor(x + 0.5)
    }
}

/// `x` rounded to one decimal, as a sortable integer (tenths).
pub fn tenths(x: f64) -> i64 {
    round(x * 10.0) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basics() {
        for v in [0.0, 1.0, 2.0, 1e-300, 1e300, 0.5, 123456.789] {
            let s = sqrt(v);
            assert!((s * s - v).abs() <= v * 1e-15, "{v}");
        }
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(floor(2.7), 2.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -3.0);
        assert_eq!(tenths(12.34), 123);
    }
}
