//! What a pattern token means, independent of the dialect that spelled it.
//!
//! Two tokens with equal `Spec`s print the same text for every instant in the
//! supported range (years 1583..=9999), which is what `translate` relies on.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use crate::Locale;
use crate::civil::{Moment, WeekRule};

/// Which week numbering a week field follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weeks {
    /// The locale's rule (`en`, `en-US`: Sunday + 1 day; `en-GB`: ISO).
    Locale,
    /// ISO 8601 (Monday + 4 days).
    Iso,
    /// Sunday first, week 1 begins on the year's first Sunday (MySQL `%V`
    /// and `%X`, mode 2 of `WEEK()`).
    FirstSunday,
}

impl Weeks {
    pub fn rule(self, locale: Locale) -> WeekRule {
        match self {
            Weeks::Iso => WeekRule::ISO,
            Weeks::FirstSunday => WeekRule { first: 7, min_days: 7 },
            Weeks::Locale => locale.week_rule(),
        }
    }
}

/// Numeric fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumField {
    /// Proleptic year, signed (`u` in java.time, `%Y`).
    Year,
    /// Year of era, always positive (`y`).
    YearOfEra,
    /// Week-based year (`Y`, `%G`, date-fns `R`).
    WeekYear(Weeks),
    /// `%C`: year / 100.
    Century,
    Quarter,
    Month,
    /// Week of the week-based year (`w`, `%V`, date-fns `I`).
    WeekOfYear(Weeks),
    /// `%U`: weeks starting Sunday, days before the first Sunday in week 0.
    WeekOfYearSunday0,
    /// `%W`: as `%U` with Monday.
    WeekOfYearMonday0,
    /// MySQL `%u`: ISO weeks counted within the calendar year, 0..=53: the
    /// January days of the previous year's last week are week 0, the
    /// December days of next year's week 1 stay in week 53.
    WeekOfYearIsoZero,
    /// `W`: week of month under the locale's rule (can be 0).
    WeekOfMonth,
    DayOfMonth,
    DayOfYear,
    /// `F`: (day of month - 1) / 7 + 1.
    DayOfWeekInMonth,
    /// `e`, `c`: 1 = the locale's first day of the week.
    LocalWeekday,
    /// moment `e`: 0 = the locale's first day of the week.
    LocalWeekday0,
    /// `%u`, date-fns `i`, SimpleDateFormat `u`: 1 = Monday .. 7 = Sunday.
    IsoWeekday,
    /// `%w`: 0 = Sunday .. 6 = Saturday.
    Weekday0,
    /// `H`, `%H`: 0..=23.
    Hour23,
    /// `h`, `%I`: 1..=12.
    Hour12,
    /// `K`: 0..=11.
    Hour11,
    /// `k`: 1..=24.
    Hour24,
    Minute,
    Second,
    /// SimpleDateFormat `S`: milliseconds 0..=999 as an integer (not a fraction).
    MilliOfSecond,
    /// `n`: nanoseconds 0..=999999999 as an integer.
    NanoOfSecond,
    /// `A`: milliseconds since local midnight.
    MilliOfDay,
    /// `N`: nanoseconds since local midnight.
    NanoOfDay,
    /// `%s`, date-fns `t`: seconds since the Unix epoch.
    EpochSeconds,
    /// date-fns `t`: milliseconds since the epoch / 1000, truncated toward
    /// zero (one more than `EpochSeconds` before 1970 when there is a
    /// fraction).
    EpochSecondsTrunc,
    /// Python/PHP `%s`: the local wall clock read as if it were in the
    /// process's zone (UTC here): epoch seconds + UTC offset, one hour less
    /// in daylight-saving time.
    EpochSecondsWall,
    /// date-fns `T`: milliseconds since the Unix epoch.
    EpochMillis,
    /// java.time `g`: Modified Julian Day of the local date.
    ModifiedJulianDay,
    /// ICU `g`, PostgreSQL `J`: Julian Day Number of the local date.
    JulianDay,
    /// PHP `z`: day of the year counted from 0.
    DayOfYear0,
    /// PHP `t`: number of days in the month.
    DaysInMonth,
    /// PHP `L`: 1 in a leap year, else 0.
    LeapYear,
    /// PHP `I`: 1 while daylight-saving time is in force (the larger of the
    /// zone's two offsets, so Europe/Dublin's summer), else 0.
    Dst,
    /// PHP `Z`: UTC offset in seconds, east positive.
    OffsetSeconds,
    /// PostgreSQL `TZM`: the minutes of the UTC offset, 0..=59, unsigned.
    OffsetMinutes,
    /// PHP `B`: Swatch Internet time, 0..=999 beats of the day in UTC+1.
    Swatch,
    /// PostgreSQL `CC`: the century as counted, 2025 is in the 21st.
    CenturyCount,
    /// PostgreSQL `Y,YYY`: year / 1000.
    YearThousands,
    /// PostgreSQL `YYY`: the last three digits of the year.
    YearMod1000,
    /// PostgreSQL `Y`: the last digit of the year.
    YearMod10,
    /// PostgreSQL `IYY`: the last three digits of the ISO week-based year.
    IsoYearMod1000,
    /// PostgreSQL `I`: the last digit of the ISO week-based year.
    IsoYearMod10,
    /// PostgreSQL `D`: 1 = Sunday .. 7 = Saturday.
    Weekday1,
    /// PostgreSQL `WW`: (day of year - 1) / 7 + 1, weeks counted from
    /// January 1 whatever its weekday.
    WeekOfYearFromJan1,
    /// PostgreSQL `IDDD`: day of the ISO week-based year, 1..=371.
    IsoDayOfYear,
    /// PostgreSQL `SSSS`: seconds since local midnight.
    SecondOfDay,
    /// The first `n` digits of the fraction of a second as a number
    /// (PostgreSQL `FF1`..`FF6` with `TH`).
    FractionDigits(u8),
}

