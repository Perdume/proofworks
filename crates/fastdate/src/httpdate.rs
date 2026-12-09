//! HTTP-date (RFC 9110 section 5.6.7).
//!
//! * [`format`] writes the preferred IMF-fixdate form, `Sun, 06 Nov 1994 08:49:37 GMT`.
//! * [`parse_imf_fixdate`] accepts exactly that form (case-sensitive, as the RFC says).
//! * [`parse`] also accepts the two obsolete forms that recipients MUST accept,
//!   `Sunday, 06-Nov-94 08:49:37 GMT` (RFC 850) and `Sun Nov  6 08:49:37 1994`
//!   (asctime), and resolves the two-digit RFC 850 year with the RFC's rule: a year
//!   that appears more than 50 years in the future is the most recent past year with
//!   the same last two digits.
//!
//! By default the day name must match the date and second 60 must be a real leap
//! second ([`HttpOptions`]).

use crate::Date;
use crate::civil::{Weekday, days_from_civil_0_9999, days_in_month_u32};
use crate::rfc3339::{DAYS_0000_TO_1970, DIGITS2, LeapSeconds, MAX_SECS, MIN_SECS, OutOfRange};
use crate::timestamp::{DateTime, Offset, Timestamp, is_leap_second_day};

const MONTHS: [&[u8; 3]; 12] = [b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov", b"Dec"];
const DAYS: [&[u8; 3]; 7] = [b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat", b"Sun"];

/// `Sun, 06 Nov 1994 08:49:37 GMT` (29 bytes) for a UTC second count, years 0000..=9999.
#[inline]
pub fn format(secs: i64, out: &mut [u8; 29]) -> Result<(), OutOfRange> {
    if !(MIN_SECS..=MAX_SECS).contains(&secs) {
        return Err(OutOfRange);
    }
    let u = (secs - MIN_SECS) as u64;
    let days = u / 86_400;
    let sod = (u - days * 86_400) as u32;
    let unix_days = days as i64 - DAYS_0000_TO_1970;
    let (y, m, d) = crate::civil::civil_from_days(unix_days);
    let wd = Weekday::from_days(unix_days);
    let (h, r) = (sod / 3600, sod % 3600);
    let d2 = |v: u32| DIGITS2[v as usize].to_le_bytes();
    out[0..3].copy_from_slice(DAYS[wd as usize]);
    out[3..5].copy_from_slice(b", ");
    out[5..7].copy_from_slice(&d2(d as u32));
    out[7] = b' ';
    out[8..11].copy_from_slice(MONTHS[m as usize - 1]);
    out[11] = b' ';
    out[12..14].copy_from_slice(&d2(y as u32 / 100));
    out[14..16].copy_from_slice(&d2(y as u32 % 100));
    out[16] = b' ';
    out[17..19].copy_from_slice(&d2(h));
    out[19] = b':';
    out[20..22].copy_from_slice(&d2(r / 60));
    out[22] = b':';
    out[23..25].copy_from_slice(&d2(r % 60));
    out[25..29].copy_from_slice(b" GMT");
    Ok(())
}

/// Parser switches for HTTP-date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpOptions {
    /// Reject a day name that does not match the date. Default `true`.
    pub check_weekday: bool,
    /// Second 60: default only at real leap seconds.
    pub leap_seconds: LeapSeconds,
}

impl Default for HttpOptions {
    fn default() -> Self {
        HttpOptions { check_weekday: true, leap_seconds: LeapSeconds::Table }
    }
}

impl HttpOptions {
    /// The ABNF alone: any day name, any second 60.
    pub const ABNF: HttpOptions = HttpOptions { check_weekday: false, leap_seconds: LeapSeconds::Syntax };
}

/// Why an HTTP-date was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpDateError {
    /// Not one of the three forms (byte position of the first problem).
    Syntax(usize),
    /// Day of month, hour, minute or second out of range.
    Range,
    /// The day name does not match the date.
    Weekday,
    /// Second 60 that is not a leap second.
    LeapSecond,
}

