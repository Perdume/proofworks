//! English names: CLDR (as Java 21, SimpleDateFormat and ICU 78 ship them),
//! date-fns 4 `enUS`/`enGB`, and the C/POSIX locale.

use crate::Locale;

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const MONTHS_ABBR: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// CLDR `en_GB` abbreviates September as "Sept" (date-fns `enGB` does not).
pub const MONTHS_ABBR_GB: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec"];
pub const MONTHS_NARROW: [&str; 12] = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];

/// Indexed by ISO weekday - 1 (Monday first).
pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
pub const DAYS_ABBR: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const DAYS_SHORT: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
pub const DAYS_NARROW: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];

pub const QUARTERS_WIDE: [&str; 4] = ["1st quarter", "2nd quarter", "3rd quarter", "4th quarter"];
pub const QUARTERS_ABBR: [&str; 4] = ["Q1", "Q2", "Q3", "Q4"];

/// English ordinal as date-fns `enUS.localize.ordinalNumber`: `29th`.
pub fn ordinal(n: i64) -> alloc::string::String {
    alloc::format!("{n}{}", ordinal_suffix(n))
}

/// The suffix alone: `st`, `nd`, `rd` or `th` (11th to 13th).
pub fn ordinal_suffix(n: i64) -> &'static str {
    if (10..=20).contains(&n.rem_euclid(100)) {
        "th"
    } else {
        match n.rem_euclid(10) {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    }
}

/// CLDR AM/PM marker. `en_GB` uses lower case (since CLDR 38).
pub fn cldr_ampm(locale: Locale, pm: bool) -> &'static str {
    match (locale, pm) {
        (Locale::EnGb, false) => "am",
        (Locale::EnGb, true) => "pm",
        (_, false) => "AM",
        (_, true) => "PM",
    }
}
