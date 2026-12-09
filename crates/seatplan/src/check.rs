//! The independent checker: reads an arrangement (who sits where, who is in which group)
//! and checks every rule directly from the room's geometry. It shares nothing with the
//! clause model in [`crate::model`]: a wrong encoding shows up here as a broken rule.
#![allow(clippy::needless_range_loop)] // index loops over parallel tables read clearer here

use crate::model::Origin;
use crate::problem::{Mode, Problem, Rule, Strength};

/// An answer: a seat for every student (seats mode) or a group (groups mode).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    /// Seats mode: (row, col) of each student.
    pub seats: Vec<(usize, usize)>,
    /// Groups mode: group of each student (0-based).
    pub groups: Vec<usize>,
}

/// One rule and whether the arrangement keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Which rule.
    pub origin: Origin,
    /// In words.
    pub label: String,
    /// Kept.
    pub ok: bool,
}

/// How evenly an attribute is spread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Balance {
    /// `gender` or `level`.
    pub attr: &'static str,
    /// Groups mode: groups where every value is within its fair share (floor..=ceil);
    /// seats mode: desk partners (or side neighbours) with different values.
    pub good: usize,
    /// Groups mode: groups; seats mode: partner pairs where both values are known.
    pub total: usize,
    /// Groups mode: per group, the count of each value (values in order of first
    /// appearance in the class).
    pub counts: Vec<Vec<(String, usize)>>,
}

/// What the checker found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Broken structure (a student without a seat, two in one seat, a group of the wrong
    /// size). Empty for a valid arrangement.
    pub structure: Vec<String>,
    /// Every hard rule (and previous pairs, also when only a preference).
    pub items: Vec<Item>,
    /// Gender spread, when asked for.
    pub gender: Option<Balance>,
    /// Level spread, when asked for.
    pub level: Option<Balance>,
    /// Pairs from previous records that are together again.
    pub repeats: usize,
}

impl Report {
    /// Valid and every hard rule kept.
    pub fn hard_ok(&self, p: &Problem) -> bool {
        self.structure.is_empty()
            && self.items.iter().all(|i| i.ok || (matches!(i.origin, Origin::Previous(_)) && p.avoid_previous != Strength::Hard))
    }
}

/// Partners: same row and same desk (desks of `pair` seats from the left), or side by side
/// when desks are single.
pub fn partners(pair: usize, a: (usize, usize), b: (usize, usize)) -> bool {
    if a == b || a.0 != b.0 {
        return false;
    }
    if pair >= 2 { a.1 / pair == b.1 / pair } else { a.1.abs_diff(b.1) == 1 }
}

/// Neighbours: one of the eight seats around.
pub fn neighbours(a: (usize, usize), b: (usize, usize)) -> bool {
    a != b && a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1
}