impl core::fmt::Display for HttpDateError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "invalid HTTP-date: {self:?}")
    }
}
#[cfg(feature = "std")]
impl std::error::Error for HttpDateError {}

#[inline(always)]
fn d2(s: &[u8], i: usize) -> Result<u32, HttpDateError> {
    let (a, b) = (s[i].wrapping_sub(b'0'), s[i + 1].wrapping_sub(b'0'));
    if a < 10 && b < 10 { Ok(a as u32 * 10 + b as u32) } else { Err(HttpDateError::Syntax(if a < 10 { i + 1 } else { i })) }
}

const fn key3(b: &[u8; 3]) -> u32 {
    b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16
}

/// Index of the 3-letter name at `s[i..i + 3]` in `table` (case-sensitive).
/// Branch-free over the table, so random names do not cost mispredictions.
#[inline(always)]
fn lookup3<const N: usize>(s: &[u8], i: usize, table: &[&[u8; 3]; N]) -> Result<usize, HttpDateError> {
    let k = s[i] as u32 | (s[i + 1] as u32) << 8 | (s[i + 2] as u32) << 16;
    let mut found = 0u32;
    for (j, t) in table.iter().enumerate() {
        found |= ((key3(t) == k) as u32) << j;
    }
    if found == 0 { Err(HttpDateError::Syntax(i)) } else { Ok(found.trailing_zeros() as usize) }
}

fn expect(s: &[u8], i: usize, lit: &[u8]) -> Result<(), HttpDateError> {
    for (k, &c) in lit.iter().enumerate() {
        if s.get(i + k) != Some(&c) {
            return Err(HttpDateError::Syntax(i + k));
        }
    }
    Ok(())
}

/// time-of-day "HH:MM:SS" at `i`.
fn time_of_day(s: &[u8], i: usize) -> Result<(u8, u8, u8), HttpDateError> {
    let h = d2(s, i)?;
    expect(s, i + 2, b":")?;
    let m = d2(s, i + 3)?;
    expect(s, i + 5, b":")?;
    let sec = d2(s, i + 6)?;
    if h > 23 || m > 59 || sec > 60 {
        return Err(HttpDateError::Range);
    }
    Ok((h as u8, m as u8, sec as u8))
}

#[inline(always)]
fn finish(o: &HttpOptions, year: i64, month: u8, day: u32, t: (u8, u8, u8), weekday: usize) -> Result<DateTime, HttpDateError> {
    // year is 0..=9999 here (four digits)
    if day.wrapping_sub(1) >= days_in_month_u32(year as u32, month as u32) {
        return Err(HttpDateError::Range);
    }
    let days = days_from_civil_0_9999(year as u32, month as u32, day);
    if o.check_weekday && Weekday::from_days(days) as usize != weekday {
        return Err(HttpDateError::Weekday);
    }
    if t.2 == 60 {
        let ok = match o.leap_seconds {
            LeapSeconds::Syntax => true,
            LeapSeconds::Reject => false,
            LeapSeconds::Table => t.0 == 23 && t.1 == 59 && is_leap_second_day(days),
        };
        if !ok {
            return Err(HttpDateError::LeapSecond);
        }
    }
    let date = Date::from_valid(year, month, day as u8);
    Ok(DateTime { date, hour: t.0, minute: t.1, second: t.2, nanos: 0, offset: Offset::Z })
}

/// Strict IMF-fixdate, e.g. `Sun, 06 Nov 1994 08:49:37 GMT`.
pub fn parse_imf_fixdate(s: &[u8]) -> Result<DateTime, HttpDateError> {
    parse_imf_fixdate_with(s, &HttpOptions::default())
}

