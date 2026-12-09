//! RFC 3339 (section 5.6) formatting and strict parsing.
//!
//! Grammar accepted by [`parse`]:
//!
//! ```text
//! date-time   = full-date T full-time            ; T is "T" (or "t" by default, see NOTE in 5.6)
//! full-date   = 4DIGIT "-" 2DIGIT "-" 2DIGIT     ; month 01-12, day 01-28/29/30/31 (5.7)
//! full-time   = 2DIGIT ":" 2DIGIT ":" 2DIGIT ["." 1*DIGIT] time-offset
//! time-offset = "Z" / ("+" / "-") 2DIGIT ":" 2DIGIT   ; "z" by default; hour 00-23, minute 00-59
//! ```
//!
//! Hour 00-23, minute 00-59, second 00-60. Second 60 follows a [`LeapSeconds`]
//! policy; the default accepts it only at the 27 real leap seconds. `-00:00` is kept
//! as [`Offset::Unknown`] (section 4.3). Fractions keep nanoseconds; extra digits are
//! dropped (or rejected with [`ParseOptions::exact_fraction`]). Nothing else is
//! accepted: no missing seconds, no `+HHMM`, no comma decimal, no 5-digit years, no
//! trailing bytes.

use crate::Date;
use crate::civil::{days_from_civil, days_from_civil_0_9999, days_in_month_u32};
use crate::timestamp::{DateTime, Offset, Timestamp, is_leap_second_day};

/// 0000-01-01T00:00:00Z, the first instant RFC 3339 can write.
pub const MIN_SECS: i64 = -62_167_219_200;
/// 9999-12-31T23:59:59Z, the last second RFC 3339 can write.
pub const MAX_SECS: i64 = 253_402_300_799;
/// Days from 0000-01-01 to 1970-01-01.
pub(crate) const DAYS_0000_TO_1970: i64 = 719_528;

/// ASCII digit pairs "00".."99" as little-endian u16.
pub(crate) const DIGITS2: [u16; 100] = {
    let mut t = [0u16; 100];
    let mut i = 0;
    while i < 100 {
        t[i] = (b'0' as u16 + (i / 10) as u16) | ((b'0' as u16 + (i % 10) as u16) << 8);
        i += 1;
    }
    t
};

/// The local time is outside 0000-01-01T00:00:00 ..= 9999-12-31T23:59:59.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfRange;

impl core::fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("year outside 0000..=9999 (not representable in RFC 3339)")
    }
}
#[cfg(feature = "std")]
impl std::error::Error for OutOfRange {}

/// Fraction-of-second digits to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Precision {
    /// No fraction.
    #[default]
    Seconds,
    /// Exactly 3, 6 or 9 digits (or `Digits(n)` for any 1..=9).
    Millis,
    Micros,
    Nanos,
    Digits(u8),
    /// 0, 3, 6 or 9 digits, the fewest that are exact (chrono's `AutoSi`).
    AutoSi,
    /// All significant digits, trailing zeros removed (jiff's `Display`).
    Trim,
}

/// A formatted RFC 3339 string (at most 35 bytes, on the stack).
#[derive(Clone, Copy)]
pub struct Rfc3339 {
    buf: [u8; 35],
    len: u8,
}

