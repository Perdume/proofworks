//! The few float helpers `core` does not have without `std`.

pub fn abs(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

pub fn floor(x: f64) -> f64 {
    if !(x.is_finite()) || abs(x) >= 4.5e15 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

pub fn ceil(x: f64) -> f64 {
    -floor(-x)
}

/// Round half away from zero (as `f64::round`).
pub fn round(x: f64) -> f64 {
    if x < 0.0 {
        -floor(-x + 0.5)
    } else {
        floor(x + 0.5)
    }
}

pub fn sqrt(x: f64) -> f64 {
    if !(x > 0.0) || !x.is_finite() {
        return if x == 0.0 || x.is_nan() || x == f64::INFINITY {
            x
        } else {
            0.0
        };
    }
    // a start within a factor of 2 from the exponent, then Newton
    let mut g = f64::from_bits(((x.to_bits() >> 1) + (1023u64 << 51)) & 0x7fff_ffff_ffff_ffff);
    for _ in 0..8 {
        g = 0.5 * (g + x / g);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(floor(2.7), 2.0);
        assert_eq!(floor(-2.2), -3.0);
        assert_eq!(ceil(2.1), 3.0);
        assert_eq!(ceil(-2.7), -2.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -3.0);
        assert_eq!(floor(5.0), 5.0);
        for v in [1e-9, 0.25, 2.0, 3.0, 10.0, 1234.5678, 1e12] {
            let s = sqrt(v);
            assert!(abs(s * s - v) <= 1e-12 * v.max(1.0), "{v} {s}");
        }
        assert_eq!(sqrt(0.0), 0.0);
    }
}
