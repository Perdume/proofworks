//! The page's settings as `rostermodel` rules.
//!
//! The page speaks in a ward's terms (headcount per shift per day, an off-day range per
//! person, "N then D is not allowed", fairness bands from the headcounts); the engine
//! speaks in rules over shift masks. Codes keep their numbers: working shift `s` is engine
//! shift `s` and off is engine shift `shifts.len()`, so rosters and history carry over
//! unchanged. Every engine rule remembers which page rule it came from (its key), so a
//! violation can be marked on the right row, day or setting.

use rostermodel::{Days, Kind, Mask, Person as EPerson, Rule as ERule, Shift as EShift};

use super::{Model, Rule};

/// The engine model and, for each engine rule, the key of the page rule it came from:
/// `cover_min`, `cover_max`, `skill`, `forbid`, `night_row`, `off_after_night`, `work_row`,
/// `off_count`, `night_count`, `request`, `pin`, `fair_nights`, `fair_weekends`,
/// `fair_holidays`. (A person's `cannot` list is not a rule in the engine; its violations
/// have the key `cannot`.)
#[derive(Clone, Debug)]
pub struct Engine {
    /// The model for `rostermodel`.
    pub model: rostermodel::Model,
    /// Page rule key per engine rule.
    pub keys: Vec<&'static str>,
}

struct B {
    relax: Option<u64>,
    rules: Vec<ERule>,
    keys: Vec<&'static str>,
}

impl B {
    /// Engine weight of a page rule: `None` (hard) or `Some(w)`; a relaxed hard rule weighs
    /// `relax` per unit.
    fn weight(&self, r: Rule) -> Option<u64> {
        if r.hard { self.relax } else { Some(r.weight) }
    }

    fn push(&mut self, key: &'static str, kind: Kind, weight: Option<u64>, people: Option<Vec<usize>>) {
        self.push_full(key, kind, weight, people, None, None);
    }

    fn push_full(
        &mut self,
        key: &'static str,
        kind: Kind,
        weight: Option<u64>,
        people: Option<Vec<usize>>,
        grade: Option<String>,
        label: Option<&str>,
    ) {
        // Weight 0 switches an engine rule off; the page's checker would charge 0 anyway.
        if weight == Some(0) {
            return;
        }
        self.rules.push(ERule { kind, weight, label: label.map(String::from), people, grade });
        self.keys.push(key);
    }
}

/// Grade tags: person of grade `g` carries the tags of grades `0..=g`, so "grade `k` or
/// above" is the engine's "has tag `k`". Tags read as the grade name ("책임"), with "이상"
/// ("or above") for every grade but the top one.
pub fn grade_tags(m: &Model) -> Vec<String> {
    let n = m.grades.len().max(1);
    let unique = (0..m.grades.len()).all(|i| {
        let g = m.grades[i].trim();
        !g.is_empty() && !m.grades[..i].iter().any(|h| h.trim() == g)
    });
    (0..n)
        .map(|k| {
            let base =
                if unique && k < m.grades.len() { m.grades[k].trim().to_string() } else { format!("등급{}", k + 1) };
            if k + 1 < n { format!("{base} 이상") } else { base }
        })
        .collect()
}

/// Names the engine accepts: not empty, each once ("김간호 (2)" for a repeat).
fn unique_names(m: &Model) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(m.people.len());
    for (i, p) in m.people.iter().enumerate() {
        let base = if p.name.trim().is_empty() { format!("{}번", i + 1) } else { p.name.clone() };
        let mut name = base.clone();
        let mut k = 2;
        while out.contains(&name) {
            name = format!("{base} ({k})");
            k += 1;
        }
        out.push(name);
    }
    out
}

/// Groups `items` (index, value) by value, in order of first appearance.
fn group<V: PartialEq + Copy>(items: impl Iterator<Item = (usize, V)>) -> Vec<(V, Vec<usize>)> {
    let mut out: Vec<(V, Vec<usize>)> = Vec::new();
    for (i, v) in items {
        match out.iter_mut().find(|(w, _)| *w == v) {
            Some((_, l)) => l.push(i),
            None => out.push((v, vec![i])),
        }
    }
    out
}

