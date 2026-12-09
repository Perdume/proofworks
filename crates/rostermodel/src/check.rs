//! Rule checking straight from the roster, without the encoding: what is broken, by whom,
//! on which day, by how much, in plain Korean. The same numbers are the cost the encoding
//! assigns, which is what the tests hold the two to.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Days, Kind, Mask, Model, ModelError, Rule};
use crate::roster::Roster;

/// Which kind of rule a violation breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ViolationKind {
    /// Too few people on a shift (a `cover` minimum).
    Short,
    /// Too many people on a shift (a `cover` maximum).
    Over,
    /// A forbidden sequence (`forbid`).
    Forbid,
    /// A run longer than allowed (`max_run`).
    Run,
    /// Not enough rest after a block (`rest_after`).
    Rest,
    /// Too few days of a kind (`count` minimum).
    TooFew,
    /// Too many days of a kind (`count` maximum).
    TooMany,
    /// A request not met (`request`).
    Request,
    /// Counts spread out across people (`fair`).
    Unfair,
    /// A person on a shift they cannot work (`cannot`).
    Cannot,
}

impl ViolationKind {
    /// Name used in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            ViolationKind::Short => "short",
            ViolationKind::Over => "over",
            ViolationKind::Forbid => "forbid",
            ViolationKind::Run => "run",
            ViolationKind::Rest => "rest",
            ViolationKind::TooFew => "too_few",
            ViolationKind::TooMany => "too_many",
            ViolationKind::Request => "request",
            ViolationKind::Unfair => "unfair",
            ViolationKind::Cannot => "cannot",
        }
    }
}

/// One broken rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Index into [`Model::rules`]; `None` for a person's `cannot` list.
    pub rule: Option<usize>,
    /// Kind of rule.
    pub kind: ViolationKind,
    /// The person, for rules about one person.
    pub who: Option<usize>,
    /// The day (numbered from 1) where it shows, for rules about days.
    pub day: Option<u32>,
    /// Units of violation: missing people, occurrences, days past a limit, ...
    pub how_much: u64,
    /// A hard rule is broken.
    pub hard: bool,
    /// `weight x how_much` for a soft rule, 0 for a hard one.
    pub cost: u64,
    /// The violation in plain Korean, e.g. "5일 D: 1명 부족 (필요 5명, 배정 4명)".
    pub message: String,
}

/// Result of [`check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Every violation, in rule order (person `cannot` lists first).
    pub violations: Vec<Violation>,
    /// Units of violation of hard rules (0 = the roster is allowed).
    pub hard: u64,
    /// Summed cost of the soft violations (saturating).
    pub cost: u64,
}

impl Report {
    /// No hard rule is broken.
    pub fn feasible(&self) -> bool {
        self.hard == 0
    }

    /// The report as a JSON value.
    pub fn to_value(&self, m: &Model) -> Value {
        let vs = self.violations.iter().map(|v| violation_value(m, v)).collect();
        json::obj([
            ("feasible", Value::Bool(self.feasible())),
            ("hard", json::int(self.hard)),
            ("cost", json::int(self.cost)),
            ("violations", Value::Arr(vs)),
        ])
    }

    /// The report as compact JSON text.
    pub fn to_json(&self, m: &Model) -> String {
        json::to_string(&self.to_value(m))
    }
}

/// One violation as a JSON value.
pub fn violation_value(m: &Model, v: &Violation) -> Value {
    let opt = |x: Option<Value>| x.unwrap_or(Value::Null);
    json::obj([
        ("rule", opt(v.rule.map(json::int))),
        ("kind", json::s(v.kind.as_str())),
        ("who", opt(v.who.map(json::int))),
        ("name", opt(v.who.map(|p| json::s(&m.people[p].name)))),
        ("day", opt(v.day.map(json::int))),
        ("how_much", json::int(v.how_much)),
        ("hard", Value::Bool(v.hard)),
        ("cost", json::int(v.cost)),
        ("message", json::s(&v.message)),
    ])
}