/// Padding of a numeric field up to its minimum width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pad {
    Zero,
    Space,
}

/// When a sign is printed in front of a non-negative number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    /// Only `-` for negative values.
    Normal,
    /// java.time `SignStyle.EXCEEDS_PAD`: `+` when the value needs more
    /// digits than the minimum width (`yyyy` prints year 10000 as `+10000`).
    ExceedsPad,
}

/// Text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextField {
    Era,
    Month,
    Weekday,
    Quarter,
    /// AM/PM marker.
    AmPm,
    /// `A.M.` / `P.M.` (PostgreSQL `A.M.`, `a.m.` with lower case).
    AmPmDotted,
    /// `A.D.` (PostgreSQL `A.D.`, .NET `g`).
    EraDotted,
    /// Month in Roman numerals, `I`..`XII` (PostgreSQL `RM`).
    RomanMonth,
    /// `b` / `B`: AM/PM with noon (and midnight), or flexible day periods
    /// ("in the morning", "at night"); each library draws the lines
    /// differently.
    DayPeriod(PeriodRule),
}

/// How a library picks a day period.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeriodRule {
    /// date-fns `b`: "noon" for the whole hour 12, "midnight" for hour 0,
    /// else AM/PM.
    DateFnsNoon,
    /// ICU `b`: "noon" at 12:00 (the minute and second count only when the
    /// pattern prints them), else AM/PM; never "midnight".
    IcuNoon { minute: bool, second: bool },
    /// java.time `B`: midnight at 00:00, noon at 12:00, morning 06-12,
    /// afternoon 12-18, evening 18-21, night 21-06.
    Java,
    /// ICU 78 `B`: noon as for ICU `b`; morning 00-12, afternoon 12-18,
    /// evening 18-21, night 21-24.
    Icu { minute: bool, second: bool },
    /// date-fns `B`: night 00-04, morning 04-12, afternoon 12-17,
    /// evening 17-24.
    DateFns,
}

/// Whose English names a text field uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Names {
    /// CLDR as Java 21 and ICU 78 ship it: `en-GB` writes "Sept" and "am"/"pm".
    Cldr,
    /// date-fns `enUS` / `enGB`: "Sep" and "AM"/"PM" in every locale.
    DateFns,
    /// The C/POSIX locale of strftime.
    Posix,
}

/// Whose zone-name table a zone field uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZoneNames {
    Java,
    Sdf,
    Icu,
}

/// Width of a text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Width {
    Abbreviated,
    Wide,
    Narrow,
    /// Two-letter weekday (`EEEEEE`: "Mo").
    Short,
}

/// Case conversion applied after the text is chosen (strftime `^`/`#`,
/// date-fns `aaa`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Case {
    AsIs,
    Upper,
    Lower,
}

/// UTC offset styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OffsetStyle {
    /// ISO 8601: `Z` (or `+00`) for zero when `z_for_zero`; `colon` between
    /// fields; `minutes`: 0 = only when non-zero (`+09`, `+0530`),
    /// 1 = always, 2 = never (SimpleDateFormat `X` prints `-03` for -03:30);
    /// `seconds`: 0 = never, 1 = when non-zero, 2 = always (Go `-07:00:00`).
    Iso { z_for_zero: bool, colon: bool, minutes: u8, seconds: u8 },
    /// .NET `z`: the signed hours without padding (`+9`, `-5`, `-3` for
    /// -03:30).
    Hour,
    /// dayjs `Z` / `ZZ`: the offset in whole minutes (truncated) rounded to
    /// the nearest quarter hour, `+HH:MM` or `+HHMM`.
    Quarter { colon: bool },
    /// PHP `p`: `Z` when the zone's abbreviation is `UTC`, else `+HH:MM`
    /// (Europe/London in winter prints `+00:00`).
    UtcZ,
    /// PostgreSQL `OF`: `+HH` (`+H` with `FM`), then `:MM` whenever the
    /// offset is not a whole number of hours.
    WholeHours { pad: bool },
    /// Localized GMT: `GMT+9` (short) or `GMT+09:00` (long). `gmt_for_zero`:
    /// java.time prints plain `GMT` for a zero offset, ICU and date-fns
    /// print `GMT+0` / `GMT+00:00`.
    Gmt { long: bool, gmt_for_zero: bool },
    /// Ruby `%:::z`: `+09`, `+05:30`, `+05:30:15` (as few fields as needed).
    Minimal,
}

/// Zone text styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZoneStyle {
    /// tz database abbreviation (`%Z`): `EST`, `KST`, `+0530`.
    Abbreviation,
    /// The abbreviation in lower case (PostgreSQL `tz`: `est`).
    AbbreviationLower,
    /// Zone identifier (`VV`): `America/New_York`.
    Id,
    /// CLDR names, looked up per dialect: specific short `z` (`EST`,
    /// `GMT+9`), specific long `zzzz`, generic short `v`, generic long
    /// `vvvv`, short id `V`, exemplar city `VVV`, generic location `VVVV`.
    SpecificShort,
    SpecificLong,
    GenericShort,
    GenericLong,
    ShortId,
    City,
    GenericLocation,
}

