//! UTC instants, UTC offsets and the leap-second table.

use crate::civil::{Date, civil_from_days, days_from_civil};

/// Seconds per day.
pub const DAY: i64 = 86_400;

/// A UTC instant: seconds since 1970-01-01T00:00:00Z (POSIX time, no leap seconds)
/// plus nanoseconds. Every `i64` second count is a valid instant: its date lies inside
/// the proved range of [`civil_from_days`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Timestamp {
    secs: i64,
    nanos: u32,
}

impl Timestamp {
    pub const UNIX_EPOCH: Timestamp = Timestamp { secs: 0, nanos: 0 };
    pub const MIN: Timestamp = Timestamp { secs: i64::MIN, nanos: 0 };
    pub const MAX: Timestamp = Timestamp { secs: i64::MAX, nanos: 999_999_999 };

    /// `None` if `nanos >= 1_000_000_000`.
    #[inline]
    pub const fn new(secs: i64, nanos: u32) -> Option<Timestamp> {
        if nanos < 1_000_000_000 { Some(Timestamp { secs, nanos }) } else { None }
    }
    #[inline]
    pub const fn from_secs(secs: i64) -> Timestamp {
        Timestamp { secs, nanos: 0 }
    }
    #[inline]
    pub const fn secs(self) -> i64 {
        self.secs
    }
    #[inline]
    pub const fn nanos(self) -> u32 {
        self.nanos
    }
    /// UTC calendar date and time of day `(date, hour, minute, second)`.
    #[inline]
    pub const fn to_civil(self) -> (Date, u8, u8, u8) {
        let days = self.secs.div_euclid(DAY);
        let sod = self.secs.rem_euclid(DAY) as u32;
        let (y, m, d) = civil_from_days(days);
        let date = match Date::new(y, m, d) {
            Some(d) => d,
            None => panic!("unreachable: every i64 timestamp is in the proved range"),
        };
        (date, (sod / 3600) as u8, (sod / 60 % 60) as u8, (sod % 60) as u8)
    }
    /// The instant of a UTC civil date and time. `None` if it does not fit `i64`
    /// seconds or a field is out of range (`second` may be 60: POSIX maps 23:59:60 to
    /// the next day's 00:00:00).
    pub const fn from_civil(date: Date, hour: u8, minute: u8, second: u8, nanos: u32) -> Option<Timestamp> {
        if hour > 23 || minute > 59 || second > 60 || nanos >= 1_000_000_000 {
            return None;
        }
        let days = date.to_days() as i128;
        let secs = days * DAY as i128 + hour as i128 * 3600 + minute as i128 * 60 + second as i128;
        if secs < i64::MIN as i128 || secs > i64::MAX as i128 {
            return None;
        }
        Some(Timestamp { secs: secs as i64, nanos })
    }
    /// Current time (feature `std`).
    #[cfg(feature = "std")]
    pub fn now() -> Timestamp {
        std::time::SystemTime::now().into()
    }
}

#[cfg(feature = "std")]
impl From<std::time::SystemTime> for Timestamp {
    fn from(t: std::time::SystemTime) -> Timestamp {
        match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => Timestamp { secs: d.as_secs() as i64, nanos: d.subsec_nanos() },
            Err(e) => {
                let d = e.duration();
                if d.subsec_nanos() == 0 {
                    Timestamp { secs: -(d.as_secs() as i64), nanos: 0 }
                } else {
                    Timestamp { secs: -(d.as_secs() as i64) - 1, nanos: 1_000_000_000 - d.subsec_nanos() }
                }
            }
        }
    }
}

/// A UTC offset as RFC 3339 writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Offset {
    /// `Z` (UTC).
    #[default]
    Z,
    /// `+HH:MM` / `-HH:MM`, minutes east of UTC, `-1439..=1439`. `Fixed(0)` is `+00:00`.
    Fixed(i16),
    /// `-00:00`: the time is UTC, the local offset is unknown (RFC 3339 section 4.3).
    Unknown,
}

impl Offset {
    /// Minutes east of UTC (`Z` and `Unknown` are 0).
    #[inline]
    pub const fn minutes(self) -> i32 {
        match self {
            Offset::Fixed(m) => m as i32,
            _ => 0,
        }
    }
    /// `true` when the offset fits `+-23:59`.
    #[inline]
    pub const fn is_valid(self) -> bool {
        match self {
            Offset::Fixed(m) => m > -1440 && m < 1440,
            _ => true,
        }
    }
}