pub fn parse_imf_fixdate_with(s: &[u8], o: &HttpOptions) -> Result<DateTime, HttpDateError> {
    if s.len() != 29 {
        // report the first wrong byte if the prefix is already wrong
        let n = s.len().min(29);
        let mut padded = [0u8; 29];
        padded[..n].copy_from_slice(&s[..n]);
        return Err(match imf_fields(&padded) {
            Err(HttpDateError::Syntax(i)) if i < n => HttpDateError::Syntax(i),
            _ => HttpDateError::Syntax(n),
        });
    }
    let (wd, day, month, year, t) = imf_fields(s)?;
    finish(o, year, month, day, t, wd)
}

#[allow(clippy::type_complexity)]
#[inline(always)]
fn imf_fields(s: &[u8]) -> Result<(usize, u32, u8, i64, (u8, u8, u8)), HttpDateError> {
    let wd = lookup3(s, 0, &DAYS)?;
    expect(s, 3, b", ")?;
    let day = d2(s, 5)?;
    expect(s, 7, b" ")?;
    let month = lookup3(s, 8, &MONTHS)? as u8 + 1;
    expect(s, 11, b" ")?;
    let year = d2(s, 12)? * 100 + d2(s, 14)?;
    expect(s, 16, b" ")?;
    let t = time_of_day(s, 17)?;
    expect(s, 25, b" GMT")?;
    Ok((wd, day, month, year as i64, t))
}

const LONG_DAYS: [&[u8]; 7] = [b"Monday", b"Tuesday", b"Wednesday", b"Thursday", b"Friday", b"Saturday", b"Sunday"];

/// Any of the three HTTP-date forms. `now` resolves two-digit RFC 850 years.
pub fn parse(s: &[u8], now: Timestamp) -> Result<DateTime, HttpDateError> {
    parse_with(s, now, &HttpOptions::default())
}