impl Rfc3339 {
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len as usize]
    }
    #[inline]
    pub fn as_str(&self) -> &str {
        // only ASCII is ever written
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }
}
impl core::ops::Deref for Rfc3339 {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl core::fmt::Display for Rfc3339 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}
impl core::fmt::Debug for Rfc3339 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}
impl PartialEq for Rfc3339 {
    fn eq(&self, o: &Rfc3339) -> bool {
        self.as_bytes() == o.as_bytes()
    }
}
impl Eq for Rfc3339 {}
impl PartialEq<str> for Rfc3339 {
    fn eq(&self, o: &str) -> bool {
        self.as_str() == o
    }
}
impl PartialEq<&str> for Rfc3339 {
    fn eq(&self, o: &&str) -> bool {
        self.as_str() == *o
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a UTC second count. The fastest path.
#[inline]
pub fn format_utc_secs(secs: i64, out: &mut [u8; 20]) -> Result<(), OutOfRange> {
    if !(MIN_SECS..=MAX_SECS).contains(&secs) {
        return Err(OutOfRange);
    }
    write_head(secs.wrapping_sub(MIN_SECS) as u64, out);
    out[19] = b'Z';
    Ok(())
}

/// Writes `YYYY-MM-DDTHH:MM:SS` (19 bytes) for `u` seconds since 0000-01-01.
#[inline(always)]
pub(crate) fn write_head(u: u64, out: &mut [u8]) {
    let days = u / 86_400;
    let sod = (u - days * 86_400) as u32;
    let (y, m, d) = crate::civil::civil_from_days(days as i64 - DAYS_0000_TO_1970);
    let y = y as u32;
    let (h, r) = (sod / 3600, sod % 3600);
    let d2 = |v: u32| DIGITS2[v as usize].to_le_bytes();
    out[0..2].copy_from_slice(&d2(y / 100));
    out[2..4].copy_from_slice(&d2(y % 100));
    out[4] = b'-';
    out[5..7].copy_from_slice(&d2(m as u32));
    out[7] = b'-';
    out[8..10].copy_from_slice(&d2(d as u32));
    out[10] = b'T';
    out[11..13].copy_from_slice(&d2(h));
    out[13] = b':';
    out[14..16].copy_from_slice(&d2(r / 60));
    out[16] = b':';
    out[17..19].copy_from_slice(&d2(r % 60));
}

/// Writes the significant fraction digits, returns the count.
#[inline]
fn write_fraction(nanos: u32, precision: Precision, out: &mut [u8]) -> usize {
    let digits = match precision {
        Precision::Seconds => 0,
        Precision::Millis => 3,
        Precision::Micros => 6,
        Precision::Nanos => 9,
        Precision::Digits(n) => n.min(9) as usize,
        Precision::AutoSi => {
            if nanos == 0 {
                0
            } else if nanos.is_multiple_of(1_000_000) {
                3
            } else if nanos.is_multiple_of(1_000) {
                6
            } else {
                9
            }
        }
        Precision::Trim => {
            if nanos == 0 {
                0
            } else {
                let mut n = 9;
                let mut v = nanos;
                while v.is_multiple_of(10) {
                    v /= 10;
                    n -= 1;
                }
                n
            }
        }
    };
    if digits == 0 {
        return 0;
    }
    out[0] = b'.';
    let mut nine = [0u8; 9];
    let mut v = nanos;
    for i in [7, 5, 3, 1] {
        nine[i..i + 2].copy_from_slice(&DIGITS2[(v % 100) as usize].to_le_bytes());
        v /= 100;
    }
    nine[0] = b'0' + v as u8;
    out[1..1 + digits].copy_from_slice(&nine[..digits]);
    1 + digits
}

#[inline]
fn write_offset(offset: Offset, out: &mut [u8]) -> usize {
    match offset {
        Offset::Z => {
            out[0] = b'Z';
            1
        }
        Offset::Unknown => {
            out[..6].copy_from_slice(b"-00:00");
            6
        }
        Offset::Fixed(m) => {
            let a = m.unsigned_abs() as usize;
            out[0] = if m < 0 { b'-' } else { b'+' };
            out[1..3].copy_from_slice(&DIGITS2[a / 60].to_le_bytes());
            out[3] = b':';
            out[4..6].copy_from_slice(&DIGITS2[a % 60].to_le_bytes());
            6
        }
    }
}

/// Formats `ts` as local time at `offset` with the given fraction precision.
/// Fails if the offset is invalid or the local year is outside 0000..=9999.
#[inline]
pub fn format(ts: Timestamp, offset: Offset, precision: Precision) -> Result<Rfc3339, OutOfRange> {
    if !offset.is_valid() {
        return Err(OutOfRange);
    }
    let local = ts.secs() as i128 + offset.minutes() as i128 * 60;
    if local < MIN_SECS as i128 || local > MAX_SECS as i128 {
        return Err(OutOfRange);
    }
    let mut r = Rfc3339 { buf: [0; 35], len: 0 };
    write_head((local - MIN_SECS as i128) as u64, &mut r.buf);
    let mut n = 19;
    n += write_fraction(ts.nanos(), precision, &mut r.buf[n..]);
    n += write_offset(offset, &mut r.buf[n..]);
    r.len = n as u8;
    Ok(r)
}

impl DateTime {
    /// RFC 3339 text of this date-time (its own offset). Fails for years outside
    /// 0000..=9999 or an invalid offset.
    pub fn to_rfc3339(&self, precision: Precision) -> Result<Rfc3339, OutOfRange> {
        let y = self.date.year();
        if !(0..=9999).contains(&y) || !self.offset.is_valid() {
            return Err(OutOfRange);
        }
        let mut r = Rfc3339 { buf: [0; 35], len: 0 };
        let d2 = |v: u32| DIGITS2[v as usize].to_le_bytes();
        let b = &mut r.buf;
        b[0..2].copy_from_slice(&d2(y as u32 / 100));
        b[2..4].copy_from_slice(&d2(y as u32 % 100));
        b[4] = b'-';
        b[5..7].copy_from_slice(&d2(self.date.month() as u32));
        b[7] = b'-';
        b[8..10].copy_from_slice(&d2(self.date.day() as u32));
        b[10] = b'T';
        b[11..13].copy_from_slice(&d2(self.hour as u32));
        b[13] = b':';
        b[14..16].copy_from_slice(&d2(self.minute as u32));
        b[16] = b':';
        b[17..19].copy_from_slice(&d2(self.second as u32));
        let mut n = 19;
        n += write_fraction(self.nanos, precision, &mut b[n..]);
        n += write_offset(self.offset, &mut b[n..]);
        r.len = n as u8;
        Ok(r)
    }
}

/// What to do with second 60.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LeapSeconds {
    /// Only at the 27 real leap seconds (UTC 23:59:60 on a day of
    /// [`LEAP_SECOND_DAYS`](crate::timestamp::LEAP_SECOND_DAYS), in any offset).
    #[default]
    Table,
    /// Wherever the grammar allows it (`00-60`), as the ABNF alone says.
    Syntax,
    /// Never.
    Reject,
}

/// Parser switches. The default is RFC 3339 exactly, with lower-case `t`/`z`
/// allowed (section 5.6 NOTE) and leap seconds checked against the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    /// Accept `t` and `z` (the RFC's NOTE allows them). Default `true`.
    pub lowercase: bool,
    /// Accept a space instead of `T` (the RFC permits applications to do so, but it is
    /// not the ABNF). Default `false`.
    pub space_separator: bool,
    pub leap_seconds: LeapSeconds,
    /// Reject fractions with non-zero digits beyond nanoseconds instead of truncating.
    /// Default `false`.
    pub exact_fraction: bool,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions { lowercase: true, space_separator: false, leap_seconds: LeapSeconds::Table, exact_fraction: false }
    }
}