/// Check `arr` against `p`.
pub fn check(p: &Problem, arr: &Arrangement) -> Report {
    let n = p.students.len();
    let mut structure = Vec::new();
    match p.mode {
        Mode::Seats => {
            if arr.seats.len() != n {
                structure.push(format!("자리가 {}명분인데 학생은 {n}명이에요", arr.seats.len()));
            }
            for (i, &(r, c)) in arr.seats.iter().enumerate().take(n) {
                if r >= p.layout.rows || c >= p.layout.cols || p.layout.empty.contains(&(r, c)) {
                    structure.push(format!("{}의 자리({}줄 {}번째 칸)는 쓸 수 없는 자리예요", p.who(i), r + 1, c + 1));
                }
                for j in 0..i {
                    if arr.seats[j] == (r, c) {
                        structure.push(format!("{}와 {}가 같은 자리예요", p.who(j), p.who(i)));
                    }
                }
            }
        }
        Mode::Groups => {
            if arr.groups.len() != n {
                structure.push(format!("모둠이 {}명분인데 학생은 {n}명이에요", arr.groups.len()));
            }
            let g = p.group_sizes.len();
            let mut size = vec![0usize; g];
            for (i, &k) in arr.groups.iter().enumerate().take(n) {
                if k >= g {
                    structure.push(format!("{}의 모둠({})이 없어요", p.who(i), k + 1));
                } else {
                    size[k] += 1;
                }
            }
            for k in 0..g {
                if size[k] != p.group_sizes[k] {
                    structure.push(format!("{}모둠이 {}명이에요 ({}명이어야 해요)", k + 1, size[k], p.group_sizes[k]));
                }
            }
        }
    }
    if !structure.is_empty() {
        return Report { structure, items: Vec::new(), gender: None, level: None, repeats: 0 };
    }
    let seat = |i: usize| arr.seats[i];
    let group = |i: usize| arr.groups[i];
    let pair = p.layout.pair;
    let together = |a: usize, b: usize| match p.mode {
        Mode::Seats => partners(pair, seat(a), seat(b)),
        Mode::Groups => group(a) == group(b),
    };

    let mut items = Vec::new();
    for (k, r) in p.rules.iter().enumerate() {
        let ok = match *r {
            Rule::Apart(a, b) => match p.mode {
                Mode::Seats => !neighbours(seat(a), seat(b)),
                Mode::Groups => group(a) != group(b),
            },
            Rule::Together(a, b) => together(a, b),
            Rule::Front { student, rows } => p.mode == Mode::Seats && seat(student).0 < rows,
            Rule::Seat { student, row, col } => p.mode == Mode::Seats && seat(student) == (row, col),
            Rule::Group { student, group: g } => p.mode == Mode::Groups && group(student) == g,
        };
        items.push(Item { origin: Origin::Rule(k), label: p.rule_label(r), ok });
    }
    let mut repeats = 0;
    for (k, pp) in p.previous.iter().enumerate() {
        let again = together(pp.a, pp.b);
        repeats += usize::from(again);
        items.push(Item { origin: Origin::Previous(k), label: p.previous_label(pp), ok: !again });
    }
    if p.mode == Mode::Seats && p.fill_front {
        // Unused seats only in the back rows: count the spare seats, take whole rows from
        // the back until they hold that many, and every seat in front of them is taken.
        let all: Vec<(usize, usize)> = (0..p.layout.rows)
            .flat_map(|r| (0..p.layout.cols).map(move |c| (r, c)))
            .filter(|&(r, c)| !p.layout.empty.contains(&(r, c)))
            .collect();
        let spare = all.len().saturating_sub(n);
        if spare > 0 {
            let mut row = p.layout.rows;
            let mut zone = 0;
            while zone < spare && row > 0 {
                row -= 1;
                zone += all.iter().filter(|s| s.0 == row).count();
            }
            if all.iter().any(|s| s.0 < row) {
                let ok = all.iter().filter(|s| s.0 < row).all(|s| arr.seats.contains(s));
                items.push(Item { origin: Origin::Fill, label: "빈자리는 뒤쪽에".into(), ok });
            }
        }
    }

    let balance = |level: bool| -> Balance {
        let attr = if level { "level" } else { "gender" };
        let val = |i: usize| if level { &p.students[i].level } else { &p.students[i].gender };
        let mut values: Vec<String> = Vec::new();
        for i in 0..n {
            if !val(i).is_empty() && !values.contains(val(i)) {
                values.push(val(i).clone());
            }
        }
        match p.mode {
            Mode::Groups => {
                let mut counts = Vec::new();
                let mut good = 0;
                for (g, &size) in p.group_sizes.iter().enumerate() {
                    let mut row = Vec::new();
                    let mut fine = true;
                    for v in &values {
                        let total = (0..n).filter(|&i| val(i) == v).count();
                        let here = (0..n).filter(|&i| val(i) == v && group(i) == g).count();
                        // fair share: floor..=ceil of total * size / n
                        let lo = total * size / n;
                        let hi = (total * size).div_ceil(n);
                        fine &= values.len() < 2 || (lo <= here && here <= hi);
                        row.push((v.clone(), here));
                    }
                    good += usize::from(fine);
                    counts.push(row);
                }
                Balance { attr, good, total: p.group_sizes.len(), counts }
            }
            Mode::Seats => {
                let (mut good, mut total) = (0, 0);
                for a in 0..n {
                    for b in a + 1..n {
                        if partners(pair, seat(a), seat(b)) && !val(a).is_empty() && !val(b).is_empty() {
                            total += 1;
                            good += usize::from(val(a) != val(b));
                        }
                    }
                }
                Balance { attr, good, total, counts: Vec::new() }
            }
        }
    };
    Report {
        structure,
        items,
        gender: p.balance_gender.then(|| balance(false)),
        level: p.balance_level.then(|| balance(true)),
        repeats,
    }
}
