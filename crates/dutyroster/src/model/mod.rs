//! The page's settings for a month of shifts, and the bridge to the `rostermodel` engine.
//!
//! A roster gives every person one code per day: one of the working shifts or off. Rules
//! are hard (must hold) or soft (each violation costs its weight). [`engine`] turns the
//! settings into `rostermodel` rules; [`encode`] / [`decode`] go through the engine's WCNF,
//! and [`check`] is the engine's checker, which reads a roster directly (no encoding), so
//! it confirms a solver's answer and re-checks a roster a person edited by hand.

mod check;
mod encode;
pub mod engine;
mod parse;

pub use check::{Check, Violation, check, explain};
pub use encode::{Decoder, EncodeOptions, decode, encode, encode_with};
pub use parse::{ParseError, model_from_json, model_to_json, roster_from_json, roster_to_json};

/// A working shift (D, E, N or user-defined).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    /// Short code shown in the roster, unique (`D`).
    pub code: String,
    /// Name for people (`낮`).
    pub name: String,
    /// Counts as a night shift for the night rules.
    pub night: bool,
}

/// One person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// Display name (only ever shown on this computer).
    pub name: String,
    /// Index into [`Model::grades`]; higher is more senior.
    pub grade: usize,
    /// Shifts (indices into [`Model::shifts`]) this person cannot work.
    pub cannot: Vec<usize>,
    /// Codes of the last days of the previous month, oldest first (shift index, or
    /// [`Model::off`] for off).
    pub prev: Vec<usize>,
    /// Override of the monthly off-day range.
    pub off_min: Option<usize>,
    /// Override of the monthly off-day range.
    pub off_max: Option<usize>,
    /// Override of the monthly night-shift maximum.
    pub night_max: Option<usize>,
}

/// Headcount wanted for one shift on one day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cover {
    /// At least this many.
    pub min: usize,
    /// At most this many (`None`: no upper limit).
    pub max: Option<usize>,
}

/// "At least `min` people of grade `grade` or above on `shift`, every day."
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillReq {
    /// Shift index.
    pub shift: usize,
    /// Minimum grade.
    pub grade: usize,
    /// Minimum headcount at that grade or above.
    pub min: usize,
}

/// A person's wish (or must) for one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// Person index.
    pub who: usize,
    /// Day index (0-based).
    pub day: usize,
    /// Wanted code (shift index or [`Model::off`]).
    pub code: usize,
    /// Must hold (otherwise "if possible", costing the request weight).
    pub hard: bool,
}

/// A cell fixed by hand before solving again. Always hard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Person index.
    pub who: usize,
    /// Day index (0-based).
    pub day: usize,
    /// Fixed code.
    pub code: usize,
}

/// On/off, hard/soft and weight of one rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The rule applies.
    pub on: bool,
    /// Must hold; otherwise every violation costs `weight`.
    pub hard: bool,
    /// Cost of one violation (one missing person, one bad sequence, one day over a limit).
    pub weight: u64,
}

impl Rule {
    /// A soft rule.
    pub const fn soft(weight: u64) -> Rule {
        Rule { on: true, hard: false, weight }
    }
    /// A hard rule (weight used only when hard rules are relaxed to explain a conflict).
    pub const fn hard(weight: u64) -> Rule {
        Rule { on: true, hard: true, weight }
    }
    /// A rule that does not apply.
    pub const fn off() -> Rule {
        Rule { on: false, hard: false, weight: 0 }
    }
}

/// Every rule with its numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Missing people below [`Cover::min`].
    pub cover_min: Rule,
    /// Extra people above [`Cover::max`].
    pub cover_max: Rule,
    /// Missing senior people ([`Model::skill`]).
    pub skill: Rule,
    /// Forbidden sequences of codes, e.g. N then D.
    pub forbid: Rule,
    /// The sequences (codes; [`Model::off`] for off).
    pub patterns: Vec<Vec<usize>>,
    /// At most `night_row_max` nights in a row.
    pub night_row: Rule,
    pub night_row_max: usize,
    /// After a run of nights, `off_after_night_days` days off.
    pub off_after_night: Rule,
    pub off_after_night_days: usize,
    /// At most `work_row_max` working days in a row.
    pub work_row: Rule,
    pub work_row_max: usize,
    /// Off days in the month between `off_min` and `off_max`.
    pub off_count: Rule,
    pub off_min: usize,
    pub off_max: usize,
    /// At most `night_max` night shifts in the month.
    pub night_count: Rule,
    pub night_max: usize,
    /// Weight of an "if possible" request (hard requests are always hard).
    pub requests: Rule,
    /// Night shifts spread evenly over the people who can work nights.
    pub fair_nights: Rule,
    /// Weekend working days spread evenly.
    pub fair_weekends: Rule,
    /// Public-holiday working days spread evenly.
    pub fair_holidays: Rule,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            cover_min: Rule::soft(100),
            cover_max: Rule::soft(20),
            skill: Rule::soft(60),
            forbid: Rule::hard(50),
            patterns: Vec::new(),
            night_row: Rule::hard(50),
            night_row_max: 3,
            off_after_night: Rule::soft(30),
            off_after_night_days: 2,
            work_row: Rule::hard(40),
            work_row_max: 5,
            off_count: Rule::soft(20),
            off_min: 8,
            off_max: 11,
            night_count: Rule::soft(20),
            night_max: 8,
            requests: Rule::soft(10),
            fair_nights: Rule::soft(3),
            fair_weekends: Rule::soft(2),
            fair_holidays: Rule::soft(2),
        }
    }
}