impl ParseOptions {
    /// ABNF only: upper-case `T`/`Z`, any second 60, no space separator.
    pub const ABNF: ParseOptions = ParseOptions { lowercase: false, space_separator: false, leap_seconds: LeapSeconds::Syntax, exact_fraction: false };
}

/// Why parsing failed, with the byte position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseErrorKind {
    /// Input ended early.
    Truncated,
    /// A byte that the grammar does not allow here.
    Syntax,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    /// Second 60 that the leap-second policy rejects.
    LeapSecond,
    /// Non-zero digits beyond nanoseconds with `exact_fraction`.
    Precision,
    OffsetHour,
    OffsetMinute,
    /// Bytes after the offset.
    Trailing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub pos: usize,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "invalid RFC 3339 date-time: {:?} at byte {}", self.kind, self.pos)
    }
}
#[cfg(feature = "std")]
impl std::error::Error for ParseError {}

#[inline(always)]
const fn err<T>(kind: ParseErrorKind, pos: usize) -> Result<T, ParseError> {
    Err(ParseError { kind, pos })
}

const HI: u64 = 0xF0F0_F0F0_F0F0_F0F0;
const ASCII0: u64 = 0x3030_3030_3030_3030;

/// Every byte of `x` is an ASCII digit.
#[inline(always)]
pub(crate) const fn all_digits(x: u64) -> bool {
    (x & HI) == ASCII0 && (x.wrapping_add(0x0606_0606_0606_0606) & HI) == ASCII0
}

