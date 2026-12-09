//! The product's own rule checker, kept as a test oracle: it reads a roster cell by cell in
//! terms of the page's settings (headcounts per day, off-day ranges, fairness bands), with
//! no `rostermodel` rule in between. The tests hold it equal to `rostermodel::check` on the
//! translated model (cost and hard units), so a mistake in the translation from the page's
//! settings to engine rules shows up as a disagreement.
//!
//! Every violation counts in units (one missing person, one bad sequence, one day over a
//! limit), and a soft violation costs `units * weight`.
#![allow(dead_code)]

use dutyroster::model::{Model, Roster, Rule};

/// One broken rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Which rule: `cover_min`, `cover_max`, `skill`, `forbid`, `night_row`,
    /// `off_after_night`, `work_row`, `off_count`, `night_count`, `request`, `pin`,
    /// `cannot`, `fair_nights`, `fair_weekends`, `fair_holidays`.
    pub rule: &'static str,
    /// The person, for per-person rules.
    pub who: Option<usize>,
    /// First day of this month involved (0-based), for day rules.
    pub day: Option<usize>,
    /// Days involved (a sequence or run), counting days of the previous month.
    pub span: usize,
    /// Days of the previous month at the start of the sequence.
    pub prev: usize,
    /// The shift involved (cover, skill, request, pin, cannot), or the pattern index (forbid).
    pub code: Option<usize>,
    /// Units: people short or over, windows, days out of range.
    pub how_much: usize,
    /// What the roster has (a count), for counting rules.
    pub actual: usize,
    /// The limit it was measured against.
    pub limit: usize,
    /// The minimum grade (skill).
    pub grade: Option<usize>,
    /// A hard rule (must hold).
    pub hard: bool,
    /// Cost of one unit (soft rules).
    pub weight: u64,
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

struct Ctx<'a> {
    m: &'a Model,
    r: &'a Roster,
    out: Check,
}

impl Ctx<'_> {
    /// The code of person `p` on day `t` (negative: previous month).
    fn code(&self, p: usize, t: i64) -> Option<usize> {
        if t >= 0 {
            self.r.cells[p].get(t as usize).copied()
        } else {
            let prev = &self.m.people[p].prev;
            let i = prev.len() as i64 + t;
            if i >= 0 { Some(prev[i as usize]) } else { None }
        }
    }

    fn night(&self, p: usize, t: i64) -> bool {
        self.code(p, t).is_some_and(|c| self.m.is_night(c))
    }

    fn off(&self, p: usize, t: i64) -> bool {
        self.code(p, t) == Some(self.m.off())
    }

    fn push(&mut self, v: Violation) {
        if v.hard {
            self.out.hard_units += v.how_much;
        } else {
            self.out.cost += v.weight * v.how_much as u64;
        }
        self.out.violations.push(v);
    }

    fn base(rule: &'static str, r: Rule) -> Violation {
        Violation {
            rule,
            who: None,
            day: None,
            span: 0,
            prev: 0,
            code: None,
            how_much: 0,
            actual: 0,
            limit: 0,
            grade: None,
            hard: r.hard,
            weight: r.weight,
        }
    }

    /// A count against `[lo, hi]`, each bound with its own rule.
    fn count(
        &mut self,
        rule: (&'static str, &'static str),
        c: usize,
        lo: Option<(usize, Rule)>,
        hi: Option<(usize, Rule)>,
        mk: impl Fn(Violation) -> Violation,
    ) {
        if let Some((lo, r)) = lo
            && c < lo
        {
            let v = mk(Violation { how_much: lo - c, actual: c, limit: lo, ..Ctx::base(rule.0, r) });
            self.push(v);
        }
        if let Some((hi, r)) = hi
            && c > hi
        {
            let v = mk(Violation { how_much: c - hi, actual: c, limit: hi, ..Ctx::base(rule.1, r) });
            self.push(v);
        }
    }

    /// Runs where `pred` holds longer than `k` days: one unit per window of `k + 1` days
    /// that ends in this month.
    fn runs(&mut self, rule: &'static str, r: Rule, k: usize, pred: impl Fn(&Self, usize, i64) -> bool) {
        let m = self.m;
        for p in 0..m.people.len() {
            let first = -(m.people[p].prev.len() as i64);
            let mut t = first;
            while t < m.days as i64 {
                if !pred(self, p, t) {
                    t += 1;
                    continue;
                }
                let a = t;
                while t < m.days as i64 && pred(self, p, t) {
                    t += 1;
                }
                let b = t - 1; // run [a, b]
                let lo_end = (a + k as i64).max(0);
                if b >= lo_end {
                    let units = (b - lo_end + 1) as usize;
                    let v = Violation {
                        who: Some(p),
                        day: Some(a.max(0) as usize),
                        span: (b - a + 1) as usize,
                        prev: (-a).max(0) as usize,
                        how_much: units,
                        actual: (b - a + 1) as usize,
                        limit: k,
                        ..Ctx::base(rule, r)
                    };
                    self.push(v);
                }
            }
        }
    }
}