/// The meaning of one pattern token.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Spec {
    /// Literal text.
    Literal(String),
    /// A number: at least `min` digits padded with `pad` (no padding when
    /// `pad` is `None`), `two_digits` keeps only the last two digits.
    Num {
        field: NumField,
        min: u8,
        pad: Option<Pad>,
        two_digits: bool,
        sign: Sign,
    },
    /// The number with an English ordinal suffix (date-fns `do`: `29th`).
    Ordinal(NumField),
    Text {
        field: TextField,
        width: Width,
        standalone: bool,
        case: Case,
        names: Names,
    },
    /// Fraction of a second, `digits` long, truncated. `precision` is how
    /// many digits the dialect's clock has (9 java.time, 6 Python, 3 for
    /// `java.util.Date`-based APIs); further digits print as `0`.
    Fraction {
        digits: u8,
        precision: u8,
    },
    Offset(OffsetStyle),
    /// Zone text; `names` picks the library's name table for the CLDR styles.
    Zone(ZoneStyle, ZoneNames),
    /// The English ordinal suffix (`st`, `nd`, `rd`, `th`) of a number,
    /// without the number (PHP `S`, PostgreSQL `TH`).
    OrdinalSuffix(NumField, Case),
    /// Fraction of a second as Go `.999` and .NET `FFF` print it: `digits`
    /// truncated digits with trailing zeros removed, after `separator`;
    /// nothing at all (not even the separator) when every digit is zero.
    FractionTrimmed {
        digits: u8,
        separator: Option<char>,
    },
    /// The inner field right-padded with spaces to `width` characters
    /// (PostgreSQL `Month`, `Day`, `RM` without `FM`).
    Padded(Box<Spec>, u8),
    /// The inner field of the instant in UTC rather than in the zone (.NET
    /// `r` and `u`).
    Utc(Box<Spec>),
}