/// Two-digit values at every byte pair: byte i of the result (i even) = 10*x[i] + x[i+1].
#[inline(always)]
const fn pairs(digits: u64) -> u64 {
    let v = digits.wrapping_sub(ASCII0);
    v.wrapping_mul(10).wrapping_add(v >> 8)
}

/// Parses an RFC 3339 date-time with the default options.
#[inline]
pub fn parse(s: &[u8]) -> Result<DateTime, ParseError> {
    parse_with(s, &ParseOptions::default())
}

/// Parses an RFC 3339 date-time.
#[inline]
pub fn parse_with(s: &[u8], o: &ParseOptions) -> Result<DateTime, ParseError> {
    let f = parse_fields(s, o)?;
    Ok(DateTime {
        date: Date::from_valid(f.year as i64, f.month as u8, f.day as u8),
        hour: f.hour as u8,
        minute: f.minute as u8,
        second: f.second as u8,
        nanos: f.nanos,
        offset: f.offset,
    })
}

/// Parses and converts to a UTC instant with the default options (a leap second
/// 23:59:60 maps to the next 00:00:00, as POSIX does).
#[inline]
pub fn parse_timestamp(s: &[u8]) -> Result<Timestamp, ParseError> {
    parse_timestamp_with(s, &ParseOptions::default())
}

#[inline]
pub fn parse_timestamp_with(s: &[u8], o: &ParseOptions) -> Result<Timestamp, ParseError> {
    let f = parse_fields(s, o)?;
    let days = days_from_civil_0_9999(f.year, f.month, f.day);
    let secs = days * 86_400 + (f.hour * 3600 + f.minute * 60 + f.second) as i64 - f.offset.minutes() as i64 * 60;
    Ok(Timestamp::new(secs, f.nanos).unwrap_or(Timestamp::UNIX_EPOCH))
}

/// Validated fields (year 0..=9999, real calendar day, policy-checked second).
struct Fields {
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    nanos: u32,
    offset: Offset,
}

#[cold]
#[inline(never)]
fn head_error(s: &[u8], o: &ParseOptions) -> ParseError {
    let pat = b"dddd-dd-ddTdd:dd:dd";
    for (i, &p) in pat.iter().enumerate() {
        let Some(&c) = s.get(i) else { return ParseError { kind: ParseErrorKind::Truncated, pos: s.len() } };
        let ok = if p == b'd' {
            c.is_ascii_digit()
        } else if i == 10 {
            c == b'T' || (o.lowercase && c == b't') || (o.space_separator && c == b' ')
        } else {
            c == p
        };
        if !ok {
            return ParseError { kind: ParseErrorKind::Syntax, pos: i };
        }
    }
    ParseError { kind: ParseErrorKind::Truncated, pos: s.len() }
}

