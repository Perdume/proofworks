//! The judge of every roster the product shows, the solver's answer or one edited by hand:
//! `rostermodel::check` reads the cells directly (no encoding in between) and explains each
//! violation in plain Korean. This module adds what the page needs to mark it: which page
//! rule it breaks and which cells it covers.
//!
//! Every violation counts in units (one missing person, one bad sequence, one day over a
//! limit), and a soft violation costs `units * weight`. The engine's encoding charges the
//! same units, so a solver's cost equals [`Check::cost`].

use std::collections::HashMap;

use rostermodel::{Kind, Mask};

use super::engine::{Engine, to_engine, to_engine_roster};
use super::{Model, Roster};

/// One broken rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Which page rule: `cover_min`, `cover_max`, `skill`, `forbid`, `night_row`,
    /// `off_after_night`, `work_row`, `off_count`, `night_count`, `request`, `pin`,
    /// `cannot`, `fair_nights`, `fair_weekends`, `fair_holidays`.
    pub rule: &'static str,
    /// The engine's kind of violation (`short`, `over`, `forbid`, `run`, `rest`,
    /// `too_few`, `too_many`, `request`, `cannot`).
    pub kind: &'static str,
    /// The person, for per-person rules.
    pub who: Option<usize>,
    /// First day of this month involved (0-based), for day rules.
    pub day: Option<usize>,
    /// Days involved (a sequence or run), counting days of the previous month.
    pub span: usize,
    /// Days of the previous month at the start of the sequence.
    pub prev: usize,
    /// Units: people short or over, occurrences, days out of range.
    pub how_much: usize,
    /// A hard rule (must hold).
    pub hard: bool,
    /// Cost of one unit (soft rules; 0 for hard ones).
    pub weight: u64,
    /// `weight * how_much`.
    pub cost: u64,
    /// The engine's explanation, e.g. "5일 D: 1명 부족 (필요 5명, 배정 4명)".
    pub text: String,
}

/// Result of [`check`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// Every violation, rule by rule.
    pub violations: Vec<Violation>,
    /// Summed cost of the soft violations.
    pub cost: u64,
    /// Units of hard violations (0 for a valid roster).
    pub hard_units: usize,
}

impl Check {
    /// Every hard rule holds.
    pub fn valid(&self) -> bool {
        self.hard_units == 0
    }

    /// Cost with each hard unit counted at `big` (what the relaxed encoding charges).
    pub fn relaxed_cost(&self, big: u64) -> u64 {
        self.cost + big * self.hard_units as u64
    }
}

/// Shift of person `p` on day `t` (negative: the previous month, `None` before it).
fn at(em: &rostermodel::Model, r: &rostermodel::Roster, p: usize, t: i64) -> Option<usize> {
    if t >= 0 {
        return (t < em.days as i64).then(|| r.get(p, t as u32));
    }
    let h = &em.people[p].history;
    let i = h.len() as i64 + t;
    (i >= 0).then(|| h[i as usize] as usize)
}

fn is_in(em: &rostermodel::Model, r: &rostermodel::Roster, p: usize, t: i64, mask: Mask) -> bool {
    at(em, r, p, t).is_some_and(|s| mask >> s & 1 == 1)
}

/// Where a violation shows on the roster: (first day of this month, days spanned, days of
/// the previous month among them).
fn place(
    e: &Engine,
    r: &rostermodel::Roster,
    v: &rostermodel::Violation,
    seen: &mut HashMap<(usize, usize), usize>,
) -> (Option<usize>, usize, usize) {
    let em = &e.model;
    let day0 = v.day.map(|d| d as usize - 1);
    let (Some(i), Some(p), Some(d)) = (v.rule, v.who, day0) else {
        return (day0, usize::from(day0.is_some()), 0);
    };
    let d = d as i64;
    let known = -(em.people[p].history.len() as i64);
    match &em.rules[i].kind {
        Kind::Forbid { pattern } => {
            let len = pattern.len() as i64;
            if d > 0 {
                return (Some(d as usize), len as usize, 0);
            }
            // Several occurrences may start before this month and show on day 1: the
            // engine lists them by start, so take them in that order.
            let starts: Vec<i64> = (known..=0)
                .filter(|&t| t + len > 0 && (0..len).all(|k| is_in(em, r, p, t + k, pattern[k as usize])))
                .collect();
            let k = seen.entry((i, p)).or_insert(0);
            let t = starts.get(*k).copied().unwrap_or(0);
            *k += 1;
            (Some(0), len as usize, (-t) as usize)
        }
        Kind::MaxRun { shifts, .. } => {
            let (mut a, mut b) = (d, d);
            while a > known && is_in(em, r, p, a - 1, *shifts) {
                a -= 1;
            }
            while b + 1 < em.days as i64 && is_in(em, r, p, b + 1, *shifts) {
                b += 1;
            }
            (Some(a.max(0) as usize), (b - a + 1) as usize, (-a).max(0) as usize)
        }
        Kind::RestAfter { shifts, rest, rest_days } => {
            // From the first day that should have been rest to the last one.
            let mut end = d - 1;
            while end >= known && !is_in(em, r, p, end, *shifts) {
                end -= 1;
            }
            let last = (d..=(end + *rest_days as i64).min(em.days as i64 - 1))
                .rfind(|&t| !is_in(em, r, p, t, *rest))
                .unwrap_or(d);
            (Some(d as usize), (last - d + 1) as usize, 0)
        }
        _ => (Some(d as usize), 1, 0),
    }
}

/// Checks every rule of `m` on roster `r` (which must have one row per person and one
/// cell per day, as [`super::roster_from_json`] guarantees).
pub fn check(m: &Model, r: &Roster) -> Check {
    let e = to_engine(m, None);
    let er = to_engine_roster(m, r);
    let report = rostermodel::check(&e.model, &er).expect("a model read by model_from_json is valid for the engine");
    let mut seen = HashMap::new();
    let violations = report
        .violations
        .iter()
        .map(|v| {
            let (day, span, prev) = place(&e, &er, v, &mut seen);
            let rule = v.rule.map_or("cannot", |i| e.keys[i]);
            let weight = v.rule.and_then(|i| e.model.rules[i].weight).filter(|_| !v.hard).unwrap_or(0);
            Violation {
                rule,
                kind: v.kind.as_str(),
                who: v.who,
                day,
                span,
                prev,
                how_much: v.how_much as usize,
                hard: v.hard,
                weight,
                cost: v.cost,
                text: v.message.clone(),
            }
        })
        .collect();
    Check { violations, cost: report.cost, hard_units: report.hard as usize }
}

/// The violations of `r`, rule by rule.
pub fn explain(m: &Model, r: &Roster) -> Vec<Violation> {
    check(m, r).violations
}