impl Spec {
    pub(crate) fn num(field: NumField, min: usize) -> Spec {
        Spec::Num { field, min: min.min(255) as u8, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
    }

    /// One-line English explanation.
    pub fn describe(&self) -> String {
        match self {
            Spec::Literal(s) => format!("literal {s:?}"),
            Spec::Num { field, min, pad, two_digits, sign } => {
                let mut d = String::from(num_name(*field));
                if *two_digits {
                    d.push_str(", last two digits");
                } else if pad.is_some() && *min > 1 {
                    d.push_str(&format!(", at least {min} digits"));
                }
                if *pad == Some(Pad::Space) && *min > 1 {
                    d.push_str(" (space padded)");
                }
                if *sign == Sign::ExceedsPad {
                    d.push_str(", '+' when longer");
                }
                d
            }
            Spec::Ordinal(f) => format!("{} as an English ordinal (1st, 2nd)", num_name(*f)),
            Spec::Text { field, width, standalone, case, .. } => {
                let f = match field {
                    TextField::Era => "era",
                    TextField::Month => "month name",
                    TextField::Weekday => "weekday name",
                    TextField::Quarter => "quarter name",
                    TextField::AmPm => "AM/PM marker",
                    TextField::AmPmDotted => "A.M./P.M. marker",
                    TextField::EraDotted => "era with dots (A.D.)",
                    TextField::RomanMonth => "month in Roman numerals",
                    TextField::DayPeriod(PeriodRule::DateFnsNoon | PeriodRule::IcuNoon { .. }) => "AM/PM/noon marker",
                    TextField::DayPeriod(_) => "day period (in the morning, at night)",
                };
                let w = match width {
                    Width::Abbreviated => "abbreviated",
                    Width::Wide => "full",
                    Width::Narrow => "narrow",
                    Width::Short => "short",
                };
                let mut d = format!("{w} {f}");
                if *standalone {
                    d.push_str(" (stand-alone form)");
                }
                match case {
                    Case::Upper => d.push_str(", upper case"),
                    Case::Lower => d.push_str(", lower case"),
                    Case::AsIs => {}
                }
                d
            }
            Spec::Fraction { digits, precision } => {
                if digits > precision {
                    format!("fraction of second, {digits} digits (only {precision} carry data, the rest are 0)")
                } else {
                    format!("fraction of second, {digits} digits")
                }
            }
            Spec::Offset(o) => match o {
                OffsetStyle::Iso { z_for_zero, colon, minutes, seconds } => {
                    let mut d = String::from(match (colon, minutes) {
                        (_, 2) => "UTC offset hours +HH (minutes dropped)",
                        (false, 0) => "UTC offset +HH[MM]",
                        (false, _) => "UTC offset +HHMM",
                        (true, 0) => "UTC offset +HH[:MM]",
                        (true, _) => "UTC offset +HH:MM",
                    });
                    if *seconds == 1 {
                        d.push_str(if *colon { "[:SS]" } else { "[SS]" });
                    } else if *seconds == 2 {
                        d.push_str(if *colon { ":SS" } else { "SS" });
                    }
                    if *z_for_zero {
                        d.push_str(", 'Z' for zero");
                    }
                    d
                }
                OffsetStyle::Gmt { long, gmt_for_zero } => {
                    let mut d = String::from(if *long { "localized GMT offset GMT+HH:MM" } else { "localized GMT offset GMT+H[:MM]" });
                    if *gmt_for_zero {
                        d.push_str(", plain 'GMT' for zero");
                    }
                    d
                }
                OffsetStyle::Minimal => String::from("UTC offset +HH[:MM[:SS]]"),
                OffsetStyle::Hour => String::from("UTC offset hours +H (unpadded, minutes dropped)"),
                OffsetStyle::UtcZ => String::from("UTC offset +HH:MM, 'Z' when the zone is UTC itself"),
                OffsetStyle::WholeHours { pad } => String::from(if *pad { "UTC offset +HH[:MM]" } else { "UTC offset +H[:MM] (hours unpadded)" }),
                OffsetStyle::Quarter { colon } => {
                    String::from(if *colon { "UTC offset +HH:MM rounded to a quarter hour" } else { "UTC offset +HHMM rounded to a quarter hour" })
                }
            },
            Spec::Zone(z, _) => String::from(match z {
                ZoneStyle::Abbreviation => "time zone abbreviation from the tz database (EST, KST)",
                ZoneStyle::AbbreviationLower => "time zone abbreviation in lower case (est, kst)",
                ZoneStyle::Id => "time zone ID (America/New_York)",
                ZoneStyle::SpecificShort => "short specific zone name (EST, or GMT-5 when the locale has none)",
                ZoneStyle::SpecificLong => "long specific zone name (Eastern Standard Time)",
                ZoneStyle::GenericShort => "short generic zone name (ET)",
                ZoneStyle::GenericLong => "long generic zone name (Eastern Time)",
                ZoneStyle::ShortId => "short zone ID (usnyc)",
                ZoneStyle::City => "exemplar city (New York)",
                ZoneStyle::GenericLocation => "generic location name (New York Time)",
            }),
            Spec::OrdinalSuffix(f, case) => {
                let c = if *case == Case::Upper { "ST, ND, RD, TH" } else { "st, nd, rd, th" };
                format!("English ordinal suffix ({c}) of the {}", num_name(*f))
            }
            Spec::FractionTrimmed { digits, separator } => match separator {
                Some(c) => format!("'{c}' and fraction of second, up to {digits} digits, trailing zeros removed (nothing when zero)"),
                None => format!("fraction of second, up to {digits} digits, trailing zeros removed"),
            },
            Spec::Padded(inner, w) => format!("{}, padded with spaces to {w} characters", inner.describe()),
            Spec::Utc(inner) => format!("{} (in UTC)", inner.describe()),
        }
    }

    /// Whether the token's output depends on the locale (names, week rules).
    pub fn locale_dependent(&self) -> bool {
        match self {
            Spec::Text { .. }
            | Spec::Zone(
                ZoneStyle::SpecificShort
                | ZoneStyle::SpecificLong
                | ZoneStyle::GenericShort
                | ZoneStyle::GenericLong
                | ZoneStyle::City
                | ZoneStyle::GenericLocation,
                _,
            ) => true,
            Spec::Num { field, .. } | Spec::Ordinal(field) | Spec::OrdinalSuffix(field, _) => {
                matches!(
                    field,
                    NumField::WeekYear(Weeks::Locale)
                        | NumField::WeekOfYear(Weeks::Locale)
                        | NumField::WeekOfMonth
                        | NumField::LocalWeekday
                        | NumField::LocalWeekday0
                )
            }
            Spec::Padded(inner, _) | Spec::Utc(inner) => inner.locale_dependent(),
            _ => false,
        }
    }
}

pub(crate) fn num_name(f: NumField) -> &'static str {
    match f {
        NumField::Year => "year (proleptic, signed)",
        NumField::YearOfEra => "year of era",
        NumField::WeekYear(Weeks::Locale) => "week-based year (locale weeks)",
        NumField::WeekYear(Weeks::Iso) => "ISO week-based year",
        NumField::WeekYear(Weeks::FirstSunday) => "year of the Sunday weeks that begin on the first Sunday",
        NumField::Century => "century (year / 100)",
        NumField::Quarter => "quarter",
        NumField::Month => "month",
        NumField::WeekOfYear(Weeks::Locale) => "week of week-based year (locale weeks)",
        NumField::WeekOfYear(Weeks::Iso) => "ISO week number",
        NumField::WeekOfYear(Weeks::FirstSunday) => "week number, Sunday weeks, week 1 begins on the first Sunday",
        NumField::WeekOfYearSunday0 => "week of year, Sunday first, 00 before the first Sunday",
        NumField::WeekOfYearMonday0 => "week of year, Monday first, 00 before the first Monday",
        NumField::WeekOfYearIsoZero => "ISO week of the calendar year, 00 for days before week 1, never wraps to next year",
        NumField::WeekOfMonth => "week of month (locale weeks)",
        NumField::DayOfMonth => "day of month",
        NumField::DayOfYear => "day of year",
        NumField::DayOfWeekInMonth => "day-of-week occurrence in month (2nd Tuesday = 2)",
        NumField::LocalWeekday => "weekday number, 1 = locale's first day",
        NumField::LocalWeekday0 => "weekday number, 0 = locale's first day",
        NumField::IsoWeekday => "weekday number, 1 = Monday .. 7 = Sunday",
        NumField::Weekday0 => "weekday number, 0 = Sunday .. 6 = Saturday",
        NumField::Hour23 => "hour 0-23",
        NumField::Hour12 => "hour 1-12",
        NumField::Hour11 => "hour 0-11",
        NumField::Hour24 => "hour 1-24",
        NumField::Minute => "minute",
        NumField::Second => "second",
        NumField::MilliOfSecond => "milliseconds as a number (not a fraction)",
        NumField::NanoOfSecond => "nanoseconds as a number",
        NumField::MilliOfDay => "milliseconds of day",
        NumField::NanoOfDay => "nanoseconds of day",
        NumField::EpochSeconds => "seconds since 1970-01-01T00:00Z",
        NumField::EpochSecondsTrunc => "seconds since 1970-01-01T00:00Z, truncated toward zero",
        NumField::EpochSecondsWall => "seconds since 1970 of the local wall clock read as UTC (off by the UTC offset)",
        NumField::EpochMillis => "milliseconds since 1970-01-01T00:00Z",
        NumField::ModifiedJulianDay => "Modified Julian Day",
        NumField::JulianDay => "Julian Day Number",
        NumField::DayOfYear0 => "day of year counted from 0",
        NumField::DaysInMonth => "number of days in the month",
        NumField::LeapYear => "1 in a leap year, else 0",
        NumField::Dst => "1 in daylight-saving time, else 0",
        NumField::OffsetSeconds => "UTC offset in seconds",
        NumField::OffsetMinutes => "minutes of the UTC offset",
        NumField::Swatch => "Swatch Internet time (beats)",
        NumField::CenturyCount => "century as counted (2025 is in the 21st)",
        NumField::YearThousands => "year / 1000",
        NumField::YearMod1000 => "last three digits of the year",
        NumField::YearMod10 => "last digit of the year",
        NumField::IsoYearMod1000 => "last three digits of the ISO week-based year",
        NumField::IsoYearMod10 => "last digit of the ISO week-based year",
        NumField::Weekday1 => "weekday number, 1 = Sunday .. 7 = Saturday",
        NumField::WeekOfYearFromJan1 => "week of year in 7-day blocks from January 1",
        NumField::IsoDayOfYear => "day of the ISO week-based year",
        NumField::SecondOfDay => "seconds since midnight",
        NumField::FractionDigits(_) => "fraction of second as a number",
    }
}

