//! The roster model: shifts, people and rules, read from and written to JSON.
//!
//! Days are numbered from 1 in JSON, in violations and in messages ("5일"); inside the crate a
//! day index starts at 0. A rule without a `weight` is hard; with a weight it is soft and
//! each unit of violation costs that weight (one missing nurse, one forbidden sequence, one
//! day over a limit). Weight 0 switches a rule off.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::json::{self, Value};

/// A set of shifts as a bit mask over [`Model::shifts`] (bit `s` = shift `s`).
pub type Mask = u64;

/// Most shifts a model may define (one bit each in a [`Mask`]).
pub const MAX_SHIFTS: usize = 64;
/// Most days in a model.
pub const MAX_DAYS: u32 = 400;
/// Most people in a model.
pub const MAX_PEOPLE: usize = 5000;
/// Most cells (people x days x shifts) a model may have; keeps the encoding in memory.
pub const MAX_CELLS: usize = 2_000_000;
/// Most days of history (the previous period's last days) per person.
pub const MAX_HISTORY: usize = 62;
/// Largest weight of a soft rule.
pub const MAX_WEIGHT: u64 = 1_000_000_000_000;
/// Longest forbidden pattern.
pub const MAX_PATTERN: usize = 31;
/// Most rules in a model.
pub const MAX_RULES: usize = 100_000;
/// Most literals an encoding may have (about 200 MB of clauses); a bigger model is refused.
pub const MAX_LITS: usize = 50_000_000;

/// A kind of shift ("D", "E", "N", "OFF", ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    /// Short code, unique in the model, used in JSON and messages.
    pub id: String,
    /// Display name (defaults to the id).
    pub name: String,
    /// A working shift (`false` for days off, leave and the like).
    pub work: bool,
}

/// A person on the roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// Name, unique in the model.
    pub name: String,
    /// Grades or skills ("경력", "책임", ...), matched by rules' `grade`.
    pub grades: Vec<String>,
    /// Shifts this person never works (hard).
    pub cannot: Mask,
    /// The previous period's last days, oldest first (shift indices). Rules about sequences
    /// (forbidden patterns, runs, rest after a block) look back into these days.
    pub history: Vec<u8>,
}

/// Which days a rule looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Days {
    /// Every day.
    All,
    /// Monday to Friday, not holidays.
    Weekdays,
    /// Saturday and Sunday.
    Weekend,
    /// The model's holidays.
    Holidays,
    /// Saturday, Sunday and holidays.
    WeekendOrHoliday,
    /// These days (numbered from 1, sorted, no repeats).
    List(Vec<u32>),
}

/// What a rule asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// On each selected day, between `min` and `max` people (of the rule's grade, if any)
    /// work one of `shifts`. Cost per missing or extra person.
    Cover { shifts: Mask, min: u32, max: Option<u32>, days: Days },
    /// No person works the sequence `pattern` on consecutive days (each element a set of
    /// allowed shifts). Cost per occurrence.
    Forbid { pattern: Vec<Mask> },
    /// At most `max` consecutive days in `shifts`. Cost per day past the limit (a run of
    /// `max + 3` days costs 3).
    MaxRun { shifts: Mask, max: u32 },
    /// After a block of `shifts` ends, the next `rest_days` days are in `rest`. Cost per day
    /// of the rest period that is not rest.
    RestAfter { shifts: Mask, rest: Mask, rest_days: u32 },
    /// Each person has between `min` and `max` selected days in `shifts`. Cost per day short
    /// or over.
    Count { shifts: Mask, min: u32, max: Option<u32>, days: Days },
    /// Person `who` works (`want`) or does not work (`!want`) one of `shifts` on `day`
    /// (numbered from 1). Cost 1 if not met. A hard request pins a cell.
    Request { who: usize, day: u32, shifts: Mask, want: bool },
    /// Across the rule's people, the most and fewest selected days in `shifts` differ as
    /// little as possible. Cost per unit of the difference (max - min).
    Fair { shifts: Mask, days: Days },
}