/// Hard units and soft cost of `roster`, as [`check`] computes them but without building
/// messages (for search loops and tests).
pub fn score(model: &Model, roster: &Roster) -> Result<(u64, u64), ModelError> {
    Ok(totals(&run(model, roster, true)?))
}

fn run(model: &Model, roster: &Roster, quiet: bool) -> Result<Vec<Violation>, ModelError> {
    model.validate()?;
    roster.fits(model)?;
    let mut c = Checker { m: model, r: roster, out: Vec::new(), quiet };
    c.run();
    Ok(c.out)
}

/// Hard units and soft cost of a list of violations.
fn totals(vs: &[Violation]) -> (u64, u64) {
    let mut hard = 0u64;
    let mut cost = 0u64;
    for v in vs {
        if v.hard {
            hard = hard.saturating_add(v.how_much);
        } else {
            cost = cost.saturating_add(v.cost);
        }
    }
    (hard, cost)
}

/// The violations of `roster` against `model` (see [`check`]).
pub fn explain(model: &Model, roster: &Roster) -> Result<Vec<Violation>, ModelError> {
    Ok(check(model, roster)?.violations)
}

/// Check a roster (made by the solver or edited by hand) against every rule.
pub fn check(model: &Model, roster: &Roster) -> Result<Report, ModelError> {
    let violations = run(model, roster, false)?;
    let (hard, cost) = totals(&violations);
    Ok(Report { violations, hard, cost })
}

struct Checker<'a> {
    m: &'a Model,
    r: &'a Roster,
    out: Vec<Violation>,
    /// Skip the messages (for [`score`]).
    quiet: bool,
}

/// "N", or "1명", "2일" style amounts: plain helpers for messages.
fn day_word(d: i64) -> String {
    if d < 0 { String::from("지난달") } else { format!("{}일", d + 1) }
}

fn days_prefix(d: &Days) -> &'static str {
    match d {
        Days::All | Days::List(_) => "",
        Days::Weekdays => "평일 ",
        Days::Weekend => "주말 ",
        Days::Holidays => "공휴일 ",
        Days::WeekendOrHoliday => "주말·공휴일 ",
    }
}