/// Value of a numeric field.
pub(crate) fn num_value(f: NumField, m: &Moment, locale: Locale, precision: u8) -> i64 {
    let ms = |m: &Moment| (m.nanos / 1_000_000) as i64;
    let trunc_nanos = |n: u32| -> i64 {
        let p = 10u32.pow(9 - precision.min(9) as u32);
        (n / p * p) as i64
    };
    match f {
        NumField::Year => m.year,
        NumField::YearOfEra => {
            if m.year > 0 {
                m.year
            } else {
                1 - m.year
            }
        }
        NumField::WeekYear(w) => m.week_date(w.rule(locale)).0,
        NumField::Century => m.year.div_euclid(100),
        NumField::Quarter => (m.month as i64 - 1) / 3 + 1,
        NumField::Month => m.month as i64,
        NumField::WeekOfYear(w) => m.week_date(w.rule(locale)).1 as i64,
        NumField::WeekOfYearSunday0 => m.week_sunday0() as i64,
        NumField::WeekOfYearMonday0 => m.week_monday0() as i64,
        NumField::WeekOfYearIsoZero => {
            let (y, w) = m.week_date(crate::civil::WeekRule::ISO);
            if y < m.year {
                0
            } else if y > m.year {
                53
            } else {
                w as i64
            }
        }
        NumField::WeekOfMonth => m.week_of_month(locale.week_rule()) as i64,
        NumField::DayOfMonth => m.day as i64,
        NumField::DayOfYear => m.yday as i64,
        NumField::DayOfWeekInMonth => (m.day as i64 - 1) / 7 + 1,
        NumField::LocalWeekday => m.local_wday(locale.week_rule()) as i64,
        NumField::LocalWeekday0 => m.local_wday(locale.week_rule()) as i64 - 1,
        NumField::IsoWeekday => m.wday as i64,
        NumField::Weekday0 => (m.wday % 7) as i64,
        NumField::Hour23 => m.hour as i64,
        NumField::Hour12 => match m.hour % 12 {
            0 => 12,
            h => h as i64,
        },
        NumField::Hour11 => (m.hour % 12) as i64,
        NumField::Hour24 => {
            if m.hour == 0 {
                24
            } else {
                m.hour as i64
            }
        }
        NumField::Minute => m.minute as i64,
        NumField::Second => m.second as i64,
        NumField::MilliOfSecond => ms(m),
        NumField::NanoOfSecond => trunc_nanos(m.nanos),
        NumField::MilliOfDay => m.second_of_day() as i64 * 1000 + ms(m),
        NumField::NanoOfDay => m.second_of_day() as i64 * 1_000_000_000 + trunc_nanos(m.nanos),
        NumField::EpochSeconds => m.secs,
        NumField::EpochSecondsTrunc => {
            if m.secs < 0 && m.nanos >= 1_000_000 {
                m.secs + 1
            } else {
                m.secs
            }
        }
        NumField::EpochSecondsWall => crate::strftime::wall_epoch(m),
        NumField::EpochMillis => m.secs * 1000 + ms(m),
        NumField::ModifiedJulianDay => m.days + 40_587,
        NumField::JulianDay => m.days + 2_440_588,
        NumField::DayOfYear0 => m.yday as i64 - 1,
        NumField::DaysInMonth => crate::civil::days_in_month(m.year, m.month) as i64,
        NumField::LeapYear => crate::civil::is_leap(m.year) as i64,
        NumField::Dst => m.summer as i64,
        NumField::OffsetSeconds => m.offset as i64,
        NumField::OffsetMinutes => (m.offset.unsigned_abs() % 3600 / 60) as i64,
        NumField::CenturyCount => (m.year - 1).div_euclid(100) + 1,
        NumField::YearThousands => m.year / 1000,
        NumField::YearMod1000 => m.year % 1000,
        NumField::YearMod10 => m.year % 10,
        NumField::IsoYearMod1000 => m.week_date(crate::civil::WeekRule::ISO).0 % 1000,
        NumField::IsoYearMod10 => m.week_date(crate::civil::WeekRule::ISO).0 % 10,
        NumField::Weekday1 => (m.wday % 7) as i64 + 1,
        NumField::WeekOfYearFromJan1 => (m.yday as i64 - 1) / 7 + 1,
        NumField::IsoDayOfYear => (m.week_date(crate::civil::WeekRule::ISO).1 as i64 - 1) * 7 + m.wday as i64,
        NumField::SecondOfDay => m.second_of_day() as i64,
        NumField::FractionDigits(n) => (m.nanos / 10u32.pow(9 - n.min(9) as u32)) as i64,
        NumField::Swatch => {
            // PHP: ((sse % 86400) + 3600) * 10, C remainder, wrapped once.
            let mut r = (m.secs % 86_400 + 3_600) * 10;
            if r < 0 {
                r += 864_000;
            }
            (r / 864) % 1000
        }
    }
}