/// A rule with its strength and the people it applies to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// What the rule asks for.
    pub kind: Kind,
    /// `None`: hard (must hold). `Some(w)`: soft, each unit of violation costs `w`;
    /// `Some(0)` switches the rule off.
    pub weight: Option<u64>,
    /// The user's own name for the rule, shown in messages.
    pub label: Option<String>,
    /// Only these people (indices, sorted, no repeats); `None` = everyone.
    pub people: Option<Vec<usize>>,
    /// Only people with this grade; `None` = any grade. For `cover`, the people counted.
    pub grade: Option<String>,
}

/// A roster problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// Number of days (the period).
    pub days: u32,
    /// Weekday of day 1: 0 = Monday ... 6 = Sunday.
    pub first_weekday: u8,
    /// Holidays (numbered from 1, sorted, no repeats).
    pub holidays: Vec<u32>,
    /// Kinds of shift; every person has exactly one per day.
    pub shifts: Vec<Shift>,
    /// People.
    pub people: Vec<Person>,
    /// Rules.
    pub rules: Vec<Rule>,
}

/// Why a model (or a roster) cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    /// Where in the JSON: `rules[3].shift`, `people[0].history`, ...
    pub path: String,
    /// What is wrong, in Korean for the end user.
    pub msg: String,
}

impl core::fmt::Display for ModelError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.path.is_empty() { write!(f, "{}", self.msg) } else { write!(f, "{}: {}", self.path, self.msg) }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ModelError {}

pub(crate) fn err(path: impl Into<String>, msg: impl Into<String>) -> ModelError {
    ModelError { path: path.into(), msg: msg.into() }
}

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

impl Model {
    /// Mask of every shift.
    pub fn all_mask(&self) -> Mask {
        if self.shifts.len() >= 64 { u64::MAX } else { (1u64 << self.shifts.len()) - 1 }
    }

    /// Mask of the working shifts.
    pub fn work_mask(&self) -> Mask {
        let mut m = 0;
        for (i, s) in self.shifts.iter().enumerate() {
            if s.work {
                m |= 1 << i;
            }
        }
        m
    }

    /// Mask of the shifts that are not work (days off, leave).
    pub fn off_mask(&self) -> Mask {
        self.all_mask() & !self.work_mask()
    }

    /// Weekday of day index `d` (from 0): 0 = Monday ... 6 = Sunday.
    pub fn weekday(&self, d: u32) -> u8 {
        ((self.first_weekday as u32 + d) % 7) as u8
    }

    /// Day index `d` (from 0) is a Saturday or Sunday.
    pub fn is_weekend(&self, d: u32) -> bool {
        self.weekday(d) >= 5
    }

    /// Day index `d` (from 0) is a holiday.
    pub fn is_holiday(&self, d: u32) -> bool {
        self.holidays.binary_search(&(d + 1)).is_ok()
    }

    /// Day index `d` (from 0) is selected by `days`.
    pub fn selects(&self, days: &Days, d: u32) -> bool {
        match days {
            Days::All => true,
            Days::Weekdays => !self.is_weekend(d) && !self.is_holiday(d),
            Days::Weekend => self.is_weekend(d),
            Days::Holidays => self.is_holiday(d),
            Days::WeekendOrHoliday => self.is_weekend(d) || self.is_holiday(d),
            Days::List(l) => l.binary_search(&(d + 1)).is_ok(),
        }
    }

    /// The rule applies to (or, for `cover`, counts) person `p`.
    pub fn applies(&self, rule: &Rule, p: usize) -> bool {
        if let Some(list) = &rule.people {
            if list.binary_search(&p).is_err() {
                return false;
            }
        }
        if let Some(g) = &rule.grade {
            if !self.people[p].grades.iter().any(|x| x == g) {
                return false;
            }
        }
        true
    }

    /// A shift set for messages: "N", "D/E", or "근무" / "휴무" for all working / all
    /// non-working shifts when there are several.
    pub fn set_name(&self, m: Mask) -> String {
        let n = m.count_ones();
        if n > 1 && m == self.work_mask() {
            return String::from("근무");
        }
        if n > 1 && m == self.off_mask() {
            return String::from("휴무");
        }
        if m == self.all_mask() && n > 1 {
            return String::from("모든 근무");
        }
        let mut out = String::new();
        for (i, s) in self.shifts.iter().enumerate() {
            if m >> i & 1 == 1 {
                if !out.is_empty() {
                    out.push('/');
                }
                out.push_str(&s.id);
            }
        }
        out
    }

