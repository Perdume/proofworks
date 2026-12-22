//! Exact decimals: a coefficient and a display scale (`c * 10^-s`).
//!
//! PostgreSQL's `numeric` prints as many decimals as its display scale says (`1.50`), Oracle's
//! `NUMBER` has none (`1.5`), so the scale is kept through arithmetic and only the printers and
//! the comparison ignore it.

use core::cmp::Ordering;

/// `c * 10^-s`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dec {
    /// Coefficient.
    pub c: i128,
    /// Digits after the point.
    pub s: u32,
}

/// `10^n` for `n <= 38`.
pub fn pow10(n: u32) -> i128 {
    10i128.pow(n)
}

/// Digits of `v` (0 has none).
fn digits(mut v: u128) -> u32 {
    let mut n = 0;
    while v > 0 {
        v /= 10;
        n += 1;
    }
    n
}

/// `a / b` rounded half away from zero.
fn div_round(a: i128, b: i128) -> i128 {
    let (q, r) = (a / b, a % b);
    if r.unsigned_abs() >= b.unsigned_abs() - r.unsigned_abs() {
        if (a < 0) == (b < 0) { q + 1 } else { q - 1 }
    } else {
        q
    }
}

impl Dec {
    /// Zero.
    pub const ZERO: Dec = Dec { c: 0, s: 0 };
    /// One.
    pub const ONE: Dec = Dec { c: 1, s: 0 };

    /// An integer.
    pub fn int(v: i64) -> Dec {
        Dec { c: v as i128, s: 0 }
    }