/// Format a number: `min` digits with `pad` (None: no padding), last two
/// digits only when `two_digits`, sign per `sign`.
pub(crate) fn fmt_num(v: i64, min: u8, pad: Option<Pad>, two_digits: bool, sign: Sign) -> String {
    let v = if two_digits { v.rem_euclid(100) } else { v };
    let digits = format!("{}", v.unsigned_abs());
    let mut out = String::new();
    let width = if two_digits { 2 } else { min as usize };
    if v < 0 {
        out.push('-');
    } else if sign == Sign::ExceedsPad && digits.len() > width {
        out.push('+');
    }
    if let Some(p) = pad {
        for _ in digits.len()..width {
            out.push(if p == Pad::Zero { '0' } else { ' ' });
        }
    }
    out.push_str(&digits);
    out
}

/// `+HH`, `+HHMM`, `+HHMMSS` as the tz database abbreviates numeric offsets.
pub fn offset_abbr(off: i32) -> String {
    let s = if off < 0 { '-' } else { '+' };
    let a = off.unsigned_abs();
    let (h, m, sec) = (a / 3600, a / 60 % 60, a % 60);
    if sec != 0 {
        format!("{s}{h:02}{m:02}{sec:02}")
    } else if m != 0 {
        format!("{s}{h:02}{m:02}")
    } else {
        format!("{s}{h:02}")
    }
}

pub(crate) fn fmt_offset(style: OffsetStyle, off: i32) -> String {
    let sign = if off < 0 { '-' } else { '+' };
    let a = off.unsigned_abs();
    let (h, m, s) = (a / 3600, a / 60 % 60, a % 60);
    match style {
        OffsetStyle::Iso { z_for_zero, colon, minutes, seconds } => {
            if off == 0 && z_for_zero {
                return String::from("Z");
            }
            let c = if colon { ":" } else { "" };
            let mut out = format!("{sign}{h:02}");
            if minutes == 1 || (minutes == 0 && (m != 0 || (seconds >= 1 && s != 0))) {
                out.push_str(&format!("{c}{m:02}"));
            }
            if seconds == 2 || (seconds == 1 && s != 0) {
                out.push_str(&format!("{c}{s:02}"));
            }
            out
        }
        OffsetStyle::Gmt { long, gmt_for_zero } => {
            if off == 0 && gmt_for_zero {
                return String::from("GMT");
            }
            if long {
                let mut out = format!("GMT{sign}{h:02}:{m:02}");
                if s != 0 {
                    out.push_str(&format!(":{s:02}"));
                }
                out
            } else {
                let mut out = format!("GMT{sign}{h}");
                if m != 0 || s != 0 {
                    out.push_str(&format!(":{m:02}"));
                }
                if s != 0 {
                    out.push_str(&format!(":{s:02}"));
                }
                out
            }
        }
        OffsetStyle::Hour => format!("{sign}{h}"),
        OffsetStyle::UtcZ => format!("{sign}{h:02}:{m:02}"),
        OffsetStyle::WholeHours { pad } => {
            let mut out = if pad { format!("{sign}{h:02}") } else { format!("{sign}{h}") };
            if a % 3600 != 0 {
                out.push_str(&format!(":{m:02}"));
            }
            out
        }
        OffsetStyle::Quarter { colon } => {
            // dayjs: -Math.round(getTimezoneOffset() / 15) * 15, where V8's
            // getTimezoneOffset() is in whole minutes truncated toward zero.
            let tzo = -(off / 60) as i64;
            let q = tzo as f64 / 15.0;
            let mut r = q as i64;
            if q - r as f64 >= 0.5 {
                r += 1;
            } else if r as f64 - q > 0.5 {
                r -= 1;
            }
            let mins = -r * 15;
            let sign = if mins < 0 { '-' } else { '+' };
            let a = mins.unsigned_abs();
            let c = if colon { ":" } else { "" };
            format!("{sign}{:02}{c}{:02}", a / 60, a % 60)
        }
        OffsetStyle::Minimal => {
            let mut out = format!("{sign}{h:02}");
            if m != 0 || s != 0 {
                out.push_str(&format!(":{m:02}"));
            }
            if s != 0 {
                out.push_str(&format!(":{s:02}"));
            }
            out
        }
    }
}

/// A day period after a library's rule picked it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Period {
    Am,
    Pm,
    Midnight,
    Noon,
    Morning,
    Afternoon,
    Evening,
    Night,
}

fn period(rule: PeriodRule, m: &Moment) -> Period {
    let h = m.hour;
    let ampm = if h >= 12 { Period::Pm } else { Period::Am };
    let icu_noon = |minute: bool, second: bool| h == 12 && (!minute || m.minute == 0) && (!second || m.second == 0);
    match rule {
        PeriodRule::DateFnsNoon => match h {
            12 => Period::Noon,
            0 => Period::Midnight,
            _ => ampm,
        },
        PeriodRule::IcuNoon { minute, second } => {
            if icu_noon(minute, second) {
                Period::Noon
            } else {
                ampm
            }
        }
        PeriodRule::Java => match (h, m.minute) {
            (0, 0) => Period::Midnight,
            (12, 0) => Period::Noon,
            (6..=11, _) => Period::Morning,
            (12..=17, _) => Period::Afternoon,
            (18..=20, _) => Period::Evening,
            _ => Period::Night,
        },
        PeriodRule::Icu { minute, second } => {
            if icu_noon(minute, second) {
                Period::Noon
            } else {
                match h {
                    0..=11 => Period::Morning,
                    12..=17 => Period::Afternoon,
                    18..=20 => Period::Evening,
                    _ => Period::Night,
                }
            }
        }
        PeriodRule::DateFns => match h {
            17.. => Period::Evening,
            12.. => Period::Afternoon,
            4.. => Period::Morning,
            _ => Period::Night,
        },
    }
}