    /// Check sizes, ranges and references. [`Model::from_json`] already does this; call it
    /// for a model built in code.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.days == 0 || self.days > MAX_DAYS {
            return Err(err("days", format!("기간은 1~{MAX_DAYS}일이어야 합니다")));
        }
        if self.first_weekday > 6 {
            return Err(err("first_weekday", "요일은 mon~sun 중 하나여야 합니다"));
        }
        if self.shifts.is_empty() || self.shifts.len() > MAX_SHIFTS {
            return Err(err("shifts", format!("근무 종류는 1~{MAX_SHIFTS}개여야 합니다")));
        }
        for (i, s) in self.shifts.iter().enumerate() {
            if s.id.is_empty() {
                return Err(err(format!("shifts[{i}].id"), "근무 기호가 비어 있습니다"));
            }
            if self.shifts[..i].iter().any(|t| t.id == s.id) {
                return Err(err(format!("shifts[{i}].id"), format!("근무 기호 '{}'가 두 번 나옵니다", s.id)));
            }
        }
        if self.people.len() > MAX_PEOPLE {
            return Err(err("people", format!("사람은 {MAX_PEOPLE}명까지입니다")));
        }
        let cells = self.people.len().saturating_mul(self.days as usize).saturating_mul(self.shifts.len());
        if cells > MAX_CELLS {
            return Err(err("", format!("사람 x 날짜 x 근무 종류가 {MAX_CELLS}칸을 넘습니다")));
        }
        let all = self.all_mask();
        for (i, p) in self.people.iter().enumerate() {
            if p.name.is_empty() {
                return Err(err(format!("people[{i}].name"), "이름이 비어 있습니다"));
            }
            if self.people[..i].iter().any(|q| q.name == p.name) {
                return Err(err(format!("people[{i}].name"), format!("이름 '{}'이 두 번 나옵니다", p.name)));
            }
            if p.cannot & !all != 0 {
                return Err(err(format!("people[{i}].cannot"), "없는 근무입니다"));
            }
            if p.history.len() > MAX_HISTORY {
                return Err(err(format!("people[{i}].history"), format!("지난 근무는 {MAX_HISTORY}일까지입니다")));
            }
            if p.history.iter().any(|&h| h as usize >= self.shifts.len()) {
                return Err(err(format!("people[{i}].history"), "없는 근무입니다"));
            }
        }
        if !strictly_increasing(&self.holidays) || self.holidays.iter().any(|&d| d == 0 || d > self.days) {
            return Err(err("holidays", "공휴일은 1~기간 안의 날짜를 한 번씩 적어야 합니다"));
        }
        if self.rules.len() > MAX_RULES {
            return Err(err("rules", format!("규칙은 {MAX_RULES}개까지입니다")));
        }
        for (i, r) in self.rules.iter().enumerate() {
            self.validate_rule(i, r)?;
        }
        Ok(())
    }

    fn validate_rule(&self, i: usize, r: &Rule) -> Result<(), ModelError> {
        let at = |f: &str| format!("rules[{i}].{f}");
        let all = self.all_mask();
        let set_ok = |m: Mask, f: &str| -> Result<(), ModelError> {
            if m == 0 {
                return Err(err(at(f), "근무를 하나 이상 골라야 합니다"));
            }
            if m & !all != 0 {
                return Err(err(at(f), "없는 근무입니다"));
            }
            Ok(())
        };
        let days_ok = |d: &Days| -> Result<(), ModelError> {
            if let Days::List(l) = d {
                if !strictly_increasing(l) || l.iter().any(|&x| x == 0 || x > self.days) {
                    return Err(err(at("days"), "날짜는 1~기간 안에서 한 번씩 적어야 합니다"));
                }
            }
            Ok(())
        };
        if let Some(w) = r.weight {
            if w > MAX_WEIGHT {
                return Err(err(at("weight"), format!("가중치는 {MAX_WEIGHT} 이하여야 합니다")));
            }
        }
        if let Some(list) = &r.people {
            if !strictly_increasing(list) || list.iter().any(|&p| p >= self.people.len()) {
                return Err(err(at("people"), "없는 사람이거나 두 번 나옵니다"));
            }
        }
        if r.grade.as_deref() == Some("") {
            return Err(err(at("grade"), "등급이 비어 있습니다"));
        }
        let bounds = |min: u32, max: Option<u32>, limit: u32| -> Result<(), ModelError> {
            if min > limit || max.is_some_and(|x| x > limit) {
                return Err(err(at("min"), format!("최소·최대는 {limit} 이하여야 합니다")));
            }
            if let Some(mx) = max {
                if min > mx {
                    return Err(err(at("min"), "최소가 최대보다 큽니다"));
                }
            }
            Ok(())
        };
        match &r.kind {
            Kind::Cover { shifts, min, max, days } => {
                set_ok(*shifts, "shift")?;
                bounds(*min, *max, MAX_PEOPLE as u32)?;
                days_ok(days)?;
            }
            Kind::Forbid { pattern } => {
                if pattern.is_empty() || pattern.len() > MAX_PATTERN {
                    return Err(err(at("pattern"), format!("순서는 1~{MAX_PATTERN}일이어야 합니다")));
                }
                for &m in pattern {
                    set_ok(m, "pattern")?;
                }
            }
            Kind::MaxRun { shifts, max } => {
                set_ok(*shifts, "shift")?;
                if *max > self.days + MAX_HISTORY as u32 {
                    return Err(err(at("max"), "연속 최대가 기간보다 깁니다"));
                }
            }
            Kind::RestAfter { shifts, rest, rest_days } => {
                set_ok(*shifts, "shift")?;
                set_ok(*rest, "rest")?;
                if *rest_days == 0 || *rest_days > MAX_HISTORY as u32 {
                    return Err(err(at("rest_days"), format!("쉬는 날은 1~{MAX_HISTORY}일이어야 합니다")));
                }
            }
            Kind::Count { shifts, min, max, days } => {
                set_ok(*shifts, "shift")?;
                bounds(*min, *max, MAX_DAYS)?;
                days_ok(days)?;
            }
            Kind::Request { who, day, shifts, .. } => {
                set_ok(*shifts, "shift")?;
                if *who >= self.people.len() {
                    return Err(err(at("who"), "없는 사람입니다"));
                }
                if *day == 0 || *day > self.days {
                    return Err(err(at("day"), "기간 밖의 날짜입니다"));
                }
            }
            Kind::Fair { shifts, days } => {
                set_ok(*shifts, "shift")?;
                days_ok(days)?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ JSON in

    /// Read a model from JSON (see the crate README for the format) and validate it.
    pub fn from_json(text: &str) -> Result<Model, ModelError> {
        let v = json::parse(text).map_err(|e| err("", format!("JSON 오류 ({}번째 바이트): {}", e.pos, e.msg)))?;
        Model::from_value(&v)
    }

    /// Read a model from a parsed JSON value and validate it.
    pub fn from_value(v: &Value) -> Result<Model, ModelError> {
        let Value::Obj(_) = v else { return Err(err("", "모델은 JSON 객체여야 합니다")) };
        let days = req_u32(v, "days", "days")?;
        let first_weekday = match v.get("first_weekday") {
            None | Some(Value::Null) => 0,
            Some(Value::Str(s)) => match WEEKDAYS.iter().position(|w| w.eq_ignore_ascii_case(s)) {
                Some(i) => i as u8,
                None => return Err(err("first_weekday", "mon, tue, wed, thu, fri, sat, sun 중 하나여야 합니다")),
            },
            Some(_) => return Err(err("first_weekday", "mon, tue, wed, thu, fri, sat, sun 중 하나여야 합니다")),
        };
        let holidays = match v.get("holidays") {
            None | Some(Value::Null) => Vec::new(),
            Some(x) => sorted_days(x, "holidays")?,
        };
        let mut shifts = Vec::new();
        for (i, s) in arr(v, "shifts", "shifts")?.iter().enumerate() {
            let p = format!("shifts[{i}]");
            let (id, name, work) = match s {
                Value::Str(id) => (id.clone(), id.clone(), true),
                Value::Obj(_) => {
                    let id = req_str(s, "id", &format!("{p}.id"))?;
                    let name = opt_str(s, "name", &format!("{p}.name"))?.unwrap_or_else(|| id.clone());
                    let work = opt_bool(s, "work", &format!("{p}.work"))?.unwrap_or(true);
                    (id, name, work)
                }
                _ => return Err(err(p, "근무는 문자열 또는 객체여야 합니다")),
            };
            shifts.push(Shift { id, name, work });
            if shifts.len() > MAX_SHIFTS {
                return Err(err("shifts", format!("근무 종류는 {MAX_SHIFTS}개까지입니다")));
            }
        }
        let mut m = Model { days, first_weekday, holidays, shifts, people: Vec::new(), rules: Vec::new() };
        // Shift ids must be unique before sets can be resolved.
        for (i, s) in m.shifts.iter().enumerate() {
            if m.shifts[..i].iter().any(|t| t.id == s.id) {
                return Err(err(format!("shifts[{i}].id"), format!("근무 기호 '{}'가 두 번 나옵니다", s.id)));
            }
        }
        let people = match v.get("people") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Arr(a)) => &a[..],
            Some(_) => return Err(err("people", "배열이어야 합니다")),
        };
        if people.len() > MAX_PEOPLE {
            return Err(err("people", format!("사람은 {MAX_PEOPLE}명까지입니다")));
        }
        for (i, pv) in people.iter().enumerate() {
            let p = format!("people[{i}]");
            let person = match pv {
                Value::Str(name) => Person { name: name.clone(), grades: Vec::new(), cannot: 0, history: Vec::new() },
                Value::Obj(_) => {
                    let name = req_str(pv, "name", &format!("{p}.name"))?;
                    let grades = match pv.get("grades") {
                        None | Some(Value::Null) => Vec::new(),
                        Some(Value::Str(g)) => alloc::vec![g.clone()],
                        Some(Value::Arr(a)) => {
                            let mut g = Vec::new();
                            for x in a {
                                match x {
                                    Value::Str(s) => g.push(s.clone()),
                                    _ => return Err(err(format!("{p}.grades"), "등급은 문자열이어야 합니다")),
                                }
                            }
                            g
                        }
                        Some(_) => return Err(err(format!("{p}.grades"), "등급은 문자열 배열이어야 합니다")),
                    };
                    let cannot = match pv.get("cannot") {
                        None | Some(Value::Null) => 0,
                        Some(x) => m.parse_set(x, &format!("{p}.cannot"), true)?,
                    };
                    let mut history = Vec::new();
                    match pv.get("history") {
                        None | Some(Value::Null) => {}
                        Some(Value::Arr(a)) => {
                            if a.len() > MAX_HISTORY {
                                return Err(err(
                                    format!("{p}.history"),
                                    format!("지난 근무는 {MAX_HISTORY}일까지입니다"),
                                ));
                            }
                            for x in a {
                                match x {
                                    Value::Str(id) => match m.shift_index(id) {
                                        Some(s) => history.push(s as u8),
                                        None => {
                                            return Err(err(format!("{p}.history"), format!("알 수 없는 근무 '{id}'")));
                                        }
                                    },
                                    _ => return Err(err(format!("{p}.history"), "근무 기호 배열이어야 합니다")),
                                }
                            }
                        }
                        Some(_) => return Err(err(format!("{p}.history"), "근무 기호 배열이어야 합니다")),
                    }
                    Person { name, grades, cannot, history }
                }
                _ => return Err(err(p, "사람은 문자열 또는 객체여야 합니다")),
            };
            m.people.push(person);
        }
        let rules = match v.get("rules") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Arr(a)) => &a[..],
            Some(_) => return Err(err("rules", "배열이어야 합니다")),
        };
        if rules.len() > MAX_RULES {
            return Err(err("rules", format!("규칙은 {MAX_RULES}개까지입니다")));
        }
        for (i, rv) in rules.iter().enumerate() {
            let r = m.parse_rule(rv, i)?;
            m.rules.push(r);
        }
        m.validate()?;
        Ok(m)
    }

    /// Index of the shift with this id.
    pub fn shift_index(&self, id: &str) -> Option<usize> {
        self.shifts.iter().position(|s| s.id == id)
    }

    /// Index of the person with this name.
    pub fn person_index(&self, name: &str) -> Option<usize> {
        self.people.iter().position(|p| p.name == name)
    }

    /// A shift set: an id, `"work"`, `"off"` or `"all"` (when no shift has that id), or an
    /// array of those.
    fn parse_set(&self, v: &Value, path: &str, allow_empty: bool) -> Result<Mask, ModelError> {
        let one = |id: &str| -> Result<Mask, ModelError> {
            if let Some(i) = self.shift_index(id) {
                return Ok(1 << i);
            }
            match id {
                "work" => Ok(self.work_mask()),
                "off" => Ok(self.off_mask()),
                "all" => Ok(self.all_mask()),
                _ => Err(err(path, format!("알 수 없는 근무 '{id}'"))),
            }
        };
        let m = match v {
            Value::Str(id) => one(id)?,
            Value::Arr(a) => {
                let mut m = 0;
                for x in a {
                    match x {
                        Value::Str(id) => m |= one(id)?,
                        _ => return Err(err(path, "근무 기호 또는 그 배열이어야 합니다")),
                    }
                }
                m
            }
            _ => return Err(err(path, "근무 기호 또는 그 배열이어야 합니다")),
        };
        if m == 0 && !allow_empty {
            return Err(err(path, "근무를 하나 이상 골라야 합니다"));
        }
        Ok(m)
    }

    fn parse_days(&self, v: Option<&Value>, path: &str) -> Result<Days, ModelError> {
        Ok(match v {
            None | Some(Value::Null) => Days::All,
            Some(Value::Str(s)) => match s.as_str() {
                "all" => Days::All,
                "weekdays" => Days::Weekdays,
                "weekend" => Days::Weekend,
                "holidays" => Days::Holidays,
                "weekend_or_holiday" => Days::WeekendOrHoliday,
                _ => {
                    return Err(err(
                        path,
                        "all, weekdays, weekend, holidays, weekend_or_holiday 또는 날짜 배열이어야 합니다",
                    ));
                }
            },
            Some(x @ Value::Arr(_)) => Days::List(sorted_days(x, path)?),
            Some(_) => {
                return Err(err(
                    path,
                    "all, weekdays, weekend, holidays, weekend_or_holiday 또는 날짜 배열이어야 합니다",
                ));
            }
        })
    }

    fn parse_rule(&self, v: &Value, i: usize) -> Result<Rule, ModelError> {
        let at = |f: &str| format!("rules[{i}].{f}");
        if !matches!(v, Value::Obj(_)) {
            return Err(err(format!("rules[{i}]"), "규칙은 객체여야 합니다"));
        }
        let ty = req_str(v, "type", &at("type"))?;
        let weight = match v.get("weight") {
            None | Some(Value::Null) => None,
            Some(Value::Int(w)) if *w >= 0 => Some(*w as u64),
            Some(_) => return Err(err(at("weight"), "가중치는 0 이상의 정수여야 합니다 (없으면 반드시 지킴)")),
        };
        let label = opt_str(v, "label", &at("label"))?;
        let people = match v.get("people") {
            None | Some(Value::Null) => None,
            Some(Value::Arr(a)) => {
                let mut list = Vec::new();
                for x in a {
                    match x {
                        Value::Str(name) => match self.person_index(name) {
                            Some(p) => list.push(p),
                            None => return Err(err(at("people"), format!("없는 사람 '{name}'"))),
                        },
                        _ => return Err(err(at("people"), "이름 배열이어야 합니다")),
                    }
                }
                list.sort_unstable();
                list.dedup();
                Some(list)
            }
            Some(_) => return Err(err(at("people"), "이름 배열이어야 합니다")),
        };
        let grade = opt_str(v, "grade", &at("grade"))?;
        let set = |f: &str| -> Result<Mask, ModelError> {
            match v.get(f) {
                Some(x) => self.parse_set(x, &at(f), false),
                None => Err(err(at(f), "근무를 적어야 합니다")),
            }
        };
        let min = opt_u32(v, "min", &at("min"))?.unwrap_or(0);
        let max = opt_u32(v, "max", &at("max"))?;
        let kind = match ty.as_str() {
            "cover" => {
                Kind::Cover { shifts: set("shift")?, min, max, days: self.parse_days(v.get("days"), &at("days"))? }
            }
            "forbid" => {
                let Some(Value::Arr(a)) = v.get("pattern") else {
                    return Err(err(at("pattern"), "근무 순서 배열이어야 합니다 (예: [\"N\", \"D\"])"));
                };
                if a.is_empty() || a.len() > MAX_PATTERN {
                    return Err(err(at("pattern"), format!("순서는 1~{MAX_PATTERN}일이어야 합니다")));
                }
                let mut pattern = Vec::new();
                for x in a {
                    pattern.push(self.parse_set(x, &at("pattern"), false)?);
                }
                Kind::Forbid { pattern }
            }
            "max_run" => Kind::MaxRun { shifts: set("shift")?, max: req_u32(v, "max", &at("max"))? },
            "rest_after" => {
                let rest = match v.get("rest") {
                    None | Some(Value::Null) => self.off_mask(),
                    Some(x) => self.parse_set(x, &at("rest"), false)?,
                };
                Kind::RestAfter { shifts: set("shift")?, rest, rest_days: req_u32(v, "rest_days", &at("rest_days"))? }
            }
            "count" => {
                Kind::Count { shifts: set("shift")?, min, max, days: self.parse_days(v.get("days"), &at("days"))? }
            }
            "request" => {
                let who_name = req_str(v, "who", &at("who"))?;
                let who =
                    self.person_index(&who_name).ok_or_else(|| err(at("who"), format!("없는 사람 '{who_name}'")))?;
                let day = req_u32(v, "day", &at("day"))?;
                let want = opt_bool(v, "want", &at("want"))?.unwrap_or(true);
                Kind::Request { who, day, shifts: set("shift")?, want }
            }
            "fair" => Kind::Fair { shifts: set("shift")?, days: self.parse_days(v.get("days"), &at("days"))? },
            _ => {
                return Err(err(
                    at("type"),
                    format!("알 수 없는 규칙 '{ty}' (cover, forbid, max_run, rest_after, count, request, fair)"),
                ));
            }
        };
        Ok(Rule { kind, weight, label, people, grade })
    }

    // ------------------------------------------------------------------ JSON out

    fn set_value(&self, m: Mask) -> Value {
        let mut a = Vec::new();
        for (i, s) in self.shifts.iter().enumerate() {
            if m >> i & 1 == 1 {
                a.push(json::s(&s.id));
            }
        }
        Value::Arr(a)
    }

    fn days_value(d: &Days) -> Value {
        match d {
            Days::All => json::s("all"),
            Days::Weekdays => json::s("weekdays"),
            Days::Weekend => json::s("weekend"),
            Days::Holidays => json::s("holidays"),
            Days::WeekendOrHoliday => json::s("weekend_or_holiday"),
            Days::List(l) => Value::Arr(l.iter().map(|&x| json::int(x)).collect()),
        }
    }

    /// The model as a JSON value in canonical form (shift sets as id arrays).
    pub fn to_value(&self) -> Value {
        let shifts = self
            .shifts
            .iter()
            .map(|s| json::obj([("id", json::s(&s.id)), ("name", json::s(&s.name)), ("work", Value::Bool(s.work))]))
            .collect();
        let people = self
            .people
            .iter()
            .map(|p| {
                json::obj([
                    ("name", json::s(&p.name)),
                    ("grades", Value::Arr(p.grades.iter().map(|g| json::s(g)).collect())),
                    ("cannot", self.set_value(p.cannot)),
                    ("history", Value::Arr(p.history.iter().map(|&h| json::s(&self.shifts[h as usize].id)).collect())),
                ])
            })
            .collect();
        let rules = self.rules.iter().map(|r| self.rule_value(r)).collect();
        json::obj([
            ("days", json::int(self.days)),
            ("first_weekday", json::s(WEEKDAYS[self.first_weekday as usize % 7])),
            ("holidays", Value::Arr(self.holidays.iter().map(|&d| json::int(d)).collect())),
            ("shifts", Value::Arr(shifts)),
            ("people", Value::Arr(people)),
            ("rules", Value::Arr(rules)),
        ])
    }

    fn rule_value(&self, r: &Rule) -> Value {
        let mut m: Vec<(String, Value)> = Vec::new();
        let mut put = |k: &str, v: Value| m.push((k.to_string(), v));
        let bounds = |put: &mut dyn FnMut(&str, Value), min: u32, max: Option<u32>| {
            put("min", json::int(min));
            if let Some(x) = max {
                put("max", json::int(x));
            }
        };
        match &r.kind {
            Kind::Cover { shifts, min, max, days } => {
                put("type", json::s("cover"));
                put("shift", self.set_value(*shifts));
                bounds(&mut put, *min, *max);
                put("days", Self::days_value(days));
            }
            Kind::Forbid { pattern } => {
                put("type", json::s("forbid"));
                put("pattern", Value::Arr(pattern.iter().map(|&p| self.set_value(p)).collect()));
            }
            Kind::MaxRun { shifts, max } => {
                put("type", json::s("max_run"));
                put("shift", self.set_value(*shifts));
                put("max", json::int(*max));
            }
            Kind::RestAfter { shifts, rest, rest_days } => {
                put("type", json::s("rest_after"));
                put("shift", self.set_value(*shifts));
                put("rest", self.set_value(*rest));
                put("rest_days", json::int(*rest_days));
            }
            Kind::Count { shifts, min, max, days } => {
                put("type", json::s("count"));
                put("shift", self.set_value(*shifts));
                bounds(&mut put, *min, *max);
                put("days", Self::days_value(days));
            }
            Kind::Request { who, day, shifts, want } => {
                put("type", json::s("request"));
                put("who", json::s(&self.people[*who].name));
                put("day", json::int(*day));
                put("shift", self.set_value(*shifts));
                put("want", Value::Bool(*want));
            }
            Kind::Fair { shifts, days } => {
                put("type", json::s("fair"));
                put("shift", self.set_value(*shifts));
                put("days", Self::days_value(days));
            }
        }
        if let Some(w) = r.weight {
            put("weight", json::int(w));
        }
        if let Some(l) = &r.label {
            put("label", json::s(l));
        }
        if let Some(list) = &r.people {
            put("people", Value::Arr(list.iter().map(|&p| json::s(&self.people[p].name)).collect()));
        }
        if let Some(g) = &r.grade {
            put("grade", json::s(g));
        }
        Value::Obj(m)
    }

    /// The model as compact JSON text; [`Model::from_json`] reads it back unchanged.
    pub fn to_json(&self) -> String {
        json::to_string(&self.to_value())
    }
}