impl Checker<'_> {
    /// Shift of person `p` on day `d` (negative = history; must be known).
    fn at(&self, p: usize, d: i64) -> usize {
        if d < 0 {
            let h = &self.m.people[p].history;
            h[(h.len() as i64 + d) as usize] as usize
        } else {
            self.r.get(p, d as u32)
        }
    }

    fn is_in(&self, p: usize, d: i64, mask: Mask) -> bool {
        mask >> self.at(p, d) & 1 == 1
    }

    fn known(&self, p: usize) -> i64 {
        -(self.m.people[p].history.len() as i64)
    }

    #[allow(clippy::too_many_arguments)]
    fn run(&mut self) {
        self.cannot();
        for (i, rule) in self.m.rules.iter().enumerate() {
            if rule.weight != Some(0) {
                self.rule(i, rule);
            }
        }
    }

    fn push(
        &mut self,
        rule: Option<usize>,
        kind: ViolationKind,
        who: Option<usize>,
        day: Option<u32>,
        how_much: u64,
        text: impl FnOnce() -> String,
    ) {
        let (hard, weight, label) = match rule {
            Some(i) => {
                let r = &self.m.rules[i];
                (r.weight.is_none(), r.weight.unwrap_or(0), r.label.as_deref())
            }
            None => (true, 0, None),
        };
        let message = if self.quiet {
            String::new()
        } else {
            match label {
                Some(l) if !l.is_empty() => format!("[{l}] {}", text()),
                _ => text(),
            }
        };
        let cost = if hard { 0 } else { weight.saturating_mul(how_much) };
        self.out.push(Violation { rule, kind, who, day, how_much, hard, cost, message });
    }

    fn cannot(&mut self) {
        let m = self.m;
        for p in 0..m.people.len() {
            let cannot = m.people[p].cannot;
            for d in 0..m.days {
                let s = self.r.get(p, d);
                if cannot >> s & 1 == 1 {
                    let text = || format!("{}: {}일 {} 불가 근무", m.people[p].name, d + 1, m.shifts[s].id);
                    self.push(None, ViolationKind::Cannot, Some(p), Some(d + 1), 1, text);
                }
            }
        }
    }

    fn rule(&mut self, i: usize, rule: &Rule) {
        let m = self.m;
        let ri = Some(i);
        match &rule.kind {
            Kind::Cover { shifts, min, max, days } => {
                let what = match &rule.grade {
                    Some(g) => format!("{} {}", m.set_name(*shifts), g),
                    None => m.set_name(*shifts),
                };
                for d in 0..m.days {
                    if !m.selects(days, d) {
                        continue;
                    }
                    let mut c = 0u32;
                    for p in 0..m.people.len() {
                        if m.applies(rule, p) && self.is_in(p, d as i64, *shifts) {
                            c += 1;
                        }
                    }
                    if c < *min {
                        let k = (*min - c) as u64;
                        let t = || format!("{}일 {what}: {k}명 부족 (필요 {}명, 배정 {c}명)", d + 1, min);
                        self.push(ri, ViolationKind::Short, None, Some(d + 1), k, t);
                    }
                    if let Some(x) = max {
                        if c > *x {
                            let k = (c - *x) as u64;
                            let t = || format!("{}일 {what}: {k}명 초과 (최대 {x}명, 배정 {c}명)", d + 1);
                            self.push(ri, ViolationKind::Over, None, Some(d + 1), k, t);
                        }
                    }
                }
            }
            Kind::Forbid { pattern } => {
                let len = pattern.len() as i64;
                let shown: Vec<String> = pattern.iter().map(|&s| m.set_name(s)).collect();
                let shown = shown.join("→");
                for p in 0..m.people.len() {
                    if !m.applies(rule, p) {
                        continue;
                    }
                    let mut t = self.known(p);
                    while t + len <= m.days as i64 {
                        if t + len > 0 && (0..len).all(|k| self.is_in(p, t + k, pattern[k as usize])) {
                            let first = t.max(0) as u32 + 1;
                            let text = || {
                                if len == 1 {
                                    format!("{}: {} 금지된 근무 {shown}", m.people[p].name, day_word(t))
                                } else {
                                    format!("{}: {}~{}일 금지된 순서 {shown}", m.people[p].name, day_word(t), t + len)
                                }
                            };
                            self.push(ri, ViolationKind::Forbid, Some(p), Some(first), 1, text);
                        }
                        t += 1;
                    }
                }
            }
            Kind::MaxRun { shifts, max } => {
                let k = *max as i64;
                for p in 0..m.people.len() {
                    if !m.applies(rule, p) {
                        continue;
                    }
                    let mut d = self.known(p);
                    let end = m.days as i64;
                    while d < end {
                        if !self.is_in(p, d, *shifts) {
                            d += 1;
                            continue;
                        }
                        let a = d;
                        while d < end && self.is_in(p, d, *shifts) {
                            d += 1;
                        }
                        let b = d - 1;
                        // Windows of k + 1 days inside [a, b] that end in the period.
                        let units = (b - k) - a.max(-k) + 1;
                        if units > 0 {
                            let first = (a + k).max(0) as u32 + 1;
                            let text = || {
                                format!(
                                    "{}: {}~{}일 {} {}일 연속 (최대 {}일)",
                                    m.people[p].name,
                                    day_word(a),
                                    b + 1,
                                    m.set_name(*shifts),
                                    b - a + 1,
                                    k
                                )
                            };
                            self.push(ri, ViolationKind::Run, Some(p), Some(first), units as u64, text);
                        }
                    }
                }
            }
            Kind::RestAfter { shifts, rest, rest_days } => {
                let len = *rest_days as i64;
                let end = m.days as i64;
                for p in 0..m.people.len() {
                    if !m.applies(rule, p) {
                        continue;
                    }
                    let mut d = self.known(p);
                    while d + 1 < end {
                        if self.is_in(p, d, *shifts) && !self.is_in(p, d + 1, *shifts) {
                            let mut missing = 0u64;
                            let mut first = None;
                            for e in d + 1..=d + len {
                                if e >= 0 && e < end && !self.is_in(p, e, *rest) {
                                    missing += 1;
                                    first.get_or_insert(e);
                                }
                            }
                            if let Some(f) = first {
                                let got = self.at(p, f);
                                let text = || {
                                    format!(
                                        "{}: {}에 끝난 {} 뒤 {} {}일이 필요한데 {}일 모자람 ({}일 {})",
                                        m.people[p].name,
                                        day_word(d),
                                        m.set_name(*shifts),
                                        m.set_name(*rest),
                                        len,
                                        missing,
                                        f + 1,
                                        m.shifts[got].id
                                    )
                                };
                                self.push(ri, ViolationKind::Rest, Some(p), Some(f as u32 + 1), missing, text);
                            }
                        }
                        d += 1;
                    }
                }
            }
            Kind::Count { shifts, min, max, days } => {
                let what = format!("{}{}", days_prefix(days), m.set_name(*shifts));
                for p in 0..m.people.len() {
                    if !m.applies(rule, p) {
                        continue;
                    }
                    let c =
                        (0..m.days).filter(|&d| m.selects(days, d) && self.is_in(p, d as i64, *shifts)).count() as u32;
                    if c < *min {
                        let k = (*min - c) as u64;
                        let t = || format!("{}: {what} {c}일, 최소 {}일보다 {k}일 적음", m.people[p].name, min);
                        self.push(ri, ViolationKind::TooFew, Some(p), None, k, t);
                    }
                    if let Some(x) = max {
                        if c > *x {
                            let k = (c - *x) as u64;
                            let t = || format!("{}: {what} {c}일, 최대 {x}일보다 {k}일 많음", m.people[p].name);
                            self.push(ri, ViolationKind::TooMany, Some(p), None, k, t);
                        }
                    }
                }
            }
            Kind::Request { who, day, shifts, want } => {
                let d = *day as i64 - 1;
                if self.is_in(*who, d, *shifts) != *want {
                    let got = &m.shifts[self.at(*who, d)].id;
                    let t = || {
                        if *want {
                            format!(
                                "{}: {}일 {} 요청이 지켜지지 않음 (배정 {got})",
                                m.people[*who].name,
                                day,
                                m.set_name(*shifts)
                            )
                        } else {
                            format!(
                                "{}: {}일 {} 빼 달라는 요청이 지켜지지 않음 (배정 {got})",
                                m.people[*who].name,
                                day,
                                m.set_name(*shifts)
                            )
                        }
                    };
                    self.push(ri, ViolationKind::Request, Some(*who), Some(*day), 1, t);
                }
            }
            Kind::Fair { shifts, days } => {
                let mut most: Option<(u32, usize)> = None;
                let mut fewest: Option<(u32, usize)> = None;
                for p in 0..m.people.len() {
                    if !m.applies(rule, p) {
                        continue;
                    }
                    let c =
                        (0..m.days).filter(|&d| m.selects(days, d) && self.is_in(p, d as i64, *shifts)).count() as u32;
                    if most.is_none_or(|(x, _)| c > x) {
                        most = Some((c, p));
                    }
                    if fewest.is_none_or(|(x, _)| c < x) {
                        fewest = Some((c, p));
                    }
                }
                if let (Some((hi, ph)), Some((lo, pl))) = (most, fewest) {
                    if hi > lo {
                        let k = (hi - lo) as u64;
                        let t = || {
                            format!(
                                "{}{} 횟수 차이 {k} (가장 많은 {} {hi}일, 가장 적은 {} {lo}일)",
                                days_prefix(days),
                                m.set_name(*shifts),
                                m.people[ph].name,
                                m.people[pl].name
                            )
                        };
                        self.push(ri, ViolationKind::Unfair, None, None, k, t);
                    }
                }
            }
        }
    }
}