#[inline(always)]
fn parse_fields(s: &[u8], o: &ParseOptions) -> Result<Fields, ParseError> {
    if s.len() < 20 {
        return Err(head_error(s, o));
    }
    let w0 = u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
    let w1 = u64::from_le_bytes([s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]]);
    let w2 = u32::from_le_bytes([s[16], s[17], s[18], s[19]]);
    // "YYYY-MM-": '-' at bytes 4 and 7
    const SEP0: u64 = 0xFF00_00FF_0000_0000;
    const DASH0: u64 = 0x2D00_002D_0000_0000;
    const ZERO0: u64 = 0x3000_0030_0000_0000;
    // "DDTHH:MM": byte 2 is T, ':' at byte 5
    const SEP1: u64 = 0x0000_FF00_00FF_0000;
    const ZERO1: u64 = 0x0000_3000_0030_0000;
    let d0 = (w0 & !SEP0) | ZERO0;
    let d1 = (w1 & !SEP1) | ZERO1;
    // ":SS" (byte 3 of w2 is the next field)
    let ss = (w2 >> 8) & 0xFFFF;
    let ss_ok = (ss & 0xF0F0) == 0x3030 && ((ss + 0x0606) & 0xF0F0) == 0x3030;
    let t = (w1 >> 16) as u8;
    let t_ok = t == b'T' || (o.lowercase && t == b't') || (o.space_separator && t == b' ');
    if !((w0 & SEP0) == DASH0 && (w1 >> 40) as u8 == b':' && (w2 as u8) == b':' && t_ok && ss_ok && all_digits(d0) && all_digits(d1)) {
        return Err(head_error(s, o));
    }
    let p0 = pairs(d0);
    let p1 = pairs(d1);
    let year = (p0 & 0xFF) as u32 * 100 + ((p0 >> 16) & 0xFF) as u32;
    let month = ((p0 >> 40) & 0xFF) as u32;
    let day = (p1 & 0xFF) as u32;
    let hour = ((p1 >> 24) & 0xFF) as u32;
    let minute = ((p1 >> 48) & 0xFF) as u32;
    let sv = ss - 0x3030;
    let second = (sv & 0xFF) * 10 + (sv >> 8);
    if month.wrapping_sub(1) >= 12 {
        return err(ParseErrorKind::Month, 5);
    }
    if day.wrapping_sub(1) >= days_in_month_u32(year, month) {
        return err(ParseErrorKind::Day, 8);
    }
    if hour > 23 {
        return err(ParseErrorKind::Hour, 11);
    }
    if minute > 59 {
        return err(ParseErrorKind::Minute, 14);
    }
    if second > 60 {
        return err(ParseErrorKind::Second, 17);
    }
    let mut i = 19;
    let mut nanos = 0u32;
    if (w2 >> 24) as u8 == b'.' {
        i = 20;
        (nanos, i) = fraction(s, i, o)?;
    }
    // offset
    let offset = match s.get(i) {
        Some(b'Z') => {
            i += 1;
            Offset::Z
        }
        Some(b'z') if o.lowercase => {
            i += 1;
            Offset::Z
        }
        Some(&c @ (b'+' | b'-')) => {
            let Some(b) = s.get(i + 1..i + 6) else { return Err(offset_error(s, i + 1)) };
            let w = u64::from_le_bytes([b[0], b[1], b'0', b[3], b[4], b'0', b'0', b'0']);
            if b[2] != b':' || !all_digits(w) {
                return Err(offset_error(s, i + 1));
            }
            let oh = ((b[0] - b'0') * 10 + (b[1] - b'0')) as i16;
            let om = ((b[3] - b'0') * 10 + (b[4] - b'0')) as i16;
            if oh > 23 {
                return err(ParseErrorKind::OffsetHour, i + 1);
            }
            if om > 59 {
                return err(ParseErrorKind::OffsetMinute, i + 4);
            }
            let mins = oh * 60 + om;
            i += 6;
            if c == b'+' {
                Offset::Fixed(mins)
            } else if mins == 0 {
                Offset::Unknown
            } else {
                Offset::Fixed(-mins)
            }
        }
        Some(_) => return err(ParseErrorKind::Syntax, i),
        None => return err(ParseErrorKind::Truncated, i),
    };
    if i != s.len() {
        return err(ParseErrorKind::Trailing, i);
    }
    if second == 60 && !leap_ok(o.leap_seconds, year, month, day, hour, minute, offset) {
        return err(ParseErrorKind::LeapSecond, 17);
    }
    Ok(Fields { year, month, day, hour, minute, second, nanos, offset })
}

