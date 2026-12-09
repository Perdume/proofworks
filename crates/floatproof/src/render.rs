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

/// zmij 1.0.23 / serde_json style for a finite value: positional with a
/// trailing `.0` for integers when the scientific exponent is in `fixed`, else
/// `d.ddde+XX` / `de-XX`. `fixed` is -5..=15 for f64 and -6..=12 for f32.
pub fn zmij_style<W: Write>(w: &mut W, neg: bool, digits: u64, exp: i32, fixed: (i32, i32)) -> fmt::Result {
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
    if sci >= fixed.0 && sci <= fixed.1 {
        let min_frac = if exp >= 0 { 1 } else { 0 };
        return positional(w, digits, exp, min_frac);
    }
    let (first, rest) = ds.split_at(1);
    w.write_str(first)?;
    if !rest.is_empty() {
        w.write_char('.')?;
        w.write_str(rest)?;
    }
    write!(w, "e{}{}", if sci >= 0 { '+' } else { '-' }, sci.unsigned_abs())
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
