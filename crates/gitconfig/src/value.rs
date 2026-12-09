//! Typed values: booleans and integers exactly as `git config --type=...`
//! reads them (git's `parse.c`).
//!
//! A value is `Option<&[u8]>`: `None` is a variable written without `=`
//! (`[core]\n\tbare`), which git treats as boolean true.

/// Why a value is not a valid number. git prints these words in its
/// `bad numeric config value` message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumError {
    /// Empty, no digits, a trailing byte other than one unit suffix
    /// (`k`, `m`, `g`, any case), or a `-` given to an unsigned type.
    InvalidUnit,
    /// Does not fit the type after the unit is applied.
    OutOfRange,
}

impl core::fmt::Display for NumError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            NumError::InvalidUnit => "invalid unit",
            NumError::OutOfRange => "out of range",
        })
    }
}

/// A value that is neither a boolean word nor a number that fits an `int`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoolError;

impl core::fmt::Display for BoolError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("bad boolean config value")
    }
}

/// Result of [`bool_or_int`] (`--type=bool-or-int`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoolOrInt {
    /// A boolean word (`true`, `no`, ...) or no value.
    Bool(bool),
    /// A number.
    Int(i32),
}

fn eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// `git_parse_maybe_bool_text`: `true/yes/on` (any case) and a missing
/// value are true, `false/no/off` (any case) and the empty string are false.
pub fn bool_text(value: Option<&[u8]>) -> Option<bool> {
    let v = match value {
        None => return Some(true),
        Some(v) => crate::parse::cstr(v),
    };
    if v.is_empty() {
        return Some(false);
    }
    for w in [&b"true"[..], b"yes", b"on"] {
        if eq_ignore_case(v, w) {
            return Some(true);
        }
    }
    for w in [&b"false"[..], b"no", b"off"] {
        if eq_ignore_case(v, w) {
            return Some(false);
        }
    }
    None
}

/// `git_config_bool` (`--type=bool`): a boolean word, or any number that
/// fits an `int` (non-zero is true).
///
/// ```
/// use gitconfig::value::boolean;
/// assert_eq!(boolean(None), Ok(true));
/// assert_eq!(boolean(Some(b"Off")), Ok(false));
/// assert_eq!(boolean(Some(b"0x10")), Ok(true));
/// assert!(boolean(Some(b"maybe")).is_err());
/// ```
pub fn boolean(value: Option<&[u8]>) -> Result<bool, BoolError> {
    if let Some(b) = bool_text(value) {
        return Ok(b);
    }
    match int(value) {
        Ok(n) => Ok(n != 0),
        Err(_) => Err(BoolError),
    }
}

/// `git_config_bool_or_int` (`--type=bool-or-int`): a boolean word, else an
/// `int`. Unlike [`boolean`], a number stays a number.
pub fn bool_or_int(value: Option<&[u8]>) -> Result<BoolOrInt, NumError> {
    if let Some(b) = bool_text(value) {
        return Ok(BoolOrInt::Bool(b));
    }
    int(value).map(BoolOrInt::Int)
}

/// `git_parse_int`: a C `int` with an optional `k`/`m`/`g` unit
/// (powers of 1024).
pub fn int(value: Option<&[u8]>) -> Result<i32, NumError> {
    signed(value, i32::MAX as i64).map(|v| v as i32)
}

/// `git_parse_int64` (`--type=int`): like [`int`] but 64 bits.
///
/// ```
/// use gitconfig::value::{int64, NumError};
/// assert_eq!(int64(Some(b"1k")), Ok(1024));
/// assert_eq!(int64(Some(b" -0x10")), Ok(-16));
/// assert_eq!(int64(Some(b"010")), Ok(8));            // octal, like strtoimax
/// assert_eq!(int64(Some(b"10 ")), Err(NumError::InvalidUnit));
/// assert_eq!(int64(Some(b"8g")), Ok(8 << 30));
/// ```
pub fn int64(value: Option<&[u8]>) -> Result<i64, NumError> {
    signed(value, i64::MAX)
}

/// `git_parse_ulong`: an unsigned 64-bit value (`unsigned long` on LP64);
/// any `-` anywhere is refused.
pub fn ulong(value: Option<&[u8]>) -> Result<u64, NumError> {
    unsigned(value, u64::MAX)
}

fn unit_factor(end: &[u8]) -> Option<u64> {
    if end.is_empty() {
        Some(1)
    } else if eq_ignore_case(end, b"k") {
        Some(1 << 10)
    } else if eq_ignore_case(end, b"m") {
        Some(1 << 20)
    } else if eq_ignore_case(end, b"g") {
        Some(1 << 30)
    } else {
        None
    }
}

/// C `isspace` in the "C" locale, as used by `strtoimax`.
fn c_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// What `strtoimax`/`strtoumax` with base 0 would consume.
struct Strto {
    neg: bool,
    /// Magnitude, saturated; `overflow` says whether it saturated.
    mag: u128,
    overflow: bool,
    /// Bytes consumed (0 when no digits were found).
    end: usize,
}