    /// Parse `[+-]digits[.digits][e[+-]digits]`. `None` when it is not such a number or does not fit.
    pub fn parse(t: &str) -> Option<Dec> {
        let b = t.as_bytes();
        let mut i = 0;
        let mut neg = false;
        if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
            neg = b[i] == b'-';
            i += 1;
        }
        let (mut c, mut s, mut any, mut dot) = (0i128, 0i64, false, false);
        while i < b.len() {
            match b[i] {
                d @ b'0'..=b'9' => {
                    c = c.checked_mul(10)?.checked_add((d - b'0') as i128)?;
                    s += dot as i64;
                    any = true;
                }
                b'.' if !dot => dot = true,
                _ => break,
            }
            i += 1;
        }
        if !any {
            return None;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let e: i64 = t[i + 1..].parse().ok()?;
            if e.abs() > 60 {
                return None;
            }
            s -= e;
            i = b.len();
        }
        if i != b.len() {
            return None;
        }
        if s < 0 {
            c = c.checked_mul(10i128.checked_pow((-s) as u32)?)?;
            s = 0;
        }
        if s > 38 {
            return None;
        }
        Some(Dec { c: if neg { -c } else { c }, s: s as u32 })
    }

    /// Without trailing zeros after the point.
    pub fn norm(mut self) -> Dec {
        while self.s > 0 && self.c % 10 == 0 {
            self.c /= 10;
            self.s -= 1;
        }
        self
    }

    /// The same value with scale `s` (rounded half away from zero when digits are lost).
    pub fn round(self, s: i32) -> Option<Dec> {
        if s >= 0 {
            let s = s as u32;
            if s >= self.s {
                let c = if s - self.s <= 38 { self.c.checked_mul(pow10(s - self.s)) } else { None };
                // Too many digits to write out: the value is unchanged, keep it as it is.
                return Some(c.map_or(self, |c| Dec { c, s }));
            }
            let d = self.s - s;
            Some(if d > 38 { Dec { c: 0, s } } else { Dec { c: div_round(self.c, pow10(d)), s } })
        } else {
            let d = self.s + (-s) as u32;
            if d > 38 {
                return Some(Dec::ZERO);
            }
            Some(Dec { c: div_round(self.c, pow10(d)).checked_mul(10i128.checked_pow((-s) as u32)?)?, s: 0 })
        }
    }

    /// Cut to scale `s` (towards zero).
    pub fn trunc(self, s: i32) -> Dec {
        if s >= self.s as i32 {
            return self;
        }
        let d = (self.s as i32 - s) as u32;
        if d > 38 {
            return Dec::ZERO;
        }
        let q = self.c / pow10(d);
        if s >= 0 { Dec { c: q, s: s as u32 } } else { Dec { c: q * pow10((-s) as u32), s: 0 } }
    }

    /// Largest integer not above.
    pub fn floor(self) -> Dec {
        Dec { c: self.c.div_euclid(pow10(self.s)), s: 0 }
    }

    /// Smallest integer not below.
    pub fn ceil(self) -> Dec {
        Dec { c: -(-self.c).div_euclid(pow10(self.s)), s: 0 }
    }

    /// Is it a whole number?
    pub fn is_int(self) -> bool {
        self.c % pow10(self.s) == 0
    }

    /// The whole number, if it is one and fits.
    pub fn to_i64(self) -> Option<i64> {
        if self.is_int() { i64::try_from(self.c / pow10(self.s)).ok() } else { None }
    }

    fn align(self, o: Dec) -> Option<(i128, i128, u32)> {
        let s = self.s.max(o.s);
        Some((self.c.checked_mul(pow10(s - self.s))?, o.c.checked_mul(pow10(s - o.s))?, s))
    }

    /// Fewer decimals, so that a product or an aligned sum fits.
    fn shorter(self, by: u32) -> Dec {
        self.round(self.s.saturating_sub(by) as i32).unwrap_or(self)
    }

    /// Sum.
    pub fn add(self, o: Dec) -> Option<Dec> {
        if let Some((a, b, s)) = self.align(o) {
            if let Some(c) = a.checked_add(b) {
                return Some(Dec { c, s });
            }
        }
        if self.s == 0 && o.s == 0 {
            return None;
        }
        self.shorter(4).add(o.shorter(4))
    }

    /// Negated.
    pub fn neg(self) -> Dec {
        Dec { c: -self.c, s: self.s }
    }

    /// Difference.
    pub fn sub(self, o: Dec) -> Option<Dec> {
        self.add(o.neg())
    }

    /// Product.
    pub fn mul(self, o: Dec) -> Option<Dec> {
        if self.s + o.s <= 38 {
            if let Some(c) = self.c.checked_mul(o.c) {
                return Some(Dec { c, s: self.s + o.s });
            }
        }
        if self.s == 0 && o.s == 0 {
            return None;
        }
        if self.s >= o.s { self.shorter(2).mul(o) } else { self.mul(o.shorter(2)) }
    }

    /// Quotient with `s` decimals, rounded half away from zero. `None`: divisor 0 or too large.
    pub fn div(self, o: Dec, s: u32) -> Option<Dec> {
        if o.c == 0 {
            return None;
        }
        // self.c/10^a / (o.c/10^b) * 10^s = self.c * 10^(s + b - a) / o.c
        let e = s as i32 + o.s as i32 - self.s as i32;
        if e >= 0 {
            let p = if e <= 38 { self.c.checked_mul(pow10(e as u32)) } else { None };
            match p {
                Some(n) => Some(Dec { c: div_round(n, o.c), s }),
                None if s > 0 => self.div(o, s - 1),
                None => None,
            }
        } else {
            Some(Dec { c: div_round(self.c, o.c.checked_mul(pow10((-e) as u32))?), s })
        }
    }

    /// PostgreSQL's quotient: `select_div_scale` picks the scale from the leading base-10000
    /// digits so that at least 16 significant digits come out.
    pub fn div_pg(self, o: Dec) -> Option<Dec> {
        let lead = |d: Dec| -> (i32, i128) {
            if d.c == 0 {
                return (0, 0);
            }
            // The value's base-10000 digits, aligned at the point.
            let pad = (4 - d.s % 4) % 4;
            let mut v = d.c.unsigned_abs();
            let mut w = -(((d.s + pad) / 4) as i32);
            let p = 10u128.pow(pad);
            if v.checked_mul(p).is_none() {
                return (0, 1);
            }
            v *= p;
            while v >= 10_000 {
                v /= 10_000;
                w += 1;
            }
            (w, v as i128)
        };
        let ((w1, f1), (w2, f2)) = (lead(self), lead(o));
        let mut q = w1 - w2;
        if f1 <= f2 {
            q -= 1;
        }
        let s = (16 - q * 4).max(self.s as i32).max(o.s as i32).max(0) as u32;
        self.div(o, s.min(37))
    }

    /// Oracle's quotient: as many digits as fit here (38; the server keeps 40).
    pub fn div_ora(self, o: Dec) -> Option<Dec> {
        if o.c == 0 {
            return None;
        }
        // Digits before the point of the quotient decide how many decimals fit.
        let mag = digits(self.c.unsigned_abs()) as i32 - self.s as i32 - (digits(o.c.unsigned_abs()) as i32 - o.s as i32);
        let s = (36 - mag.max(0)).clamp(0, 37) as u32;
        self.div(o, s).map(Dec::norm)
    }

    /// Remainder with the sign of the dividend. `None` for divisor 0.
    pub fn rem(self, o: Dec) -> Option<Dec> {
        if o.c == 0 {
            return None;
        }
        let (a, b, s) = self.align(o)?;
        Some(Dec { c: a % b, s })
    }

    /// Whole-number quotient towards zero.
    pub fn idiv(self, o: Dec) -> Option<Dec> {
        let (a, b, _) = self.align(o)?;
        a.checked_div(b).map(|c| Dec { c, s: 0 })
    }

    /// `self` to a whole power.
    pub fn powi(self, n: i64) -> Option<Dec> {
        if !(0..=200).contains(&n) {
            return None;
        }
        let mut r = Dec::ONE;
        for _ in 0..n {
            r = r.mul(self)?;
        }
        Some(r)
    }

    /// Nearest double.
    pub fn to_f64(self) -> f64 {
        self.c as f64 / 10f64.powi(self.s as i32)
    }

    /// A double, to 15 significant digits.
    pub fn from_f64(v: f64) -> Option<Dec> {
        if !v.is_finite() {
            return None;
        }
        Dec::parse(&format!("{v:.14e}")).map(Dec::norm)
    }

    /// Absolute value.
    pub fn abs(self) -> Dec {
        Dec { c: self.c.abs(), s: self.s }
    }

    /// With every decimal of the display scale: PostgreSQL's text form (`1.50`, `0.5`).
    pub fn text_pg(self) -> String {
        let a = self.c.unsigned_abs().to_string();
        let sign = if self.c < 0 { "-" } else { "" };
        let s = self.s as usize;
        if s == 0 {
            return format!("{sign}{a}");
        }
        let a = if a.len() <= s { format!("{}{a}", "0".repeat(s + 1 - a.len())) } else { a };
        format!("{sign}{}.{}", &a[..a.len() - s], &a[a.len() - s..])
    }

    /// Oracle's text form: no trailing zeros, no zero before the point (`.5`, `-.5`).
    pub fn text_ora(self) -> String {
        let t = self.norm().text_pg();
        if let Some(r) = t.strip_prefix("0.") {
            format!(".{r}")
        } else if let Some(r) = t.strip_prefix("-0.") {
            format!("-.{r}")
        } else {
            t
        }
    }
}

