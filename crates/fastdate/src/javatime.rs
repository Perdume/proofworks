//! A step-for-step transcription of `java.time.LocalDate.ofEpochDay` and
//! `LocalDate.toEpochDay` (OpenJDK 21.0.13, 25.0.5 and 27.0.1; the arithmetic is the
//! same in all three, only the leap-year test differs), with Java's `long`/`int`
//! semantics: truncating division, wrapping casts, and the range checks that throw
//! `DateTimeException` (here `None`).
//!
//! The source is pinned in `research/fastdate/javatime/upstream/` (excerpts and the
//! constants read out of them, `constants.txt`; the test `constants_match_java_source`
//! compares). This is the object of `PROOF.md` part IV (`fastdate check-javatime`,
//! `proofs/javatime.cert`), and `research/fastdate/javatime/Harness.java` runs the
//! real JDK on the same inputs.

/// The constants of the Java code, named as in `upstream/constants.txt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JavaConsts {
    pub days_per_cycle: i64,
    pub days_0000_to_1970: i64,
    /// `zeroDay -= 60`.
    pub march_shift: i64,
    /// `(400 * zeroDay + 591) / DAYS_PER_CYCLE`.
    pub year_est_mul: i64,
    pub year_est_add: i64,
    /// `(marchDoy0 * 5 + 2) / 153`.
    pub month_mul: i32,
    pub month_add: i32,
    pub month_div: i32,
    /// `(marchMonth0 * 306 + 5) / 10`.
    pub dom_mul: i32,
    pub dom_add: i32,
    pub dom_div: i32,
    /// `marchDoy0 >= 306`.
    pub jan_doy: i32,
    /// `(367 * m - 362) / 12` in `toEpochDay`.
    pub to_month_mul: i64,
    pub to_month_sub: i64,
    pub to_month_div: i64,
    pub epoch_day_min: i64,
    pub epoch_day_max: i64,
    pub year_min: i64,
    pub year_max: i64,
}

/// OpenJDK 21.0.13 .. 27.0.1.
pub const JAVA: JavaConsts = JavaConsts {
    days_per_cycle: 146_097,
    days_0000_to_1970: 719_528,
    march_shift: 60,
    year_est_mul: 400,
    year_est_add: 591,
    month_mul: 5,
    month_add: 2,
    month_div: 153,
    dom_mul: 306,
    dom_add: 5,
    dom_div: 10,
    jan_doy: 306,
    to_month_mul: 367,
    to_month_sub: 362,
    to_month_div: 12,
    epoch_day_min: -365_243_219_162,
    epoch_day_max: 365_241_780_471,
    year_min: -999_999_999,
    year_max: 999_999_999,
};

/// The two leap-year tests in the pinned releases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeapRule {
    /// JDK 21: `((y & 3) == 0) && ((y % 100) != 0 || (y % 400) == 0)` (`IsoChronology`).
    Textbook,
    /// JDK 25 and later: `(y & 15) == 0 ? (y & 3) == 0 : (y & 3) == 0 && y % 100 != 0` (`Year.isLeap`).
    Mask16,
}

pub fn is_leap(rule: LeapRule, y: i64) -> bool {
    match rule {
        LeapRule::Textbook => (y & 3) == 0 && (y.wrapping_rem(100) != 0 || y.wrapping_rem(400) == 0),
        LeapRule::Mask16 => {
            if (y & 15) == 0 {
                (y & 3) == 0
            } else {
                (y & 3) == 0 && y.wrapping_rem(100) != 0
            }
        }
    }
}

/// `LocalDate.ofEpochDay(epochDay)`: `None` where Java throws.
pub fn of_epoch_day(c: &JavaConsts, epoch_day: i64) -> Option<(i32, i32, i32)> {
    of_epoch_day_traced(c, epoch_day).map(|t| t.0)
}

/// The intermediate state the proof's lemma is about: `zeroDay` after the negative
/// adjustment, `adjust`, and `yearEst` after the estimate fix (before `+ adjust`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    pub zero_day: i64,
    pub adjust: i64,
    pub year_est: i64,
}

/// [`of_epoch_day`] with its [`Trace`].
pub fn of_epoch_day_traced(c: &JavaConsts, epoch_day: i64) -> Option<((i32, i32, i32), Trace)> {
    if epoch_day < c.epoch_day_min || epoch_day > c.epoch_day_max {
        return None; // EPOCH_DAY.checkValidValue
    }
    let p = c.days_per_cycle;
    let mut zero_day = epoch_day.wrapping_add(c.days_0000_to_1970);
    zero_day = zero_day.wrapping_sub(c.march_shift);
    let mut adjust = 0i64;
    if zero_day < 0 {
        let adjust_cycles = zero_day.wrapping_add(1) / p - 1;
        adjust = adjust_cycles.wrapping_mul(400);
        zero_day = zero_day.wrapping_add(adjust_cycles.wrapping_neg().wrapping_mul(p));
    }
    let doy = |y: i64| zero_day.wrapping_sub(365i64.wrapping_mul(y).wrapping_add(y / 4).wrapping_sub(y / 100).wrapping_add(y / 400));
    let mut year_est = c.year_est_mul.wrapping_mul(zero_day).wrapping_add(c.year_est_add) / p;
    let mut doy_est = doy(year_est);
    if doy_est < 0 {
        year_est -= 1;
        doy_est = doy(year_est);
    }
    let trace = Trace { zero_day, adjust, year_est };
    year_est = year_est.wrapping_add(adjust);
    let march_doy0 = doy_est as i32;
    let march_month0 = march_doy0.wrapping_mul(c.month_mul).wrapping_add(c.month_add) / c.month_div;
    let mut month = march_month0 + 3;
    if month > 12 {
        month -= 12;
    }
    let dom = march_doy0 - march_month0.wrapping_mul(c.dom_mul).wrapping_add(c.dom_add) / c.dom_div + 1;
    if march_doy0 >= c.jan_doy {
        year_est += 1;
    }
    Some(((year_est as i32, month, dom), trace))
}