fn ampm_text(pm: bool, width: Width, names: Names, locale: Locale) -> &'static str {
    match (width, names) {
        (Width::Narrow, _) => {
            if pm {
                "p"
            } else {
                "a"
            }
        }
        (Width::Wide, Names::DateFns) => {
            if pm {
                "p.m."
            } else {
                "a.m."
            }
        }
        (_, Names::Cldr) => crate::names::cldr_ampm(locale, pm),
        _ => {
            if pm {
                "PM"
            } else {
                "AM"
            }
        }
    }
}

fn text(field: TextField, width: Width, names: Names, locale: Locale, m: &Moment) -> &'static str {
    use crate::names::*;
    let mi = m.month as usize - 1;
    let wi = m.wday as usize - 1;
    match field {
        TextField::Era => match width {
            Width::Wide => "Anno Domini",
            Width::Narrow => "A",
            _ => "AD",
        },
        TextField::Month => match width {
            Width::Wide => MONTHS[mi],
            Width::Narrow => MONTHS_NARROW[mi],
            _ if names == Names::Cldr && locale == Locale::EnGb => MONTHS_ABBR_GB[mi],
            _ => MONTHS_ABBR[mi],
        },
        TextField::Weekday => match width {
            Width::Wide => DAYS[wi],
            Width::Narrow => DAYS_NARROW[wi],
            Width::Short => DAYS_SHORT[wi],
            Width::Abbreviated => DAYS_ABBR[wi],
        },
        TextField::Quarter => {
            let q = mi / 3;
            match width {
                Width::Wide => QUARTERS_WIDE[q],
                Width::Narrow => ["1", "2", "3", "4"][q],
                _ => QUARTERS_ABBR[q],
            }
        }
        TextField::AmPm => ampm_text(m.hour >= 12, width, names, locale),
        TextField::AmPmDotted => {
            if m.hour >= 12 {
                "P.M."
            } else {
                "A.M."
            }
        }
        TextField::EraDotted => "A.D.",
        TextField::RomanMonth => ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"][mi],
        TextField::DayPeriod(rule) => match period(rule, m) {
            Period::Am => ampm_text(false, width, names, locale),
            Period::Pm => ampm_text(true, width, names, locale),
            Period::Midnight => {
                if width == Width::Narrow {
                    "mi"
                } else {
                    "midnight"
                }
            }
            Period::Noon => {
                if width == Width::Narrow {
                    "n"
                } else {
                    "noon"
                }
            }
            Period::Morning => "in the morning",
            Period::Afternoon => "in the afternoon",
            Period::Evening => "in the evening",
            Period::Night => "at night",
        },
    }
}

/// Name of the zone in a library's table; `None` when the zone is not in
/// the built-in table.
pub(crate) fn zone_name(style: ZoneStyle, names: ZoneNames, locale: Locale, m: &Moment) -> Option<String> {
    use crate::zonenames::{NAMES, ZONES};
    let token: u8 = match (names, style) {
        (ZoneNames::Java, ZoneStyle::SpecificShort) => 0,
        (ZoneNames::Java, ZoneStyle::SpecificLong) => 1,
        (ZoneNames::Java, ZoneStyle::GenericShort) => 2,
        (ZoneNames::Java, ZoneStyle::GenericLong) => 3,
        (ZoneNames::Sdf, ZoneStyle::SpecificShort) => 4,
        (ZoneNames::Sdf, ZoneStyle::SpecificLong) => 5,
        (ZoneNames::Icu, ZoneStyle::SpecificShort) => 6,
        (ZoneNames::Icu, ZoneStyle::SpecificLong) => 7,
        (ZoneNames::Icu, ZoneStyle::GenericShort) => 8,
        (ZoneNames::Icu, ZoneStyle::GenericLong) => 9,
        (ZoneNames::Icu, ZoneStyle::ShortId) => 10,
        (ZoneNames::Icu, ZoneStyle::City) => 11,
        (ZoneNames::Icu, ZoneStyle::GenericLocation) => 12,
        _ => return None,
    };
    let zi = ZONES.iter().position(|z| z.0 == m.zone_id)?;
    let (_, std, other) = ZONES[zi];
    let season = if m.offset == other && other != std { 2u8 } else { 1u8 };
    let lbit = match locale {
        Locale::En => 1u8,
        Locale::EnUs => 2,
        Locale::EnGb => 4,
    };
    // ICU generic names take a partial-location form ("EET (Egypt)") while
    // the zone's offset differs from its metazone's reference zone at the
    // same wall time.
    for &(pz, pt, pl, rule, name) in crate::zonenames::PARTIAL {
        if pz as usize == zi && pt == token && pl & lbit != 0 {
            if let Ok(g) = crate::tz::Zone::posix("reference", rule) {
                let wall = m.secs + m.offset as i64;
                let guess = g.state_at(wall).offset;
                let mut off = g.state_at(wall - guess as i64).offset;
                if off != guess {
                    off = g.state_at(wall - off as i64).offset;
                }
                if off != m.offset {
                    return Some(String::from(name));
                }
            }
        }
    }
    let name = NAMES.iter().find(|e| e.0 as usize == zi && e.1 == token && e.2 & season != 0 && e.3 & lbit != 0)?.4;
    Some(match name {
        "\u{1}s" => fmt_offset(OffsetStyle::Gmt { long: false, gmt_for_zero: false }, m.offset),
        "\u{1}l" => fmt_offset(OffsetStyle::Gmt { long: true, gmt_for_zero: false }, m.offset),
        n => String::from(n),
    })
}