fn strictly_increasing<T: PartialOrd>(v: &[T]) -> bool {
    v.windows(2).all(|w| w[0] < w[1])
}

fn arr<'a>(v: &'a Value, key: &str, path: &str) -> Result<&'a [Value], ModelError> {
    match v.get(key) {
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => Err(err(path, "배열이어야 합니다")),
        None => Err(err(path, "꼭 있어야 합니다")),
    }
}

fn req_str(v: &Value, key: &str, path: &str) -> Result<String, ModelError> {
    match v.get(key) {
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(_) => Err(err(path, "문자열이어야 합니다")),
        None => Err(err(path, "꼭 있어야 합니다")),
    }
}

fn opt_str(v: &Value, key: &str, path: &str) -> Result<Option<String>, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(err(path, "문자열이어야 합니다")),
    }
}

fn opt_bool(v: &Value, key: &str, path: &str) -> Result<Option<bool>, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(err(path, "true 또는 false여야 합니다")),
    }
}

fn as_u32(x: &Value, path: &str) -> Result<u32, ModelError> {
    match x {
        Value::Int(n) if *n >= 0 && *n <= u32::MAX as i64 => Ok(*n as u32),
        _ => Err(err(path, "0 이상의 정수여야 합니다")),
    }
}

fn opt_u32(v: &Value, key: &str, path: &str) -> Result<Option<u32>, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => as_u32(x, path).map(Some),
    }
}

fn req_u32(v: &Value, key: &str, path: &str) -> Result<u32, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Err(err(path, "꼭 있어야 합니다")),
        Some(x) => as_u32(x, path),
    }
}

fn sorted_days(x: &Value, path: &str) -> Result<Vec<u32>, ModelError> {
    let Value::Arr(a) = x else { return Err(err(path, "날짜 배열이어야 합니다")) };
    let mut out = Vec::with_capacity(a.len());
    for d in a {
        out.push(as_u32(d, path)?);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}
