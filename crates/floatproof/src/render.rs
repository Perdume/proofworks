//! Text rendering of a shortest decimal, in the styles of Rust's std (`{}`,
//! `{:?}`, `{:e}`) and of zmij/serde_json. No allocation: output goes to any
//! `core::fmt::Write`, and [`Buf`] is a stack buffer for callers that want a
//! `&str`.

use core::fmt::{self, Write};

/// A small stack buffer (enough for any f64 in any style here).
pub struct Buf {
    bytes: [u8; 400],
    len: usize,
}

impl Buf {
    pub const fn new() -> Buf {
        Buf { bytes: [0; 400], len: 0 }
    }
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever written.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl Default for Buf {
    fn default() -> Self {
        Buf::new()
    }
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.bytes.len() {
            return Err(fmt::Error);
        }
        self.bytes[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

/// ASCII digits of `d` (at least one digit).
fn digit_str(d: u64, out: &mut [u8; 20]) -> &str {
    let mut i = out.len();
    let mut v = d;
    loop {
        i -= 1;
        out[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    core::str::from_utf8(&out[i..]).unwrap_or("0")
}

fn zeros<W: Write>(w: &mut W, n: i32) -> fmt::Result {
    for _ in 0..n.max(0) {
        w.write_char('0')?;
    }
    Ok(())
}

/// Positional `digits * 10^exp` without sign, with at least `min_frac`
/// fractional digits (std `{}` uses 0, `{:?}` uses 1).
pub fn positional<W: Write>(w: &mut W, digits: u64, exp: i32, min_frac: i32) -> fmt::Result {
    let mut buf = [0u8; 20];
    let ds = digit_str(digits, &mut buf);
    let n = ds.len() as i32;
    if digits == 0 {
        w.write_char('0')?;
        if min_frac > 0 {
            w.write_char('.')?;
            zeros(w, min_frac)?;
        }
        return Ok(());
    }
    if exp >= 0 {
        w.write_str(ds)?;
        zeros(w, exp)?;
        if min_frac > 0 {
            w.write_char('.')?;
            zeros(w, min_frac)?;
        }
    } else if n > -exp {
        let (ip, fp) = ds.split_at((n + exp) as usize);
        w.write_str(ip)?;
        w.write_char('.')?;
        w.write_str(fp)?;
        zeros(w, min_frac - fp.len() as i32)?;
    } else {
        w.write_str("0.")?;
        zeros(w, -exp - n)?;
        w.write_str(ds)?;
        zeros(w, min_frac - (-exp))?;
    }
    Ok(())
}

/// Scientific `d.ddde<exp>` without sign, std style (`1e0`, `6.5e-8`, `1e16`).
pub fn scientific<W: Write>(w: &mut W, digits: u64, exp: i32, upper: bool) -> fmt::Result {
    let mut buf = [0u8; 20];
    let ds = digit_str(digits, &mut buf);
    let (first, rest) = ds.split_at(1);
    w.write_str(first)?;
    if !rest.is_empty() {
        w.write_char('.')?;
        w.write_str(rest)?;
    }
    let e = if digits == 0 { 0 } else { exp + rest.len() as i32 };
    write!(w, "{}{}", if upper { 'E' } else { 'e' }, e)
}

/// A deliberate defect injected into [`zmij_style`], so that `floatproof
/// zmij-render mutate` can show the rendering certificate rejects a wrong
/// writer (0 = faithful). See [`RENDER_MUTATIONS`].
pub static RENDER_MUTATION: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The injected rendering defects.
pub const RENDER_MUTATIONS: [&str; 3] = [
    "exponent boundary off by one (scientific from 1e15 instead of 1e16)",
    "zero fill missing (0.001234 written as 0.1234)",
    "negative exponent written with '+'",
];

/// zmij 1.0.23 / serde_json style for a finite value, written from zmij's own
/// format rules (PROOF.md section 7), not from its code. With `n` significant
/// digits `d1 d2 .. dn` and scientific exponent `E` (`d1.d2..dn * 10^E`):
///
/// * `E` in `fixed` (-5..=15 for f64, -6..=12 for f32), positional:
///   * `n - 1 <= E` (an integer): the digits, `E + 1 - n` zeros, `.0`;
///   * `0 <= E < n - 1`: `d1..d(E+1)`, `.`, the remaining digits;
///   * `E < 0`: `0.`, `-E - 1` zeros, the digits;
/// * otherwise scientific: `d1`, then `.` and `d2..dn` if `n > 1`, then `e`,
///   `+` or `-`, and `|E|` without leading zeros (`1e+16`, `1.5e-7`).
///
/// A negative value gets a leading `-`; zero is `0.0` (`-0.0`).
pub fn zmij_style<W: Write>(w: &mut W, neg: bool, digits: u64, exp: i32, fixed: (i32, i32)) -> fmt::Result {
    let m = RENDER_MUTATION.load(core::sync::atomic::Ordering::Relaxed);
    if neg {
        w.write_char('-')?;
    }
    if digits == 0 {
        return w.write_str("0.0");
    }
    let mut buf = [0u8; 20];
    let ds = digit_str(digits, &mut buf);
    let n = ds.len() as i32;
    let sci = exp + n - 1;
    let top = if m == 1 { fixed.1 - 1 } else { fixed.1 };
    if sci >= fixed.0 && sci <= top {
        if n - 1 <= sci {
            w.write_str(ds)?;
            zeros(w, sci + 1 - n)?;
            return w.write_str(".0");
        }
        if sci >= 0 {
            let (ip, fp) = ds.split_at((sci + 1) as usize);
            w.write_str(ip)?;
            w.write_char('.')?;
            return w.write_str(fp);
        }
        w.write_str("0.")?;
        if m != 2 {
            zeros(w, -sci - 1)?;
        }
        return w.write_str(ds);
    }
    let (first, rest) = ds.split_at(1);
    w.write_str(first)?;
    if !rest.is_empty() {
        w.write_char('.')?;
        w.write_str(rest)?;
    }
    let sign = if sci >= 0 || m == 3 { '+' } else { '-' };
    write!(w, "e{sign}{}", sci.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn pos(d: u64, e: i32, m: i32) -> String {
        let mut s = String::new();
        positional(&mut s, d, e, m).unwrap();
        s
    }
    fn sci(d: u64, e: i32) -> String {
        let mut s = String::new();
        scientific(&mut s, d, e, false).unwrap();
        s
    }

    #[test]
    fn positional_and_scientific_match_std() {
        let mut s = 0x1234_5678u64;
        for _ in 0..50_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let x = f64::from_bits(s);
            if !x.is_finite() || x.abs() > 1e30 || x.abs() < 1e-30 {
                continue;
            }
            // Digits from std's own `{:e}` so that tie-breaking does not matter.
            let e = alloc::format!("{:e}", x.abs());
            let (m, ex) = e.split_once('e').unwrap();
            let frac = m.split_once('.').map_or("", |p| p.1);
            let d = crate::reference::Decimal {
                digits: m.replace('.', "").parse().unwrap(),
                exp: ex.parse::<i32>().unwrap() - frac.len() as i32,
            };
            let a = x.abs();
            assert_eq!(pos(d.digits, d.exp, 0), alloc::format!("{a}"));
            assert_eq!(sci(d.digits, d.exp), alloc::format!("{a:e}"));
        }
        assert_eq!(pos(0, 0, 1), "0.0");
        assert_eq!(pos(12, 0, 1), "12.0");
        assert_eq!(pos(12, -1, 1), "1.2");
        assert_eq!(pos(12, -4, 1), "0.0012");
        assert_eq!(sci(0, 0), "0e0");
        assert_eq!(sci(65, 3), "6.5e4");
    }
}