/// Fallback for zones outside the name table: what the libraries print for
/// a zone without CLDR names.
fn zone_fallback(style: ZoneStyle, names: ZoneNames, m: &Moment) -> String {
    match (style, names) {
        (ZoneStyle::ShortId, _) => String::from("unk"),
        (ZoneStyle::City, _) => String::from("Unknown Location"),
        (ZoneStyle::SpecificShort | ZoneStyle::GenericShort, ZoneNames::Icu) => fmt_offset(OffsetStyle::Gmt { long: false, gmt_for_zero: false }, m.offset),
        _ => fmt_offset(OffsetStyle::Gmt { long: true, gmt_for_zero: false }, m.offset),
    }
}

impl Spec {
    /// Render the token for `m`.
    pub fn render(&self, m: &Moment, locale: Locale) -> String {
        match self {
            Spec::Literal(s) => s.clone(),
            Spec::Num { field, min, pad, two_digits, sign } => fmt_num(num_value(*field, m, locale, 9), *min, *pad, *two_digits, *sign),
            Spec::Ordinal(f) => crate::names::ordinal(num_value(*f, m, locale, 9)),
            Spec::Text { field, width, case, names, .. } => {
                let t = text(*field, *width, *names, locale, m);
                match case {
                    Case::AsIs => String::from(t),
                    Case::Upper => t.to_ascii_uppercase(),
                    Case::Lower => t.to_ascii_lowercase(),
                }
            }
            Spec::Fraction { digits, precision } => {
                let mut s = format!("{:09}", m.nanos);
                s.truncate((*precision).min(9) as usize);
                while s.len() < *digits as usize {
                    s.push('0');
                }
                s.truncate(*digits as usize);
                s
            }
            Spec::Offset(OffsetStyle::UtcZ) if m.abbr == "UTC" => String::from("Z"),
            Spec::Offset(o) => fmt_offset(*o, m.offset),
            Spec::Zone(ZoneStyle::Abbreviation, _) => m.abbr.clone(),
            Spec::Zone(ZoneStyle::AbbreviationLower, _) => m.abbr.to_ascii_lowercase(),
            Spec::Zone(ZoneStyle::Id, _) => m.zone_id.clone(),
            Spec::Zone(style, names) => zone_name(*style, *names, locale, m).unwrap_or_else(|| zone_fallback(*style, *names, m)),
            Spec::OrdinalSuffix(f, case) => {
                let s = crate::names::ordinal_suffix(num_value(*f, m, locale, 9));
                if *case == Case::Upper { s.to_ascii_uppercase() } else { String::from(s) }
            }
            Spec::FractionTrimmed { digits, separator } => {
                let mut s = format!("{:09}", m.nanos);
                s.truncate((*digits).min(9) as usize);
                while s.ends_with('0') {
                    s.pop();
                }
                match (separator, s.is_empty()) {
                    (_, true) => s,
                    (Some(c), false) => format!("{c}{s}"),
                    (None, false) => s,
                }
            }
            Spec::Padded(inner, w) => {
                let mut s = inner.render(m, locale);
                for _ in s.chars().count()..*w as usize {
                    s.push(' ');
                }
                s
            }
            Spec::Utc(inner) => inner.render(&m.in_utc(), locale),
        }
    }

    /// The same meaning in a normal form, so that tokens of two dialects
    /// that always print the same text compare equal.
    pub fn canonical(&self) -> Spec {
        match self.clone() {
            Spec::Num { field, min, pad, two_digits, sign } => {
                // Years of era and proleptic years agree from year 1 on.
                let field = if field == NumField::YearOfEra { NumField::Year } else { field };
                let (mut min, mut pad, mut sign) = (min, pad, sign);
                if two_digits {
                    let pad = if pad.is_none() { None } else { Some(Pad::Zero) };
                    return Spec::Num { field, min: 2, pad, two_digits, sign: Sign::Normal };
                }
                if min <= 1 || pad.is_none() {
                    min = 1;
                    pad = Some(Pad::Zero);
                }
                // Only the week-based year reaches 5 digits (10000) in range.
                let max_digits = if matches!(field, NumField::WeekYear(_)) { 5 } else { 4 };
                if min as usize >= max_digits || !matches!(field, NumField::Year | NumField::YearOfEra | NumField::WeekYear(_)) {
                    sign = Sign::Normal;
                }
                Spec::Num { field, min, pad, two_digits, sign }
            }
            Spec::Fraction { digits, precision } => Spec::Fraction { digits, precision: precision.min(digits) },
            Spec::FractionTrimmed { digits, separator } => Spec::FractionTrimmed { digits: digits.min(9), separator },
            Spec::Padded(inner, w) => Spec::Padded(Box::new(inner.canonical()), w),
            Spec::Utc(inner) => Spec::Utc(Box::new(inner.canonical())),
            Spec::Text { field, width, standalone: _, case, names } => {
                // English stand-alone and format forms are identical.
                let width = match (field, width) {
                    (TextField::Era | TextField::Month | TextField::Quarter, Width::Short) => Width::Abbreviated,
                    (_, w) => w,
                };
                Spec::Text { field, width, standalone: false, case, names }
            }
            other => other,
        }
    }
}
