//! The subset of `gopkg.in/inf.v0` `Dec` that apimachinery uses, with Go's
//! int32 `Scale` wrap-around kept. The unscaled value is a factored [`Big`],
//! so rescaling by 10^k is O(1) even for k near 2^31.

use crate::nat::{Big, TooLarge};
use crate::{GoPanic, MAX_DIGITS};
use core::cmp::Ordering;

/// `inf.Dec`: value = unscaled · 10^(−scale).
#[derive(Clone, Debug)]
pub(crate) struct Dec {
    pub(crate) unscaled: Big,
    pub(crate) scale: i32,
}

/// Failure of an emulated Go computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The Go code panics at run time on this input.
    Panic(GoPanic),
    /// The result needs more than [`crate::MAX_DIGITS`] decimal digits.
    TooLarge,
}

impl From<GoPanic> for Fault {
    fn from(p: GoPanic) -> Fault {
        Fault::Panic(p)
    }
}

impl From<TooLarge> for Fault {
    fn from(_: TooLarge) -> Fault {
        Fault::TooLarge
    }
}

/// inf's `exp10(x)` indexes a 64-entry cache with `int(x)` when `int(x) < 64`;
/// a negative `x` (only `-MinInt32` wrapped) is an out-of-range index panic.
fn exp10_index_check(x: i32) -> Result<u64, GoPanic> {
    if x < 0 { Err(GoPanic::IndexOutOfRange(x)) } else { Ok(x as u64) }
}

impl Dec {
    pub(crate) fn new(unscaled: Big, scale: i32) -> Dec {
        Dec { unscaled, scale }
    }

    pub(crate) fn sign(&self) -> i32 {
        self.unscaled.sign()
    }

    /// `rescale(newScale)`: truncating, as inf does inside `upscale`.
    pub(crate) fn rescale(&self, new_scale: i32) -> Result<Dec, GoPanic> {
        let shift = new_scale.wrapping_sub(self.scale);
        let mut u = self.unscaled.clone();
        if shift < 0 {
            let k = exp10_index_check(shift.wrapping_neg())?;
            u.div_pow10_trunc(k);
        } else if shift > 0 {
            u.mul_pow10(shift as u64);
        } else {
            return Ok(self.clone());
        }
        Ok(Dec::new(u, new_scale))
    }

    /// `upscale(a, b)`.
    fn upscale(a: &Dec, b: &Dec) -> Result<(Dec, Dec), GoPanic> {
        if a.scale == b.scale {
            return Ok((a.clone(), b.clone()));
        }
        if a.scale > b.scale {
            let bb = b.rescale(a.scale)?;
            return Ok((a.clone(), bb));
        }
        let aa = a.rescale(b.scale)?;
        Ok((aa, b.clone()))
    }

    /// `x.Cmp(y)` exactly as inf computes it (including scale wrap-around).
    pub(crate) fn go_cmp(&self, o: &Dec) -> Result<Ordering, GoPanic> {
        let (a, b) = Dec::upscale(self, o)?;
        Ok(a.unscaled.cmp_big(&b.unscaled))
    }

    /// Mathematically exact comparison.
    pub(crate) fn exact_cmp(&self, o: &Dec) -> Ordering {
        // a·10^-sa vs b·10^-sb  <=>  a·10^(sb) vs b·10^(sa) after removing min.
        let sa = i64::from(self.scale);
        let sb = i64::from(o.scale);
        let m = sa.min(sb);
        let mut a = self.unscaled.clone();
        let mut b = o.unscaled.clone();
        a.mul_pow10((sb - m) as u64);
        b.mul_pow10((sa - m) as u64);
        a.cmp_big(&b)
    }

    /// `z.Round(x, s, inf.RoundUp)` (away from zero).
    pub(crate) fn round_up(&self, s: i32) -> Result<Dec, GoPanic> {
        let shift = s.wrapping_sub(self.scale);
        let mut u = self.unscaled.clone();
        if shift > 0 {
            u.mul_pow10(shift as u64);
        } else if shift < 0 {
            let k = exp10_index_check(shift.wrapping_neg())?;
            let neg = u.neg;
            if u.div_pow10_trunc(k) {
                // remainder != 0: add sign(rem)·sign(divisor) = sign(x), away from zero.
                let mut m = u.abs();
                m.coef.add_small(1);
                u = Big { neg, coef: m.coef, zeros: 0 };
            }
        }
        Ok(Dec::new(u, s))
    }

    /// `z.Add(x, y)` / `z.Sub(x, y)`.
    pub(crate) fn add(&self, o: &Dec, negate_o: bool) -> Result<Dec, Fault> {
        let (a, b) = Dec::upscale(self, o)?;
        let bu = if negate_o { b.unscaled.negated() } else { b.unscaled };
        let sum = a.unscaled.add(&bu, MAX_DIGITS)?;
        Ok(Dec::new(sum, a.scale))
    }

    /// `inf.Dec.String()`.
    pub(crate) fn go_string(&self, limit: u64) -> Result<alloc::string::String, TooLarge> {
        use alloc::string::String;
        let scale = self.scale;
        let u = self.unscaled.materialize(limit)?;
        let mut s = String::new();
        u.write_decimal(&mut s);
        if scale <= 0 {
            if scale != 0 && !u.is_zero() {
                let n = scale.wrapping_neg();
                if n > 0 {
                    if (n as u64).saturating_add(s.len() as u64) > limit {
                        return Err(TooLarge);
                    }
                    for _ in 0..n {
                        s.push('0');
                    }
                }
            }
            return Ok(s);
        }
        let negbit: i32 = if u.neg { 1 } else { 0 };
        let lens = s.len() as i32;
        if lens - negbit <= scale {
            if scale as u64 > limit {
                return Err(TooLarge);
            }
            let mut ss = String::with_capacity(scale as usize + 2);
            if negbit == 1 {
                ss.push('-');
            }
            ss.push_str("0.");
            for _ in 0..(scale - lens + negbit) {
                ss.push('0');
            }
            ss.push_str(&s[negbit as usize..]);
            return Ok(ss);
        }
        let cut = (lens - scale) as usize;
        let mut ss = String::with_capacity(s.len() + 1);
        ss.push_str(&s[..cut]);
        ss.push('.');
        ss.push_str(&s[cut..]);
        Ok(ss)
    }
}