/// Translates `m` (hard rules hard, or relaxed to soft at `relax` per unit; fixed cells
/// and `cannot` lists always stay hard).
pub fn to_engine(m: &Model, relax: Option<u64>) -> Engine {
    let s = m.shifts.len();
    let off = s;
    let bit = |c: usize| -> Mask { 1u64 << c };
    let off_mask: Mask = bit(off);
    let work_mask: Mask = (0..s).fold(0, |a, c| a | bit(c));
    let night_mask: Mask = (0..s).filter(|&c| m.shifts[c].night).fold(0, |a, c| a | bit(c));

    let mut shifts: Vec<EShift> =
        m.shifts.iter().map(|x| EShift { id: x.code.clone(), name: x.name.clone(), work: true }).collect();
    shifts.push(EShift { id: m.off_code.clone(), name: m.off_name.clone(), work: false });

    let tags = grade_tags(m);
    let names = unique_names(m);
    let people: Vec<EPerson> = m
        .people
        .iter()
        .enumerate()
        .map(|(i, p)| EPerson {
            name: names[i].clone(),
            grades: tags[..=p.grade.min(tags.len() - 1)].to_vec(),
            cannot: p.cannot.iter().filter(|&&c| c < s).fold(0, |a, &c| a | bit(c)),
            history: p.prev.iter().map(|&c| c.min(off) as u8).collect(),
        })
        .collect();

    let mut holidays: Vec<u32> = m.holidays.iter().filter(|&&d| d < m.days).map(|&d| d as u32 + 1).collect();
    holidays.sort_unstable();
    holidays.dedup();

    let mut b = B { relax, rules: Vec::new(), keys: Vec::new() };
    let rules = &m.rules;
    let n = m.people.len();
    let all_people = |list: &[usize]| if list.len() == n { None } else { Some(list.to_vec()) };

    // Headcounts: one rule per shift and distinct minimum (or maximum), over its days.
    for c in 0..s {
        if rules.cover_min.on {
            let w = b.weight(rules.cover_min);
            for (min, days) in group((0..m.days).map(|d| (d, m.cover[d][c].min)).filter(|&(_, x)| x > 0)) {
                let days = Days::List(days.iter().map(|&d| d as u32 + 1).collect());
                b.push("cover_min", Kind::Cover { shifts: bit(c), min: min as u32, max: None, days }, w, None);
            }
        }
        if rules.cover_max.on {
            let w = b.weight(rules.cover_max);
            for (max, days) in group((0..m.days).filter_map(|d| m.cover[d][c].max.map(|x| (d, x)))) {
                let days = Days::List(days.iter().map(|&d| d as u32 + 1).collect());
                b.push("cover_max", Kind::Cover { shifts: bit(c), min: 0, max: Some(max as u32), days }, w, None);
            }
        }
    }
    if rules.skill.on {
        let w = b.weight(rules.skill);
        for k in &m.skill {
            if k.min == 0 || k.shift >= s {
                continue;
            }
            let kind = Kind::Cover { shifts: bit(k.shift), min: k.min as u32, max: None, days: Days::All };
            let tag = tags[k.grade.min(tags.len() - 1)].clone();
            b.push_full("skill", kind, w, None, Some(tag), None);
        }
    }

    // Sequences.
    if rules.forbid.on {
        let w = b.weight(rules.forbid);
        for pat in &rules.patterns {
            b.push("forbid", Kind::Forbid { pattern: pat.iter().map(|&c| bit(c.min(off))).collect() }, w, None);
        }
    }
    if rules.night_row.on && night_mask != 0 {
        let w = b.weight(rules.night_row);
        b.push("night_row", Kind::MaxRun { shifts: night_mask, max: rules.night_row_max as u32 }, w, None);
    }
    if rules.work_row.on && work_mask != 0 {
        let w = b.weight(rules.work_row);
        b.push("work_row", Kind::MaxRun { shifts: work_mask, max: rules.work_row_max as u32 }, w, None);
    }
    if rules.off_after_night.on && night_mask != 0 && rules.off_after_night_days > 0 {
        let w = b.weight(rules.off_after_night);
        let rest_days = rules.off_after_night_days.min(62) as u32;
        b.push("off_after_night", Kind::RestAfter { shifts: night_mask, rest: off_mask, rest_days }, w, None);
    }

    // Monthly counts per person, grouped by their numbers.
    if rules.off_count.on {
        let w = b.weight(rules.off_count);
        for ((lo, hi), who) in group((0..n).map(|p| (p, m.off_range(p)))) {
            let people = all_people(&who);
            let label = Some("휴무 일수");
            if lo <= hi {
                let kind = Kind::Count { shifts: off_mask, min: lo as u32, max: Some(hi as u32), days: Days::All };
                b.push_full("off_count", kind, w, people, None, label);
            } else {
                // A range written backwards: both ends still count, each on its own.
                let k1 = Kind::Count { shifts: off_mask, min: lo as u32, max: None, days: Days::All };
                b.push_full("off_count", k1, w, people.clone(), None, label);
                let k2 = Kind::Count { shifts: off_mask, min: 0, max: Some(hi as u32), days: Days::All };
                b.push_full("off_count", k2, w, people, None, label);
            }
        }
    }
    if rules.night_count.on && night_mask != 0 {
        let w = b.weight(rules.night_count);
        for (hi, who) in group((0..n).map(|p| (p, m.night_limit(p)))) {
            let kind = Kind::Count { shifts: night_mask, min: 0, max: Some(hi as u32), days: Days::All };
            b.push_full("night_count", kind, w, all_people(&who), None, Some("밤 근무 횟수"));
        }
    }

    // Requests ("if possible" at the requests weight; "must" always hard) and fixed cells.
    for q in &m.requests {
        let w = if q.hard {
            relax
        } else if rules.requests.on {
            Some(rules.requests.weight)
        } else {
            continue;
        };
        let kind = Kind::Request { who: q.who, day: q.day as u32 + 1, shifts: bit(q.code.min(off)), want: true };
        b.push("request", kind, w, None);
    }
    for pin in &m.pins {
        let kind = Kind::Request { who: pin.who, day: pin.day as u32 + 1, shifts: bit(pin.code.min(off)), want: true };
        b.push_full("pin", kind, None, None, None, Some("고정 칸"));
    }

    // Fairness: each person inside the even-share band.
    let bands = m.fair_bands();
    let night_people: Vec<usize> = (0..n).filter(|&p| m.can_nights(p)).collect();
    let everyone: Vec<usize> = (0..n).collect();
    type Fair<'a> = (&'static str, Rule, Mask, Days, &'a [usize], &'static str);
    let fair: [Fair; 3] = [
        ("fair_nights", rules.fair_nights, night_mask, Days::All, &night_people, "밤 근무 고르게"),
        ("fair_weekends", rules.fair_weekends, work_mask, Days::Weekend, &everyone, "주말 근무 고르게"),
        ("fair_holidays", rules.fair_holidays, work_mask, Days::Holidays, &everyone, "공휴일 근무 고르게"),
    ];
    for (i, (key, rule, mask, days, who, label)) in fair.into_iter().enumerate() {
        if !rule.on || mask == 0 || who.is_empty() || (i == 2 && holidays.is_empty()) {
            continue;
        }
        let (lo, hi) = bands[i];
        let kind = Kind::Count { shifts: mask, min: lo as u32, max: Some(hi as u32), days };
        let w = b.weight(rule);
        b.push_full(key, kind, w, all_people(who), None, Some(label));
    }

    let model = rostermodel::Model {
        days: m.days as u32,
        first_weekday: m.weekday(0) as u8,
        holidays,
        shifts,
        people,
        rules: b.rules,
    };
    Engine { model, keys: b.keys }
}

/// The roster in the engine's form (same codes).
pub fn to_engine_roster(m: &Model, r: &super::Roster) -> rostermodel::Roster {
    let mut out = rostermodel::Roster::new(m.people.len(), m.days as u32, m.off());
    for (p, row) in r.cells.iter().enumerate().take(m.people.len()) {
        for (d, &c) in row.iter().enumerate().take(m.days) {
            out.set(p, d as u32, c.min(m.off()));
        }
    }
    out
}

/// The engine's roster in the page's form.
pub fn from_engine_roster(r: &rostermodel::Roster) -> super::Roster {
    super::Roster { cells: (0..r.people()).map(|p| (0..r.days()).map(|d| r.get(p, d)).collect()).collect() }
}