/// UTC days (days since 1970-01-01) whose last minute had a 61st second.
///
/// All 27 positive leap seconds, 1972-06-30 to 2016-12-31. The list is final: IERS
/// Bulletin C 72 announced no leap second for 2026-12-31, and CGPM Resolution 5
/// (2026) makes UTC continuous from 2027-05-20, before the next possible insertion
/// date (2027-06-30); the IANA tz `leapseconds` file says the same.
pub const LEAP_SECOND_DAYS: [i64; 27] = {
    const YM: [(i64, u8); 27] = [
        (1972, 6),
        (1972, 12),
        (1973, 12),
        (1974, 12),
        (1975, 12),
        (1976, 12),
        (1977, 12),
        (1978, 12),
        (1979, 12),
        (1981, 6),
        (1982, 6),
        (1983, 6),
        (1985, 6),
        (1987, 12),
        (1989, 12),
        (1990, 12),
        (1992, 6),
        (1993, 6),
        (1994, 6),
        (1995, 12),
        (1997, 6),
        (1998, 12),
        (2005, 12),
        (2008, 12),
        (2012, 6),
        (2015, 6),
        (2016, 12),
    ];
    let mut out = [0i64; 27];
    let mut i = 0;
    while i < 27 {
        let (y, m) = YM[i];
        out[i] = days_from_civil(y, m, if m == 6 { 30 } else { 31 });
        i += 1;
    }
    out
};

/// `true` if the UTC day `days` ended with a leap second (23:59:60).
#[inline]
pub fn is_leap_second_day(days: i64) -> bool {
    // 1972-06-30 .. 2016-12-31; binary search over 27 entries
    LEAP_SECOND_DAYS.binary_search(&days).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil_round_trip() {
        for s in [i64::MIN, -1, 0, 1, 951_782_400, 4_102_444_799, i64::MAX] {
            let (d, h, m, sec) = Timestamp::from_secs(s).to_civil();
            assert_eq!(Timestamp::from_civil(d, h, m, sec, 0), Some(Timestamp::from_secs(s)));
        }
        let (d, h, m, s) = Timestamp::from_secs(951_782_400).to_civil();
        assert_eq!((d.year(), d.month(), d.day(), h, m, s), (2000, 2, 29, 0, 0, 0));
    }
    #[test]
    fn leap_table() {
        assert!(LEAP_SECOND_DAYS.windows(2).all(|w| w[0] < w[1]));
        assert!(is_leap_second_day(days_from_civil(2016, 12, 31)));
        assert!(!is_leap_second_day(days_from_civil(2016, 12, 30)));
        assert!(!is_leap_second_day(days_from_civil(2026, 12, 31)));
        // TAI-UTC was 10 s in 1972 and is 37 s now: 27 insertions
        assert_eq!(LEAP_SECOND_DAYS.len(), 37 - 10);
    }
    #[cfg(feature = "std")]
    #[test]
    fn system_time() {
        use std::time::{Duration, UNIX_EPOCH};
        assert_eq!(Timestamp::from(UNIX_EPOCH - Duration::from_millis(1500)), Timestamp::new(-2, 500_000_000).unwrap());
        assert_eq!(Timestamp::from(UNIX_EPOCH + Duration::from_millis(1500)), Timestamp::new(1, 500_000_000).unwrap());
    }
}

/// A civil date and time of day with an offset, as written in RFC 3339 or HTTP-date.
/// `second` may be 60 (a leap second, if the parser's policy allowed it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanos: u32,
    pub offset: Offset,
}

impl DateTime {
    /// The local date-time of `ts` at `offset`. `None` only if the local time leaves
    /// the `i64` second range.
    pub const fn from_timestamp(ts: Timestamp, offset: Offset) -> Option<DateTime> {
        let Some(local) = ts.secs.checked_add(offset.minutes() as i64 * 60) else { return None };
        let (date, hour, minute, second) = Timestamp::from_secs(local).to_civil();
        Some(DateTime { date, hour, minute, second, nanos: ts.nanos, offset })
    }
    /// POSIX seconds of this local time minus the offset. 23:59:60 maps to the next
    /// day's 00:00:00, as the POSIX "seconds since the Epoch" formula does. `None`
    /// only outside the `i64` range.
    pub const fn to_timestamp(&self) -> Option<Timestamp> {
        let days = self.date.to_days() as i128;
        let secs = days * DAY as i128 + self.hour as i128 * 3600 + self.minute as i128 * 60 + self.second as i128 - self.offset.minutes() as i128 * 60;
        if secs < i64::MIN as i128 || secs > i64::MAX as i128 {
            return None;
        }
        Some(Timestamp { secs: secs as i64, nanos: self.nanos })
    }
}