/// Checks every rule of `m` on roster `r` (which must have one row per person and one
/// cell per day, as [`super::roster_from_json`] guarantees).
pub fn check(m: &Model, r: &Roster) -> Check {
    let mut cx = Ctx { m, r, out: Check::default() };
    let rules = &m.rules;
    let n = m.people.len();
    let off = m.off();

    // Cells fixed by hand and shifts people cannot work: always hard.
    for pin in &m.pins {
        if r.cells[pin.who][pin.day] != pin.code {
            let v = Violation {
                who: Some(pin.who),
                day: Some(pin.day),
                span: 1,
                code: Some(pin.code),
                how_much: 1,
                ..Ctx::base("pin", Rule::hard(0))
            };
            cx.push(v);
        }
    }
    for p in 0..n {
        for d in 0..m.days {
            let c = r.cells[p][d];
            if c != off && m.people[p].cannot.contains(&c) {
                let v = Violation {
                    who: Some(p),
                    day: Some(d),
                    span: 1,
                    code: Some(c),
                    how_much: 1,
                    ..Ctx::base("cannot", Rule::hard(0))
                };
                cx.push(v);
            }
        }
    }

    // Headcounts.
    for d in 0..m.days {
        for s in 0..m.shifts.len() {
            let c = (0..n).filter(|&p| r.cells[p][d] == s).count();
            let cov = m.cover[d][s];
            let lo = rules.cover_min.on.then_some((cov.min, rules.cover_min));
            let hi = if rules.cover_max.on { cov.max.map(|x| (x, rules.cover_max)) } else { None };
            cx.count(("cover_min", "cover_max"), c, lo, hi, |v| Violation {
                day: Some(d),
                span: 1,
                code: Some(s),
                ..v
            });
        }
        if rules.skill.on {
            for k in &m.skill {
                let c = (0..n).filter(|&p| r.cells[p][d] == k.shift && m.people[p].grade >= k.grade).count();
                let grade = k.grade;
                cx.count(("skill", "skill"), c, Some((k.min, rules.skill)), None, |v| Violation {
                    day: Some(d),
                    span: 1,
                    code: Some(k.shift),
                    grade: Some(grade),
                    ..v
                });
            }
        }
    }

    // Forbidden sequences.
    if rules.forbid.on {
        for (pi, pat) in rules.patterns.iter().enumerate() {
            let l = pat.len() as i64;
            for p in 0..n {
                let first = -(m.people[p].prev.len() as i64);
                for t in first..=(m.days as i64 - l) {
                    if t + l - 1 < 0 {
                        continue;
                    }
                    if (0..l).all(|i| cx.code(p, t + i) == Some(pat[i as usize])) {
                        let v = Violation {
                            who: Some(p),
                            day: Some(t.max(0) as usize),
                            span: l as usize,
                            prev: (-t).max(0) as usize,
                            code: Some(pi),
                            how_much: 1,
                            ..Ctx::base("forbid", rules.forbid)
                        };
                        cx.push(v);
                    }
                }
            }
        }
    }

    // Runs.
    if rules.night_row.on {
        cx.runs("night_row", rules.night_row, rules.night_row_max, |c, p, t| c.night(p, t));
    }
    if rules.work_row.on {
        cx.runs("work_row", rules.work_row, rules.work_row_max, |c, p, t| c.code(p, t).is_some_and(|x| x != off));
    }
    if rules.off_after_night.on {
        let k = rules.off_after_night_days as i64;
        for p in 0..n {
            let first = -(m.people[p].prev.len() as i64);
            for t in first..=(m.days as i64 - 2) {
                if !(cx.night(p, t) && !cx.night(p, t + 1)) {
                    continue;
                }
                for j in 1..=k {
                    let u = t + j;
                    if u < 0 || u >= m.days as i64 || cx.off(p, u) {
                        continue;
                    }
                    let v = Violation {
                        who: Some(p),
                        day: Some(u as usize),
                        span: 1,
                        code: cx.code(p, u),
                        how_much: 1,
                        actual: j as usize,
                        limit: k as usize,
                        ..Ctx::base("off_after_night", rules.off_after_night)
                    };
                    cx.push(v);
                }
            }
        }
    }

    // Monthly counts per person.
    for p in 0..n {
        let row = &r.cells[p];
        if rules.off_count.on {
            let c = row.iter().filter(|&&x| x == off).count();
            let (lo, hi) = m.off_range(p);
            cx.count(("off_count", "off_count"), c, Some((lo, rules.off_count)), Some((hi, rules.off_count)), |v| {
                Violation { who: Some(p), ..v }
            });
        }
        if rules.night_count.on {
            let c = row.iter().filter(|&&x| m.is_night(x)).count();
            cx.count(("night_count", "night_count"), c, None, Some((m.night_limit(p), rules.night_count)), |v| {
                Violation { who: Some(p), ..v }
            });
        }
    }

    // Requests.
    for q in &m.requests {
        if !q.hard && !rules.requests.on {
            continue;
        }
        if r.cells[q.who][q.day] != q.code {
            let rule = if q.hard { Rule::hard(rules.requests.weight) } else { rules.requests };
            let v = Violation {
                who: Some(q.who),
                day: Some(q.day),
                span: 1,
                code: Some(q.code),
                how_much: 1,
                ..Ctx::base("request", rule)
            };
            cx.push(v);
        }
    }

    // Fairness.
    let bands = m.fair_bands();
    let fair: [(&'static str, Rule); 3] = [
        ("fair_nights", rules.fair_nights),
        ("fair_weekends", rules.fair_weekends),
        ("fair_holidays", rules.fair_holidays),
    ];
    for (i, &(name, rule)) in fair.iter().enumerate() {
        if !rule.on {
            continue;
        }
        let (lo, hi) = bands[i];
        for p in 0..n {
            let c = match i {
                0 => {
                    if !m.can_nights(p) {
                        continue;
                    }
                    r.cells[p].iter().filter(|&&x| m.is_night(x)).count()
                }
                1 => (0..m.days).filter(|&d| m.is_weekend(d) && r.cells[p][d] != off).count(),
                _ => (0..m.days).filter(|&d| m.is_holiday(d) && r.cells[p][d] != off).count(),
            };
            cx.count((name, name), c, Some((lo, rule)), Some((hi, rule)), |v| Violation { who: Some(p), ..v });
        }
    }
    cx.out
}

/// The violations of `r`, rule by rule (the contract's `explain`; wording is the product's).
pub fn explain(m: &Model, r: &Roster) -> Vec<Violation> {
    check(m, r).violations
}
