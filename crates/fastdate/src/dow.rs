//! Day of the week by multiply, add and shift: Ben Joffe's day-of-week functions
//! (<https://www.benjoffe.com/fast-day-of-week>, 2026) as data.
//!
//! The article's repository (`fast-world-calendars`) has 280 such functions for 8-,
//! 16-, 32- and 64-bit inputs. Its 8/16/32-bit claims are exhaustively tested there;
//! the 64-bit ones were sampled (four chunks of 10^9 days plus random dates). This
//! module evaluates all of them from their constants ([`DowFn`]); the proof module
//! (`series`, feature `std`) proves the exact range of every one, and
//! [`Weekday::from_days`](crate::Weekday::from_days) runs [`WEEKDAY_I64`], whose range
//! is proved to be every `i64`.
//!
//! All shapes compute a value `v` modulo `2^width` and return its top three bits.

/// The four shapes of Joffe's day-of-week functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `v = x*m + z + sum(x >> s for s in shifts)`, everything mod `2^width`.
    Affine,
    /// 32-bit: `w = x*m mod 2^64`, `v = (w mod 2^32) + 4*(w >> 32) + z` mod `2^32`.
    Hilo,
    /// 32-bit: `v = (x*m + z) - ((x*n) >> 32)` mod `2^32` (unsigned product).
    Mulsub,
    /// 32-bit: `v = (x*m + z) + ((x*n) >> 32)` mod `2^32` (signed product, `n` an `i32`).
    Muladd,
}

/// One day-of-week function: `rd -> v >> (width - 3)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DowFn {
    /// Arithmetic width: 8, 16, 32 or 64.
    pub width: u8,
    pub form: Form,
    pub m: u64,
    pub z: u64,
    /// Second multiplier of `Mulsub`/`Muladd` (an `i32` bit pattern for `Muladd`).
    pub n: u64,
    /// Right shifts added to `v` (`Affine`); 0 = unused.
    pub shifts: [u8; 2],
    /// Signed input type: shifts are arithmetic and `x` is sign-extended.
    pub signed: bool,
}

impl DowFn {
    /// `2^width - 1`.
    #[inline(always)]
    pub const fn mask(&self) -> u64 {
        if self.width >= 64 { u64::MAX } else { (1u64 << self.width) - 1 }
    }
}

/// The value `v` whose top three bits are the result. `x` is the input's bit pattern
/// extended to 64 bits (sign-extended for signed input types).
#[inline(always)]
pub const fn dow_value(f: &DowFn, x: u64) -> u64 {
    let v = match f.form {
        Form::Affine => {
            let mut v = x.wrapping_mul(f.m).wrapping_add(f.z);
            let mut i = 0;
            while i < 2 {
                let s = f.shifts[i];
                if s != 0 {
                    v = v.wrapping_add(if f.signed { ((x as i64) >> s) as u64 } else { x >> s });
                }
                i += 1;
            }
            v
        }
        Form::Hilo => {
            let w = x.wrapping_mul(f.m);
            let a = (w >> 32) as u32;
            let b = w as u32;
            b.wrapping_add(a << 2).wrapping_add(f.z as u32) as u64
        }
        Form::Mulsub => {
            let a = (x as u32).wrapping_mul(f.m as u32).wrapping_add(f.z as u32);
            let b = ((x as u32 as u64 * f.n) >> 32) as u32;
            a.wrapping_sub(b) as u64
        }
        Form::Muladd => {
            let a = (x as u32).wrapping_mul(f.m as u32).wrapping_add(f.z as u32);
            let b = (((x as i32 as i64) * (f.n as u32 as i32 as i64)) >> 32) as i32;
            a.wrapping_add(b as u32) as u64
        }
    };
    v & f.mask()
}

/// The function's result (0..=7).
#[inline(always)]
pub const fn dow_eval(f: &DowFn, x: u64) -> u8 {
    (dow_value(f, x) >> (f.width - 3)) as u8
}

/// Joffe's `get_weekday_64e3`: `(days + 3) mod 7` for every `i64`, which is Monday = 0
/// for days since 1970-01-01 (a Thursday). One 64-bit multiply, two shifts, three adds.
/// Proved for all 2^64 inputs (`fastdate series-cert`, `PROOF.md` section 6).
pub const WEEKDAY_I64: DowFn = DowFn { width: 64, form: Form::Affine, m: u64::MAX / 7, z: 0x7000u64 << 48, n: 0, shifts: [2, 5], signed: true };

/// Monday = 0 .. Sunday = 6 for days since 1970-01-01, every `i64`.
#[inline(always)]
pub const fn weekday_index(days: i64) -> u8 {
    dow_eval(&WEEKDAY_I64, days as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_index_spot_checks() {
        for d in [-10_000_000i64, -1, 0, 1, 6, 7, 19_000, i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
            assert_eq!(weekday_index(d) as i128, (d as i128 + 3).rem_euclid(7), "days {d}");
        }
    }
}