fn strto(s: &[u8]) -> Strto {
    let mut i = 0;
    while i < s.len() && c_isspace(s[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let digit = |c: u8, base: u32| (c as char).to_digit(base);
    let mut base = 10;
    if i < s.len() && s[i] == b'0' {
        if i + 2 < s.len() && (s[i + 1] | 0x20) == b'x' && digit(s[i + 2], 16).is_some() {
            base = 16;
            i += 2;
        } else {
            base = 8;
        }
    }
    let start = i;
    let mut mag: u128 = 0;
    let mut overflow = false;
    while i < s.len() {
        let Some(d) = digit(s[i], base) else { break };
        mag = mag * base as u128 + d as u128;
        if mag > u64::MAX as u128 + 1 {
            overflow = true;
            mag = u64::MAX as u128 + 1;
        }
        i += 1;
    }
    if i == start {
        return Strto {
            neg: false,
            mag: 0,
            overflow: false,
            end: 0,
        };
    }
    Strto {
        neg,
        mag,
        overflow,
        end: i,
    }
}

fn signed(value: Option<&[u8]>, max: i64) -> Result<i64, NumError> {
    let v = match value {
        Some(v) => crate::parse::cstr(v),
        None => return Err(NumError::InvalidUnit),
    };
    if v.is_empty() {
        return Err(NumError::InvalidUnit);
    }
    let r = strto(v);
    // strtoimax clamps to INTMAX_MIN/MAX with ERANGE.
    let limit: u128 = if r.neg {
        1u128 << 63
    } else {
        (1u128 << 63) - 1
    };
    if r.overflow || r.mag > limit {
        return Err(NumError::OutOfRange);
    }
    if r.end == 0 {
        return Err(NumError::InvalidUnit);
    }
    let val: i128 = if r.neg {
        -(r.mag as i128)
    } else {
        r.mag as i128
    };
    let factor = unit_factor(&v[r.end..]).ok_or(NumError::InvalidUnit)? as i128;
    let max = max as i128;
    // git: (val < 0 && -max / factor > val) || (val > 0 && max / factor < val)
    if (val < 0 && -max / factor > val) || (val > 0 && max / factor < val) {
        return Err(NumError::OutOfRange);
    }
    Ok((val * factor) as i64)
}

fn unsigned(value: Option<&[u8]>, max: u64) -> Result<u64, NumError> {
    let v = match value {
        Some(v) => crate::parse::cstr(v),
        None => return Err(NumError::InvalidUnit),
    };
    if v.is_empty() || v.contains(&b'-') {
        return Err(NumError::InvalidUnit);
    }
    let r = strto(v);
    if r.overflow || r.mag > u64::MAX as u128 {
        return Err(NumError::OutOfRange);
    }
    if r.end == 0 {
        return Err(NumError::InvalidUnit);
    }
    let factor = unit_factor(&v[r.end..]).ok_or(NumError::InvalidUnit)? as u128;
    let val = r.mag;
    if val * factor > max as u128 {
        return Err(NumError::OutOfRange);
    }
    Ok((val * factor) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strto_edges() {
        assert_eq!(int64(Some(b"0x")), Err(NumError::InvalidUnit)); // "0" then "x"
        assert_eq!(int64(Some(b"08")), Err(NumError::InvalidUnit)); // "0" then "8"
        assert_eq!(
            int64(Some(b"-9223372036854775808")),
            Err(NumError::OutOfRange)
        );
        assert_eq!(
            int64(Some(b"-9223372036854775807")),
            Ok(-9223372036854775807)
        );
        assert_eq!(int64(Some(b"9223372036854775807")), Ok(i64::MAX));
        assert_eq!(
            int64(Some(b"9223372036854775808")),
            Err(NumError::OutOfRange)
        );
        assert_eq!(
            int64(Some(b"99999999999999999999999999")),
            Err(NumError::OutOfRange)
        );
        assert_eq!(int64(Some(b"+7")), Ok(7));
        assert_eq!(int64(Some(b"\x0b7")), Ok(7));
        assert_eq!(int64(Some(b"")), Err(NumError::InvalidUnit));
        assert_eq!(int64(None), Err(NumError::InvalidUnit));
        assert_eq!(int64(Some(b"-")), Err(NumError::InvalidUnit));
        assert_eq!(int64(Some(b"1K")), Ok(1024));
        assert_eq!(int64(Some(b"1kb")), Err(NumError::InvalidUnit));
        assert_eq!(int(Some(b"2g")), Err(NumError::OutOfRange));
        assert_eq!(int(Some(b"1g")), Ok(1 << 30));
        assert_eq!(int(Some(b"-2147483648")), Err(NumError::OutOfRange));
        assert_eq!(ulong(Some(b"-0")), Err(NumError::InvalidUnit));
        assert_eq!(ulong(Some(b"18446744073709551615")), Ok(u64::MAX));
        assert_eq!(boolean(Some(b"")), Ok(false));
        assert_eq!(boolean(Some(b"YES")), Ok(true));
        assert_eq!(boolean(Some(b"4294967296")), Err(BoolError));
        assert_eq!(bool_or_int(Some(b"7")), Ok(BoolOrInt::Int(7)));
    }
}