impl PartialOrd for Dec {
    fn partial_cmp(&self, o: &Dec) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// By value. `1.0` and `1.00` compare as equal here although `==` (which sees the display
/// scale) tells them apart; use [`Dec::norm`] first where that matters.
impl Ord for Dec {
    fn cmp(&self, o: &Dec) -> Ordering {
        match self.align(*o) {
            Some((a, b, _)) => a.cmp(&b),
            None => {
                // Different magnitudes: compare whole parts, then doubles.
                let (a, b) = (self.c / pow10(self.s), o.c / pow10(o.s));
                a.cmp(&b).then(self.to_f64().total_cmp(&o.to_f64()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec {
        Dec::parse(s).unwrap()
    }

    #[test]
    fn arithmetic() {
        assert_eq!(d("1.5").add(d("2.25")).unwrap().text_pg(), "3.75");
        assert_eq!(d("1.50").text_pg(), "1.50");
        assert_eq!(d("1.50").text_ora(), "1.5");
        assert_eq!(d("0.5").text_ora(), ".5");
        assert_eq!(d("-0.50").text_ora(), "-.5");
        assert_eq!(d("1").div_pg(d("3")).unwrap().text_pg(), "0.33333333333333333333");
        assert_eq!(d("5").div_pg(d("2")).unwrap().text_pg(), "2.5000000000000000");
        assert_eq!(d("5").div_ora(d("2")).unwrap().text_ora(), "2.5");
        assert_eq!(d("2.5").round(0).unwrap(), d("3"));
        assert_eq!(d("-2.5").round(0).unwrap(), d("-3"));
        assert_eq!(d("1234.567").round(-2).unwrap(), d("1200"));
        assert_eq!(d("-1.55").trunc(1).text_ora(), "-1.5");
        assert_eq!(d("-1.5").ceil(), d("-1"));
        assert_eq!(d("-1.5").floor(), d("-2"));
        assert_eq!(d("-5").rem(d("3")).unwrap(), d("-2"));
        assert!(d("1.0") <= d("1.00") && d("1.00") <= d("1.0"));
        assert_eq!(d("1e3"), d("1000"));
        assert_eq!(d(".5"), d("0.5"));
        assert!(Dec::parse("1a").is_none() && Dec::parse("").is_none() && Dec::parse(".").is_none());
    }
}
