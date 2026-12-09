//! Small integer helpers: square roots and Otsu's threshold.
use alloc::vec::Vec;

/// Floor of the square root.
pub(crate) fn isqrt(v: u64) -> u64 {
    if v < 2 {
        return v;
    }
    // Newton from above: x(k+1) = (x + v / x) / 2 decreases to floor(sqrt(v))
    let mut x = 1u64 << (64 - v.leading_zeros()).div_ceil(2);
    loop {
        let y = (x + v / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Rounded square roots of 0..=max.
pub(crate) fn sqrt_table(max: usize) -> Vec<u16> {
    let mut t = Vec::with_capacity(max + 1);
    let mut s = 0usize;
    for i in 0..=max {
        // round(sqrt(i)) = s while i < s^2 + s + 1/4, i.e. i <= s^2 + s
        while i > s * s + s {
            s += 1;
        }
        t.push(s as u16);
    }
    t
}

/// Otsu's threshold of a 256-bin histogram: the cut `t` (values `>= t` are the
/// upper class) that maximises the between-class variance; on a plateau (two
/// clean modes with nothing between) the middle of the plateau. An empty
/// histogram gives 128, a histogram with one value gives 1.
///
/// The variance is compared in `f64` with basic operations only (IEEE 754
/// rounding, the same on every target).
pub fn otsu(hist: &[u64; 256]) -> u8 {
    let total: u64 = hist.iter().sum::<u64>();
    if total == 0 {
        return 128;
    }
    let total = total as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut wb, mut sb, mut best) = (0f64, 0f64, -1f64);
    let (mut first, mut last) = (0usize, 0usize);
    for (i, &c) in hist.iter().enumerate() {
        wb += c as f64;
        sb += i as f64 * c as f64;
        if wb == 0.0 {
            continue;
        }
        let wf = total - wb;
        if wf <= 0.0 {
            break;
        }
        // (sum wb - total sb)^2 / (wb wf) = total^2 x between-class variance
        let d = sum * wb - total * sb;
        let v = d / wb * (d / wf);
        if v > best * (1.0 + 1e-9) {
            best = v;
            first = i;
            last = i;
        } else if v >= best * (1.0 - 1e-9) {
            last = i;
        }
    }
    ((first + last) / 2 + 1).min(255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqrt_exact() {
        for v in (0u64..200_000).chain([u64::MAX, u64::MAX - 1, 1 << 62, (1 << 32) - 1, 1 << 32]) {
            let r = isqrt(v);
            assert!(r * r <= v, "{v}");
            assert!((r + 1).checked_mul(r + 1).is_none_or(|q| q > v), "{v}");
        }
        let t = sqrt_table(3 * 255 * 255);
        for (i, &s) in t.iter().enumerate() {
            let s = s as f64;
            assert!(((i as f64).sqrt() - s).abs() <= 0.5 + 1e-9, "{i}");
        }
    }

    #[test]
    fn otsu_two_modes() {
        let mut h = [0u64; 256];
        h[10] = 1000;
        h[200] = 100;
        // plateau between the modes: its middle
        assert_eq!(otsu(&h), ((10 + 199) / 2 + 1) as u8);
        assert_eq!(otsu(&[0; 256]), 128);
        let mut one = [0u64; 256];
        one[77] = 5;
        assert_eq!(otsu(&one), 1); // a single value: no split, first bin
        let mut big = [0u64; 256];
        big[0] = u64::MAX / 4;
        big[255] = u64::MAX / 4;
        assert_eq!(otsu(&big), 128);
    }
}
