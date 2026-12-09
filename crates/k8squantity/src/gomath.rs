//! Literal ports of the int64 helpers in apimachinery `pkg/api/resource/math.go`.
//!
//! Every function keeps Go's exact behavior, including int32 wrap-around in
//! `Scale` arithmetic, so the callers can stay line-for-line comparable with
//! the Go source.

pub(crate) const MOST_NEGATIVE: i64 = i64::MIN;

/// `int64Add`: a+b, or None on overflow.
pub(crate) fn int64_add(a: i64, b: i64) -> Option<i64> {
    let c = a.wrapping_add(b);
    if a > 0 && b > 0 {
        if c < 0 {
            return None;
        }
    } else if a < 0 && b < 0 {
        if c > 0 {
            return None;
        }
        if a == MOST_NEGATIVE && b == MOST_NEGATIVE {
            return None;
        }
    }
    Some(c)
}

/// `int64Multiply`: a*b, or None on overflow.
pub(crate) fn int64_multiply(a: i64, b: i64) -> Option<i64> {
    if a == 0 || b == 0 || a == 1 || b == 1 {
        return Some(a.wrapping_mul(b));
    }
    if a == MOST_NEGATIVE || b == MOST_NEGATIVE {
        return None;
    }
    let c = a.wrapping_mul(b);
    if c.wrapping_div(b) == a { Some(c) } else { None }
}

/// `int64MultiplyScale` (also covers `...Scale10/100/1000`): b > 1.
/// Returns Go's (value, ok); on overflow the value is the wrapped product
/// (or 0 for `MinInt64`), which some callers use anyway.
pub(crate) fn int64_multiply_scale(a: i64, b: i64) -> (i64, bool) {
    if a == 0 || a == 1 {
        return (a.wrapping_mul(b), true);
    }
    if a == MOST_NEGATIVE && b != 1 {
        return (0, false);
    }
    let c = a.wrapping_mul(b);
    (c, c.wrapping_div(b) == a)
}

/// `positiveScaleInt64`: base * 10^scale and ok. The fixed cases (1, 2, 3, 6,
/// 9) return the wrapped product on overflow, the loop returns 0; a negative
/// scale (int32 wrap-around) returns `base`. All exactly as Go.
pub(crate) fn positive_scale_int64(base: i64, scale: i32) -> (i64, bool) {
    match scale {
        0 => (base, true),
        1 => int64_multiply_scale(base, 10),
        2 => int64_multiply_scale(base, 100),
        3 => int64_multiply_scale(base, 1000),
        6 => int64_multiply_scale(base, 1_000_000),
        9 => int64_multiply_scale(base, 1_000_000_000),
        _ => {
            if base == 0 {
                // Go loops `scale` times on 0 and returns (0, true).
                return (0, true);
            }
            let mut value = base;
            let mut i: i32 = 0;
            while i < scale {
                let (v, ok) = int64_multiply_scale(value, 10);
                if !ok {
                    return (0, false);
                }
                value = v;
                i += 1;
            }
            (value, true)
        }
    }
}

/// `negativeScaleInt64`: base / 10^scale rounded away from zero, and whether exact.
pub(crate) fn negative_scale_int64(base: i64, scale: i32) -> (i64, bool) {
    if scale == 0 {
        return (base, true);
    }
    let mut value = base;
    let mut fraction = false;
    let mut i: i32 = 0;
    while i < scale {
        if !fraction && value % 10 != 0 {
            fraction = true;
        }
        value /= 10;
        if value == 0 {
            if fraction {
                return (if base > 0 { 1 } else { -1 }, false);
            }
            return (0, true);
        }
        i += 1;
    }
    if fraction {
        if base > 0 {
            value += 1;
        } else {
            value -= 1;
        }
    }
    (value, !fraction)
}

/// `pow10Int64`.
pub(crate) fn pow10_int64(b: i64) -> i64 {
    if (0..=18).contains(&b) { 10i64.pow(b as u32) } else { 0 }
}

/// Outcome of a Go operation that can panic at run time.
pub(crate) type GoResult<T> = Result<T, crate::GoPanic>;

/// `divideByScaleInt64`: (result, remainder, exact). Panics (integer divide by
/// zero) when `scale` is negative, which only int32 wrap-around produces.
pub(crate) fn divide_by_scale_int64(base: i64, scale: i32) -> GoResult<(i64, i64, bool)> {
    if scale == 0 {
        return Ok((base, 0, true));
    }
    if scale >= 18 {
        return Ok((0, base, false));
    }
    let divisor = pow10_int64(i64::from(scale));
    if divisor == 0 {
        return Err(crate::GoPanic::IntegerDivideByZero);
    }
    Ok((base / divisor, base % divisor, true))
}

/// `removeInt64Factors`.
pub(crate) fn remove_int64_factors(value: i64, base: i64) -> (i64, i32) {
    let mut times: i32 = 0;
    let mut result = value;
    let negative = result < 0;
    if negative {
        result = result.wrapping_neg();
    }
    while result >= base && result % base == 0 {
        times = times.wrapping_add(1);
        result /= base;
    }
    if negative {
        result = result.wrapping_neg();
    }
    (result, times)
}

/// Go's `int64(f)` for a float64 on amd64 (CVTTSD2SQ): truncation, and
/// `math.MinInt64` for NaN or anything out of range.
pub(crate) fn go_f64_to_i64_amd64(f: f64) -> i64 {
    if f.is_nan() || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f) {
        i64::MIN
    } else {
        f as i64
    }
}

const POW10TAB: [f64; 32] = [
    1e00, 1e01, 1e02, 1e03, 1e04, 1e05, 1e06, 1e07, 1e08, 1e09, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18,
    1e19, 1e20, 1e21, 1e22, 1e23, 1e24, 1e25, 1e26, 1e27, 1e28, 1e29, 1e30, 1e31,
];
const POW10POSTAB32: [f64; 10] = [1e00, 1e32, 1e64, 1e96, 1e128, 1e160, 1e192, 1e224, 1e256, 1e288];
const POW10NEGTAB32: [f64; 11] = [1e-00, 1e-32, 1e-64, 1e-96, 1e-128, 1e-160, 1e-192, 1e-224, 1e-256, 1e-288, 1e-320];

/// Go's `math.Pow10`, table for table.
pub(crate) fn go_pow10(n: i64) -> f64 {
    if (0..=308).contains(&n) {
        let n = n as usize;
        return POW10POSTAB32[n / 32] * POW10TAB[n % 32];
    }
    if (-323..=0).contains(&n) {
        let n = (-n) as usize;
        return POW10NEGTAB32[n / 32] / POW10TAB[n % 32];
    }
    if n > 0 { f64::INFINITY } else { 0.0 }
}
