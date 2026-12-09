//! Float helpers `core` lacks without `std`, and exact sums.
//!
//! Means and variances are summed exactly: every answer is a short decimal
//! (`3`, `3.5`, `-2`), so it is an integer over a power of ten, and the sum
//! of those integers fits an `i128`. The mean is then the one `f64` nearest
//! the exact quotient. pandas sums in floating point (pairwise), so its mean
//! can be one unit in the last place away; the rounded figures of the report
//! are those of the exact value.
use alloc::string::String;
use core::fmt::Write as _;

pub(crate) fn abs(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

pub(crate) fn floor(x: f64) -> f64 {
    if !x.is_finite() || abs(x) >= 4.5e15 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// Round half away from zero (as `f64::round`).
pub(crate) fn round(x: f64) -> f64 {
    if x < 0.0 { -floor(-x + 0.5) } else { floor(x + 0.5) }
}

/// The fractional part (as `f64::fract`).
pub(crate) fn fract(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if abs(x) >= 4.5e15 {
        return 0.0;
    }
    x - (x as i64 as f64)
}

/// Square root: Newton from an exponent guess, then one correction with
/// the residual `x - g²` computed exactly (Dekker's product), which lands on
/// the correctly rounded root except in vanishingly rare near-ties.
pub(crate) fn sqrt(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 || x == f64::INFINITY {
        return x;
    }
    let mut g = f64::from_bits(((x.to_bits() >> 1) + (1023u64 << 51)) & 0x7fff_ffff_ffff_ffff);
    for _ in 0..8 {
        g = 0.5 * (g + x / g);
    }
    if !(1e-150..1e150).contains(&g) {
        return g;
    }
    let (p, e) = two_prod(g, g);
    let r = (x - p) - e;
    g + r / (2.0 * g)
}

/// `a * b` as `p + e` exactly (Veltkamp split, no fused multiply-add).
fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let split = |v: f64| {
        let c = 134_217_729.0 * v;
        let hi = c - (c - v);
        (hi, v - hi)
    };
    let p = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    (p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

/// `x` as `m / 10^k` from its shortest decimal (the text it was read from,
/// for answers like `3.5`). `None` for long or odd values.
pub(crate) fn decimal_of(x: f64) -> Option<(i128, u32)> {
    if !x.is_finite() {
        return None;
    }
    let mut s = String::new();
    let _ = write!(s, "{x}");
    let (neg, body) = match s.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, s.as_str()),
    };
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    if int.len() + frac.len() > 24 || frac.len() > 9 {
        return None;
    }
    let mut m: i128 = 0;
    for b in int.bytes().chain(frac.bytes()) {
        if !b.is_ascii_digit() {
            return None;
        }
        m = m.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
    }
    Some((if neg { -m } else { m }, frac.len() as u32))
}

/// The `f64` nearest `num / den` (`den > 0`): 40 significant digits by long
/// division, a sticky digit when the division is not exact, then the
/// correctly rounded decimal reader of `core`.
pub(crate) fn ratio(num: i128, den: i128) -> f64 {
    if den <= 0 {
        return f64::NAN;
    }
    let d = den as u128;
    let n = num.unsigned_abs();
    if d > u128::MAX / 16 {
        return num as f64 / den as f64;
    }
    let mut s = String::new();
    if num < 0 {
        s.push('-');
    }
    let q = n / d;
    let mut r = n % d;
    let _ = write!(s, "{q}");
    let mut sig = if q == 0 { 0 } else { s.trim_start_matches('-').len() };
    s.push('.');
    let mut frac = 0;
    while r != 0 && sig < 40 && frac < 400 {
        r *= 10;
        let digit = (r / d) as u8;
        r %= d;
        s.push(char::from(b'0' + digit));
        frac += 1;
        if sig > 0 || digit != 0 {
            sig += 1;
        }
    }
    if r != 0 {
        s.push('1');
    }
    s.parse().unwrap_or(f64::NAN)
}

/// Exact sums of `xs` as decimals: `(Σm, Σm², k)` with every `x = m / 10^k`.
pub(crate) fn exact_sums(xs: &[f64]) -> Option<(i128, i128, u32)> {
    let mut ds = alloc::vec::Vec::with_capacity(xs.len());
    let mut k = 0;
    for &x in xs {
        let (m, s) = decimal_of(x)?;
        k = k.max(s);
        ds.push((m, s));
    }
    let (mut sum, mut sq) = (0i128, 0i128);
    for (m, s) in ds {
        let m = m.checked_mul(10i128.checked_pow(k - s)?)?;
        if m.unsigned_abs() > 1_000_000_000_000_000 {
            return None;
        }
        sum = sum.checked_add(m)?;
        sq = sq.checked_add(m.checked_mul(m)?)?;
    }
    Some((sum, sq, k))
}

/// Mean and sample variance (n - 1) of `xs`, exact when the values are
/// short decimals, otherwise compensated floating sums.
pub(crate) fn mean_var(xs: &[f64]) -> (f64, Option<f64>) {
    let n = xs.len() as i128;
    if let Some((sum, sq, k)) = exact_sums(xs) {
        let scale = 10i128.pow(k);
        let mean = n.checked_mul(scale).map(|d| ratio(sum, d));
        let var = if n >= 2 {
            n.checked_mul(sq)
                .and_then(|a| a.checked_sub(sum.checked_mul(sum)?))
                .and_then(|num| Some((num, n.checked_mul(n - 1)?.checked_mul(scale.checked_mul(scale)?)?)))
                .map(|(num, den)| ratio(num, den))
        } else {
            None
        };
        if let Some(m) = mean {
            if n < 2 || var.is_some() {
                return (m, var);
            }
        }
    }
    // Neumaier sums
    let fsum = |it: &mut dyn Iterator<Item = f64>| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for x in it {
            let t = s + x;
            c += if abs(s) >= abs(x) { (s - t) + x } else { (x - t) + s };
            s = t;
        }
        s + c
    };
    let mean = fsum(&mut xs.iter().copied()) / xs.len() as f64;
    let var = (xs.len() >= 2).then(|| fsum(&mut xs.iter().map(|x| (x - mean) * (x - mean))) / (xs.len() - 1) as f64);
    (mean, var)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    fn std_sqrt(v: f64) -> f64 {
        v.sqrt()
    }

    #[test]
    fn helpers() {
        assert_eq!(floor(2.7), 2.0);
        assert_eq!(floor(-2.2), -3.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -3.0);
        assert_eq!(fract(3.25), 0.25);
        assert_eq!(sqrt(16.0), 4.0);
        assert_eq!(sqrt(2.0), core::f64::consts::SQRT_2);
        // the correctly rounded root, checked against std on many values
        let mut x = 1.0e-9f64;
        while x < 1.0e9 {
            for k in 0..50u64 {
                let v = f64::from_bits(x.to_bits() + k * 7919);
                assert_eq!(sqrt(v), std_sqrt(v), "{v}");
            }
            x *= 1.37;
        }
        assert_eq!(decimal_of(3.5), Some((35, 1)));
        assert_eq!(decimal_of(-12.0), Some((-12, 0)));
        assert_eq!(ratio(1, 3), 1.0 / 3.0);
        assert_eq!(ratio(769, 200), 3.845);
        assert_eq!(ratio(-7, 2), -3.5);
        let (m, v) = mean_var(&[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(m, 2.5);
        assert_eq!(v, Some(5.0 / 3.0));
        let (m, _) = mean_var(&[0.1, 0.2, 0.3]);
        assert_eq!(m, 0.2);
    }
}