#[cold]
fn offset_error(s: &[u8], from: usize) -> ParseError {
    for k in 0..5 {
        let Some(&b) = s.get(from + k) else { return ParseError { kind: ParseErrorKind::Truncated, pos: s.len() } };
        let ok = if k == 2 { b == b':' } else { b.is_ascii_digit() };
        if !ok {
            return ParseError { kind: ParseErrorKind::Syntax, pos: from + k };
        }
    }
    ParseError { kind: ParseErrorKind::Syntax, pos: from }
}

#[cold]
fn leap_ok(p: LeapSeconds, year: u32, month: u32, day: u32, hour: u32, minute: u32, offset: Offset) -> bool {
    match p {
        LeapSeconds::Syntax => true,
        LeapSeconds::Reject => false,
        LeapSeconds::Table => {
            // the UTC wall time must be 23:59:60 on a leap-second day
            let local_min = days_from_civil(year as i64, month as u8, day as u8) * 1440 + hour as i64 * 60 + minute as i64;
            let utc_min = local_min - offset.minutes() as i64;
            utc_min.rem_euclid(1440) == 1439 && is_leap_second_day(utc_min.div_euclid(1440))
        }
    }
}

/// Fraction digits starting at `i` (after the '.'); returns (nanos, next index).
#[inline(always)]
fn fraction(s: &[u8], mut i: usize, o: &ParseOptions) -> Result<(u32, usize), ParseError> {
    let start = i;
    let mut nanos = 0u32;
    // 8 digits at once when they are there
    if let Some(b) = s.get(i..i + 8) {
        let w = u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        if all_digits(w) {
            let p = pairs(w);
            nanos = ((p & 0xFF) * 1_000_000 + ((p >> 16) & 0xFF) * 10_000 + ((p >> 32) & 0xFF) * 100 + ((p >> 48) & 0xFF)) as u32;
            i += 8;
        }
    }
    while i - start < 9 {
        match s.get(i) {
            Some(c) if c.is_ascii_digit() => {
                nanos = nanos * 10 + (c - b'0') as u32;
                i += 1;
            }
            _ => break,
        }
    }
    let n = i - start;
    if n == 0 {
        return if i < s.len() { err(ParseErrorKind::Syntax, i) } else { err(ParseErrorKind::Truncated, i) };
    }
    nanos *= [1, 100_000_000, 10_000_000, 1_000_000, 100_000, 10_000, 1_000, 100, 10, 1][n];
    // digits beyond nanoseconds
    while let Some(c) = s.get(i) {
        if !c.is_ascii_digit() {
            break;
        }
        if o.exact_fraction && *c != b'0' {
            return err(ParseErrorKind::Precision, i);
        }
        i += 1;
    }
    Ok((nanos, i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(secs: i64) -> [u8; 20] {
        let mut b = [0u8; 20];
        format_utc_secs(secs, &mut b).unwrap();
        b
    }

    #[test]
    fn utc_format() {
        assert_eq!(&fmt(0), b"1970-01-01T00:00:00Z");
        assert_eq!(&fmt(MIN_SECS), b"0000-01-01T00:00:00Z");
        assert_eq!(&fmt(MAX_SECS), b"9999-12-31T23:59:59Z");
        assert_eq!(&fmt(951_825_599), b"2000-02-29T11:59:59Z");
        assert_eq!(format_utc_secs(MAX_SECS + 1, &mut [0; 20]), Err(OutOfRange));
        assert_eq!(format_utc_secs(MIN_SECS - 1, &mut [0; 20]), Err(OutOfRange));
    }

    #[test]
    fn general_format() {
        let ts = Timestamp::new(1_700_000_000, 123_450_000).unwrap();
        assert_eq!(format(ts, Offset::Z, Precision::Seconds).unwrap(), "2023-11-14T22:13:20Z");
        assert_eq!(format(ts, Offset::Z, Precision::Millis).unwrap(), "2023-11-14T22:13:20.123Z");
        assert_eq!(format(ts, Offset::Z, Precision::Micros).unwrap(), "2023-11-14T22:13:20.123450Z");
        assert_eq!(format(ts, Offset::Z, Precision::Nanos).unwrap(), "2023-11-14T22:13:20.123450000Z");
        assert_eq!(format(ts, Offset::Z, Precision::AutoSi).unwrap(), "2023-11-14T22:13:20.123450Z");
        assert_eq!(format(ts, Offset::Z, Precision::Trim).unwrap(), "2023-11-14T22:13:20.12345Z");
        assert_eq!(format(ts, Offset::Z, Precision::Digits(1)).unwrap(), "2023-11-14T22:13:20.1Z");
        assert_eq!(format(ts, Offset::Fixed(330), Precision::Seconds).unwrap(), "2023-11-15T03:43:20+05:30");
        assert_eq!(format(ts, Offset::Fixed(-480), Precision::Seconds).unwrap(), "2023-11-14T14:13:20-08:00");
        assert_eq!(format(ts, Offset::Fixed(0), Precision::Seconds).unwrap(), "2023-11-14T22:13:20+00:00");
        assert_eq!(format(ts, Offset::Unknown, Precision::Seconds).unwrap(), "2023-11-14T22:13:20-00:00");
        let t2 = Timestamp::new(0, 5_000_000).unwrap();
        assert_eq!(format(t2, Offset::Z, Precision::AutoSi).unwrap(), "1970-01-01T00:00:00.005Z");
        let t3 = Timestamp::new(0, 7).unwrap();
        assert_eq!(format(t3, Offset::Z, Precision::Trim).unwrap(), "1970-01-01T00:00:00.000000007Z");
        assert_eq!(format(Timestamp::MAX, Offset::Z, Precision::Seconds), Err(OutOfRange));
        assert_eq!(format(Timestamp::from_secs(MAX_SECS), Offset::Fixed(1), Precision::Seconds), Err(OutOfRange));
        assert!(format(Timestamp::from_secs(MAX_SECS), Offset::Fixed(-1439), Precision::Seconds).is_ok());
        assert_eq!(format(Timestamp::from_secs(0), Offset::Fixed(1440), Precision::Seconds), Err(OutOfRange));
    }

    fn ok(s: &str) -> DateTime {
        parse(s.as_bytes()).unwrap_or_else(|e| panic!("{s}: {e:?}"))
    }
    fn bad(s: &str) -> ParseErrorKind {
        parse(s.as_bytes()).map(|d| panic!("{s} accepted as {d:?}")).unwrap_err().kind
    }

    #[test]
    fn parse_valid() {
        let d = ok("1985-04-12T23:20:50.52Z");
        assert_eq!((d.date.year(), d.date.month(), d.date.day(), d.hour, d.minute, d.second), (1985, 4, 12, 23, 20, 50));
        assert_eq!((d.nanos, d.offset), (520_000_000, Offset::Z));
        assert_eq!(ok("1996-12-19T16:39:57-08:00").offset, Offset::Fixed(-480));
        assert_eq!(ok("1996-12-19T16:39:57-08:00").to_timestamp().unwrap().secs(), 851_042_397);
        assert_eq!(ok("1990-12-31T23:59:60Z").second, 60);
        assert_eq!(ok("1990-12-31T15:59:60-08:00").second, 60);
        assert_eq!(ok("1937-01-01T12:00:27.87+00:20").offset, Offset::Fixed(20));
        assert_eq!(ok("2000-01-01T00:00:00-00:00").offset, Offset::Unknown);
        assert_eq!(ok("2000-01-01t00:00:00z").offset, Offset::Z);
        assert_eq!(ok("2000-02-29T00:00:00.123456789123Z").nanos, 123_456_789);
        assert_eq!(ok("2000-02-29T00:00:00.000000001Z").nanos, 1);
        assert_eq!(ok("0000-01-01T00:00:00Z").to_timestamp().unwrap().secs(), MIN_SECS);
        assert_eq!(ok("9999-12-31T23:59:59.999999999Z").to_timestamp().unwrap(), Timestamp::new(MAX_SECS, 999_999_999).unwrap());
        // POSIX mapping of a leap second
        assert_eq!(ok("2016-12-31T23:59:60Z").to_timestamp().unwrap().secs(), 1_483_228_800);
    }

    #[test]
    fn parse_invalid() {
        use ParseErrorKind::*;
        assert_eq!(bad("1990-12-31T23:59:60+01:00"), LeapSecond); // 22:59:60 UTC
        assert_eq!(bad("2021-12-31T23:59:60Z"), LeapSecond);
        assert_eq!(bad("2015-12-31T23:59:61Z"), Second);
        assert_eq!(bad("2001-02-29T00:00:00Z"), Day);
        assert_eq!(bad("1900-02-29T00:00:00Z"), Day);
        assert_eq!(bad("2000-04-31T00:00:00Z"), Day);
        assert_eq!(bad("2000-00-01T00:00:00Z"), Month);
        assert_eq!(bad("2000-13-01T00:00:00Z"), Month);
        assert_eq!(bad("2000-01-00T00:00:00Z"), Day);
        assert_eq!(bad("2000-01-01T24:00:00Z"), Hour);
        assert_eq!(bad("2000-01-01T00:60:00Z"), Minute);
        assert_eq!(bad("2000-01-01T00:00:00+24:00"), OffsetHour);
        assert_eq!(bad("2000-01-01T00:00:00+00:60"), OffsetMinute);
        assert_eq!(bad("2000-01-01T00:00:00+0000"), Syntax);
        assert_eq!(bad("2000-01-01T00:00:00+00"), Truncated);
        assert_eq!(bad("2000-01-01T00:00:00"), Truncated);
        assert_eq!(bad("2000-01-01T00:00Z"), Syntax);
        assert_eq!(bad("2000-01-01 00:00:00Z"), Syntax);
        assert_eq!(bad("2000-01-01T00:00:00.Z"), Syntax);
        assert_eq!(bad("2000-01-01T00:00:00,5Z"), Syntax);
        assert_eq!(bad("2000-01-01T00:00:00ZZ"), Trailing);
        assert_eq!(bad("2000-01-01T00:00:00Z "), Trailing);
        assert_eq!(bad("+2000-01-01T00:00:00Z"), Syntax);
        assert_eq!(bad("20000-01-01T00:00:00Z"), Syntax);
        assert_eq!(bad("2000-1-01T00:00:00Z"), Syntax);
        assert_eq!(bad("2000-01-01T00:00:00UTC"), Syntax);
        assert_eq!(bad("２000-01-01T00:00:00Z"), Syntax);
        assert_eq!(bad(""), Truncated);
        assert_eq!(bad("2000-01-0"), Truncated);
        assert_eq!(bad("2000-01-0x"), Syntax);
    }

    #[test]
    fn options() {
        let space = ParseOptions { space_separator: true, ..Default::default() };
        assert!(parse_with(b"2000-01-01 00:00:00Z", &space).is_ok());
        assert!(parse_with(b"2000-01-01t00:00:00Z", &ParseOptions::ABNF).is_err());
        assert!(parse_with(b"2000-01-01T00:00:00z", &ParseOptions::ABNF).is_err());
        assert!(parse_with(b"2021-06-30T12:34:60Z", &ParseOptions::ABNF).is_ok());
        let reject = ParseOptions { leap_seconds: LeapSeconds::Reject, ..Default::default() };
        assert!(parse_with(b"2016-12-31T23:59:60Z", &reject).is_err());
        let exact = ParseOptions { exact_fraction: true, ..Default::default() };
        assert!(parse_with(b"2000-01-01T00:00:00.1234567890Z", &exact).is_ok());
        assert_eq!(parse_with(b"2000-01-01T00:00:00.1234567891Z", &exact).unwrap_err().kind, ParseErrorKind::Precision);
    }

    #[test]
    fn round_trip_dt() {
        for s in ["2023-11-14T22:13:20.12345+05:30", "0000-01-01T00:00:00-00:00", "9999-12-31T23:59:59.999999999-23:59"] {
            assert_eq!(ok(s).to_rfc3339(Precision::Trim).unwrap(), s);
        }
    }
}