pub fn parse_with(s: &[u8], now: Timestamp, o: &HttpOptions) -> Result<DateTime, HttpDateError> {
    if s.len() == 29 && s.get(3) == Some(&b',') {
        return parse_imf_fixdate_with(s, o);
    }
    if s.len() == 24 && s.get(3) == Some(&b' ') {
        // asctime: "Sun Nov  6 08:49:37 1994"
        let wd = lookup3(s, 0, &DAYS)?;
        let month = lookup3(s, 4, &MONTHS)? as u8 + 1;
        expect(s, 7, b" ")?;
        let day = if s[8] == b' ' {
            let v = s[9].wrapping_sub(b'0');
            if v >= 10 {
                return Err(HttpDateError::Syntax(9));
            }
            v as u32
        } else {
            d2(s, 8)?
        };
        expect(s, 10, b" ")?;
        let t = time_of_day(s, 11)?;
        expect(s, 19, b" ")?;
        let year = d2(s, 20)? * 100 + d2(s, 22)?;
        return finish(o, year as i64, month, day, t, wd);
    }
    // rfc850: "Sunday, 06-Nov-94 08:49:37 GMT"
    let comma = s.iter().take(10).position(|&c| c == b',').ok_or(HttpDateError::Syntax(0))?;
    let wd = LONG_DAYS.iter().position(|d| *d == &s[..comma]).ok_or(HttpDateError::Syntax(0))?;
    let i = comma + 1;
    if s.len() != i + 23 {
        return Err(HttpDateError::Syntax(s.len().min(i + 23)));
    }
    expect(s, i, b" ")?;
    let day = d2(s, i + 1)?;
    expect(s, i + 3, b"-")?;
    let month = lookup3(s, i + 4, &MONTHS)? as u8 + 1;
    expect(s, i + 7, b"-")?;
    let yy = d2(s, i + 8)? as i64;
    expect(s, i + 10, b" ")?;
    let t = time_of_day(s, i + 11)?;
    expect(s, i + 19, b" GMT")?;
    // RFC 9110: more than 50 years in the future -> most recent past year with these digits.
    let (now_date, ..) = now.to_civil();
    let ny = now_date.year();
    // The unique year with these digits in (now - 50, now + 50].
    let mut year = ny - ny.rem_euclid(100) + yy;
    if year > ny + 50 {
        year -= 100;
    } else if year <= ny - 50 {
        year += 100;
    }
    finish(o, year, month, day, t, wd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Timestamp {
        Timestamp::from_secs(1_765_000_000) // 2025-12-06
    }

    #[test]
    fn format_examples() {
        let mut b = [0u8; 29];
        format(784_111_777, &mut b).unwrap();
        assert_eq!(&b, b"Sun, 06 Nov 1994 08:49:37 GMT");
        format(0, &mut b).unwrap();
        assert_eq!(&b, b"Thu, 01 Jan 1970 00:00:00 GMT");
        format(MIN_SECS, &mut b).unwrap();
        assert_eq!(&b, b"Sat, 01 Jan 0000 00:00:00 GMT");
        format(MAX_SECS, &mut b).unwrap();
        assert_eq!(&b, b"Fri, 31 Dec 9999 23:59:59 GMT");
        assert_eq!(format(MAX_SECS + 1, &mut b), Err(OutOfRange));
    }

    #[test]
    fn three_forms() {
        let want = Timestamp::from_secs(784_111_777);
        for s in ["Sun, 06 Nov 1994 08:49:37 GMT", "Sunday, 06-Nov-94 08:49:37 GMT", "Sun Nov  6 08:49:37 1994"] {
            let dt = parse(s.as_bytes(), now()).unwrap_or_else(|e| panic!("{s}: {e:?}"));
            assert_eq!(dt.to_timestamp(), Some(want), "{s}");
        }
        assert_eq!(parse_imf_fixdate(b"Sun, 06 Nov 1994 08:49:37 GMT").unwrap().to_timestamp(), Some(want));
        assert!(parse_imf_fixdate(b"Sunday, 06-Nov-94 08:49:37 GMT").is_err());
    }

    #[test]
    fn strictness() {
        use HttpDateError::*;
        let p = |s: &str| parse_imf_fixdate(s.as_bytes());
        assert_eq!(p("sun, 06 Nov 1994 08:49:37 GMT"), Err(Syntax(0)));
        assert_eq!(p("Sun, 06 nov 1994 08:49:37 GMT"), Err(Syntax(8)));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 gmt"), Err(Syntax(26)));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 UTC"), Err(Syntax(26)));
        assert_eq!(p("Sun, 6 Nov 1994 08:49:37 GMT"), Err(Syntax(6)));
        assert_eq!(p("Mon, 06 Nov 1994 08:49:37 GMT"), Err(Weekday));
        assert_eq!(p("Sun, 31 Nov 1994 08:49:37 GMT"), Err(Range));
        assert_eq!(p("Sun, 06 Nov 1994 24:00:00 GMT"), Err(Range));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:60 GMT"), Err(LeapSecond));
        assert!(p("Sat, 31 Dec 2016 23:59:60 GMT").is_ok());
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 GMT "), Err(Syntax(29)));
        assert_eq!(p("Sun, 06 Nov 1994 08:49"), Err(Syntax(22)));
        let abnf = parse_imf_fixdate_with(b"Mon, 06 Nov 1994 08:49:60 GMT", &HttpOptions::ABNF);
        assert!(abnf.is_ok());
    }

    #[test]
    fn rfc850_century() {
        let y = |s: &str| parse(s.as_bytes(), now()).map(|d| d.date.year());
        // now = 2025: "75" -> 2075 is exactly 50 years ahead, not more -> 2075
        assert_eq!(y("Thursday, 01-Jan-76 00:00:00 GMT"), Ok(1976)); // 2076 would be 51 years ahead
        assert_eq!(y("Tuesday, 01-Jan-75 00:00:00 GMT"), Ok(2075));
        assert_eq!(y("Saturday, 01-Jan-00 00:00:00 GMT"), Ok(2000));
        assert_eq!(y("Monday, 01-Jan-24 00:00:00 GMT"), Ok(2024));
    }
}