/// A month (or any run of days) to staff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// First day as (year, month, day).
    pub start: (i32, u32, u32),
    /// Number of days.
    pub days: usize,
    /// Public holidays (day indices).
    pub holidays: Vec<usize>,
    /// Working shifts. Off is code `shifts.len()` ([`Model::off`]).
    pub shifts: Vec<Shift>,
    /// Code and name of the off day.
    pub off_code: String,
    pub off_name: String,
    /// Grade names, lowest first.
    pub grades: Vec<String>,
    /// People.
    pub people: Vec<Person>,
    /// `cover[day][shift]`.
    pub cover: Vec<Vec<Cover>>,
    /// Senior-staff minimums.
    pub skill: Vec<SkillReq>,
    /// Wishes and musts.
    pub requests: Vec<Request>,
    /// Cells fixed by hand.
    pub pins: Vec<Pin>,
    /// Rules.
    pub rules: Rules,
}

/// A roster: `cells[person][day]` is a code (shift index, or [`Model::off`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roster {
    pub cells: Vec<Vec<usize>>,
}

impl Model {
    /// The code of an off day.
    pub fn off(&self) -> usize {
        self.shifts.len()
    }

    /// Number of codes (shifts and off).
    pub fn codes(&self) -> usize {
        self.shifts.len() + 1
    }

    /// The code's short name.
    pub fn code_name(&self, c: usize) -> &str {
        if c == self.off() { &self.off_code } else { &self.shifts[c].code }
    }

    /// Whether code `c` is a night shift.
    pub fn is_night(&self, c: usize) -> bool {
        c < self.shifts.len() && self.shifts[c].night
    }

    /// Day of the week of day `d`: 0 = Monday .. 6 = Sunday.
    pub fn weekday(&self, d: usize) -> usize {
        let (y, m, dd) = self.start;
        let n = days_from_civil(y, m, dd) + d as i64;
        // 1970-01-01 was a Thursday (3).
        (n + 3).rem_euclid(7) as usize
    }

    /// Saturday or Sunday.
    pub fn is_weekend(&self, d: usize) -> bool {
        self.weekday(d) >= 5
    }

    /// A public holiday.
    pub fn is_holiday(&self, d: usize) -> bool {
        self.holidays.contains(&d)
    }

    /// The calendar date of day `d` as (year, month, day).
    pub fn date(&self, d: usize) -> (i32, u32, u32) {
        let (y, m, dd) = self.start;
        civil_from_days(days_from_civil(y, m, dd) + d as i64)
    }

    /// Off-day range for person `p`.
    pub fn off_range(&self, p: usize) -> (usize, usize) {
        let pe = &self.people[p];
        (pe.off_min.unwrap_or(self.rules.off_min), pe.off_max.unwrap_or(self.rules.off_max))
    }

    /// Night maximum for person `p`.
    pub fn night_limit(&self, p: usize) -> usize {
        self.people[p].night_max.unwrap_or(self.rules.night_max)
    }

    /// Whether person `p` can work at least one night shift.
    pub fn can_nights(&self, p: usize) -> bool {
        (0..self.shifts.len()).any(|s| self.shifts[s].night && !self.people[p].cannot.contains(&s))
    }

    /// The even-share band `(floor, ceil)` of a total over `people` people.
    pub fn band(total: usize, people: usize) -> (usize, usize) {
        if people == 0 {
            return (0, 0);
        }
        (total / people, total.div_ceil(people))
    }

    /// Fairness bands for (nights, weekends, holidays): the even share of the headcount
    /// minimums, never more than the days it is counted over.
    pub fn fair_bands(&self) -> [(usize, usize); 3] {
        let mut need = [0usize; 3];
        for d in 0..self.days {
            for s in 0..self.shifts.len() {
                let m = self.cover[d][s].min;
                if self.shifts[s].night {
                    need[0] += m;
                }
                if self.is_weekend(d) {
                    need[1] += m;
                }
                if self.is_holiday(d) {
                    need[2] += m;
                }
            }
        }
        let night_people = (0..self.people.len()).filter(|&p| self.can_nights(p)).count();
        let n = self.people.len();
        let weekend = (0..self.days).filter(|&d| self.is_weekend(d)).count();
        let holiday = (0..self.days).filter(|&d| self.is_holiday(d)).count();
        let cap = |(lo, hi): (usize, usize), most: usize| (lo.min(most), hi.min(most));
        [
            cap(Model::band(need[0], night_people), self.days),
            cap(Model::band(need[1], n), weekend),
            cap(Model::band(need[2], n), holiday),
        ]
    }
}

/// Days since 1970-01-01 (proleptic Gregorian), H. Hinnant's algorithm.
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + i64::from(m <= 2)) as i32, m, d)
}

/// Days in a month.
pub fn month_days(y: i32, m: u32) -> usize {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as usize
}