/// `LocalDate.of(year, month, dayOfMonth)`: `None` where Java throws.
pub fn of(c: &JavaConsts, rule: LeapRule, year: i64, month: i64, day: i64) -> Option<(i32, i32, i32)> {
    if year < c.year_min || year > c.year_max || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if day > 28 {
        let dom = match month {
            2 => 28 + is_leap(rule, year) as i64,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if day > dom {
            return None;
        }
    }
    Some((year as i32, month as i32, day as i32))
}

/// `LocalDate.toEpochDay()` of a date made by [`of`].
pub fn to_epoch_day(c: &JavaConsts, rule: LeapRule, date: (i32, i32, i32)) -> i64 {
    let (y, m) = (date.0 as i64, date.1 as i64);
    let mut total = 0i64;
    total = total.wrapping_add(365i64.wrapping_mul(y));
    if y >= 0 {
        total = total.wrapping_add((y + 3) / 4 - (y + 99) / 100 + (y + 399) / 400);
    } else {
        total = total.wrapping_sub(y / -4 - y / -100 + y / -400);
    }
    total = total.wrapping_add(c.to_month_mul.wrapping_mul(m).wrapping_sub(c.to_month_sub) / c.to_month_div);
    total = total.wrapping_add(date.2 as i64 - 1);
    if m > 2 {
        total -= 1;
        if !is_leap(rule, y) {
            total -= 1;
        }
    }
    total.wrapping_sub(c.days_0000_to_1970)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_java_source() {
        let text = include_str!("../../../research/fastdate/javatime/upstream/constants.txt");
        let c = &JAVA;
        let want: [(&str, i64); 19] = [
            ("days_per_cycle", c.days_per_cycle),
            ("days_0000_to_1970", c.days_0000_to_1970),
            ("march_shift", c.march_shift),
            ("year_est_mul", c.year_est_mul),
            ("year_est_add", c.year_est_add),
            ("month_mul", c.month_mul as i64),
            ("month_add", c.month_add as i64),
            ("month_div", c.month_div as i64),
            ("dom_mul", c.dom_mul as i64),
            ("dom_add", c.dom_add as i64),
            ("dom_div", c.dom_div as i64),
            ("jan_doy", c.jan_doy as i64),
            ("to_month_mul", c.to_month_mul),
            ("to_month_sub", c.to_month_sub),
            ("to_month_div", c.to_month_div),
            ("epoch_day_min", c.epoch_day_min),
            ("epoch_day_max", c.epoch_day_max),
            ("year_min", c.year_min),
            ("year_max", c.year_max),
        ];
        let mut n = 0;
        for line in text.lines() {
            let (k, v) = line.split_once(" = ").expect("key = value");
            if let Some(rel) = k.strip_prefix("leap_rule_") {
                let want = if rel == "jdk-21.0.13" { "textbook" } else { "mask16" };
                assert_eq!(v, want, "{k}");
                continue;
            }
            let w = want.iter().find(|w| w.0 == k).unwrap_or_else(|| panic!("constant {k} not transcribed"));
            assert_eq!(w.1, v.parse::<i64>().expect("integer"), "{k}");
            n += 1;
        }
        assert_eq!(n, want.len());
    }

    #[test]
    fn known_values() {
        let c = &JAVA;
        assert_eq!(of_epoch_day(c, 0), Some((1970, 1, 1)));
        assert_eq!(of_epoch_day(c, -1), Some((1969, 12, 31)));
        assert_eq!(of_epoch_day(c, 11_016), Some((2000, 2, 29)));
        assert_eq!(of_epoch_day(c, c.epoch_day_min), Some((-999_999_999, 1, 1)));
        assert_eq!(of_epoch_day(c, c.epoch_day_max), Some((999_999_999, 12, 31)));
        assert_eq!(of_epoch_day(c, c.epoch_day_max + 1), None);
        for rule in [LeapRule::Textbook, LeapRule::Mask16] {
            assert_eq!(to_epoch_day(c, rule, (2000, 2, 29)), 11_016);
            assert_eq!(of(c, rule, 1900, 2, 29), None);
            assert_eq!(of(c, rule, 2000, 2, 29), Some((2000, 2, 29)));
        }
    }
}
