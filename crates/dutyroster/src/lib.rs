//! dutyroster: next month's shift roster for a ward (or a security team, a care home, an
//! on-call rota), made on this computer.
//!
//! [`model`] holds the rules (people, shifts, headcounts, forbidden sequences, requests,
//! fairness) and turns them into weighted MaxSAT; [`solve`] runs `satkit` with a time
//! limit and always returns a roster when one exists: if staff are short, the shortfalls
//! are listed; if hard rules contradict each other, the roster that breaks them least is
//! returned with the conflict named. Every roster shown, the solver's or a hand-edited one,
//! is judged by [`model::check`], which reads the cells directly. [`describe`] words each
//! violation for people, [`stats`] counts nights, weekends and days off per person, and
//! [`xlsx`] writes the printable workbook (`ooxml` + `zipkit`).
//!
//! The [`wasm`] module exports the same operations to the offline web page.
#![deny(unsafe_code)]

pub mod json;
pub mod model;
pub mod wasm;

use std::fmt::Write as _;

use model::{Check, EncodeOptions, Model, Roster, Violation, check, decode, encode_with};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};
use satkit::maxsat::{self, Hooks, Options, Outcome};

/// How long to search.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolveOptions {
    /// Time limit in seconds.
    pub seconds: f64,
    /// Deterministic budget instead of the clock: stop after this many polls of the stop
    /// check (the solver polls about every 16 conflicts). Used by tests to compare the
    /// native build with the WASM in the page.
    pub polls: Option<u64>,
    /// MaxSAT algorithm (default linear search).
    pub algorithm: maxsat::Algorithm,
}

impl Default for SolveOptions {
    fn default() -> Self {
        SolveOptions { seconds: 20.0, polls: None, algorithm: maxsat::Algorithm::Linear }
    }
}

/// How the search ended, for people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No better roster exists under these rules.
    Optimal,
    /// The best roster found in the time; a better one may exist.
    Best,
    /// The hard rules contradict each other; the roster breaks them as little as possible.
    Conflict,
    /// No roster found in the time.
    NotFound,
}

impl Status {
    /// Short code for the page.
    pub fn code(self) -> &'static str {
        match self {
            Status::Optimal => "optimal",
            Status::Best => "best",
            Status::Conflict => "conflict",
            Status::NotFound => "notfound",
        }
    }
}

/// Needed shifts against what people can work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capacity {
    /// Shifts the headcount minimums ask for.
    pub needed: usize,
    /// Most shifts people can work while keeping their minimum days off.
    pub possible: usize,
}

impl Capacity {
    /// Shifts that cannot be staffed whatever the roster (0 when there is room).
    pub fn short(&self) -> usize {
        self.needed.saturating_sub(self.possible)
    }
}

/// The capacity arithmetic (satkit's lesson: a counting argument is hopeless for CDCL, so
/// it is stated before solving).
pub fn capacity(m: &Model) -> Capacity {
    let needed = if m.rules.cover_min.on { m.cover.iter().flatten().map(|c| c.min).sum() } else { 0 };
    let possible = (0..m.people.len())
        .map(|p| m.days.saturating_sub(if m.rules.off_count.on { m.off_range(p).0 } else { 0 }))
        .sum();
    Capacity { needed, possible }
}

/// A solve's answer.
#[derive(Clone, Debug)]
pub struct Solved {
    /// How it ended.
    pub status: Status,
    /// The roster (absent only for [`Status::NotFound`]).
    pub roster: Option<Roster>,
    /// The checker's verdict on `roster`.
    pub check: Option<Check>,
    /// Solver cost (equals `check.cost`, plus the relaxation weight per hard unit when
    /// relaxed).
    pub cost: Option<u64>,
    /// Proven lower bound on the cost.
    pub lower_bound: u64,
    /// Capacity arithmetic.
    pub capacity: Capacity,
    /// Encoding size: variables, hard clauses, soft clauses.
    pub size: (u32, usize, usize),
    /// Milliseconds spent (by the clock given).
    pub elapsed_ms: f64,
    /// Improvements reported.
    pub improvements: usize,
}

/// Fixed cells that no roster can keep (a shift the person cannot work, or a weekly
/// conflict between two pins is left to the solver). Worded for people.
pub fn pin_problems(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    for pin in &m.pins {
        if pin.code != m.off() && m.people[pin.who].cannot.contains(&pin.code) {
            out.push(format!(
                "{}: {} 고정 칸이 '{}'인데, 이 사람은 그 근무를 할 수 없게 되어 있어요",
                m.people[pin.who].name,
                day_label(m, pin.day),
                m.code_name(pin.code)
            ));
        }
    }
    out
}

/// Solves `m`. `now` returns milliseconds; `progress` gets each better roster with its
/// cost. Fixed cells must pass [`pin_problems`] first (otherwise no roster exists and the
/// answer is [`Status::NotFound`]).
///
/// Three phases share the time limit:
/// 1. MaxSAT (linear search) on the whole month with hard rules hard, until it proves the
///    optimum, stops improving, or half the time is gone;
/// 2. if it found a roster, large-neighbourhood search: free a few people or a run of
///    days, fix every other cell of the best roster, and solve that smaller MaxSAT to the
///    optimum; keep the result when it is better (each step is exact, so the roster only
///    improves and every hard rule keeps holding);
/// 3. if phase 1 found nothing (the hard rules contradict each other, or no roster turned
///    up in 40% of the time), MaxSAT again with the hard rules as heavy soft clauses: the
///    roster that breaks them least, with the broken ones listed.
pub fn solve(
    m: &Model,
    opts: &SolveOptions,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64, &Roster),
) -> Solved {
    let t0 = now();
    let limit_ms = opts.seconds.max(0.1) * 1000.0;
    let cap = capacity(m);
    let (strict, dec) = encode_with(m, &EncodeOptions::default());
    let size = (strict.num_vars(), strict.hard.len(), strict.soft.len());
    let big = strict.total_weight().saturating_add(1);
    let mut improvements = 0usize;
    let budget = opts.polls;
    let mso = Options { algorithm: opts.algorithm, ..Options::default() };

    // Phase 1.
    let found = core::cell::Cell::new(0u64);
    let mut polls = 0u64;
    let stall_ms = (0.15 * limit_ms).max(1500.0);
    let (mut seen, mut seen_at) = (0u64, t0);
    let r1 = {
        let mut stop = || {
            polls += 1;
            let f = found.get();
            if let Some(b) = budget {
                return polls >= b / 2 || (f == 0 && polls >= b * 2 / 5);
            }
            let t = now();
            if f != seen {
                seen = f;
                seen_at = t;
            }
            let el = t - t0;
            el >= 0.5 * limit_ms || (f == 0 && el >= 0.4 * limit_ms) || (f > 0 && t - seen_at >= stall_ms)
        };
        let mut imp = |cost: u64, bits: &[bool]| {
            found.set(found.get() + 1);
            improvements += 1;
            progress(cost, &decode(&dec, bits));
        };
        maxsat::solve(&strict, &mso, &mut Hooks { terminate: Some(&mut stop), improved: Some(&mut imp) })
    };
    let finish = |status: Status, roster: Roster, cost: Option<u64>, lower_bound: u64, improvements: usize, el: f64| {
        let c = check(m, &roster);
        Solved {
            status,
            roster: Some(roster),
            check: Some(c),
            cost,
            lower_bound,
            capacity: cap,
            size,
            elapsed_ms: el,
            improvements,
        }
    };
    match r1.outcome {
        Outcome::Optimum => {
            let r = decode(&dec, &r1.model);
            debug_assert_eq!(r1.cost, Some(check(m, &r).cost), "solver cost differs from the checker's");
            return finish(Status::Optimal, r, r1.cost, r1.lower_bound, improvements, now() - t0);
        }
        Outcome::Feasible => {
            // Phase 2.
            let mut best = decode(&dec, &r1.model);
            let mut best_cost = check(m, &best).cost;
            debug_assert_eq!(r1.cost, Some(best_cost), "solver cost differs from the checker's");
            let lb = r1.lower_bound;
            let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (m.people.len() as u64) << 8 ^ m.days as u64);
            let mut step = 0u64;
            let mut grow = 0usize;
            let lns_steps = budget.map(|b| (b / 400).max(4));
            loop {
                if best_cost <= lb {
                    break;
                }
                match lns_steps {
                    Some(n) if step >= n => break,
                    None if now() - t0 >= limit_ms => break,
                    _ => {}
                }
                step += 1;
                let free = neighbourhood(m, &best, &mut rng, step, grow);
                let mut sub = m.clone();
                for (p, row) in free.iter().enumerate() {
                    for (d, &f) in row.iter().enumerate() {
                        if !f {
                            sub.pins.retain(|x| !(x.who == p && x.day == d));
                            sub.pins.push(model::Pin { who: p, day: d, code: best.cells[p][d] });
                        }
                    }
                }
                let (w, sdec) = encode_with(&sub, &EncodeOptions::default());
                let mut sp = 0u64;
                let deadline = t0 + limit_ms;
                let step_cap = (0.25 * limit_ms).clamp(300.0, 3000.0);
                let ts = now();
                let mut stop = || {
                    sp += 1;
                    match budget {
                        Some(_) => sp >= 300,
                        None => {
                            let t = now();
                            t >= deadline || t - ts >= step_cap
                        }
                    }
                };
                let r = maxsat::solve(&w, &mso, &mut Hooks { terminate: Some(&mut stop), improved: None });
                let mut better = false;
                if matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) {
                    let cand = decode(&sdec, &r.model);
                    let c = check(m, &cand);
                    if c.valid() && c.cost < best_cost {
                        best = cand;
                        best_cost = c.cost;
                        improvements += 1;
                        better = true;
                        progress(best_cost, &best);
                    }
                }
                // Adaptive size: an exact answer with no gain asks for a bigger
                // neighbourhood, a step cut off by its time cap for a smaller one.
                match r.outcome {
                    Outcome::Optimum if !better => grow = (grow + 1).min(12),
                    Outcome::Optimum => {}
                    _ => grow = grow.saturating_sub(2),
                }
            }
            let status = if best_cost <= lb { Status::Optimal } else { Status::Best };
            return finish(status, best, Some(best_cost), lb.min(best_cost), improvements, now() - t0);
        }
        Outcome::HardUnsat | Outcome::Unknown => {}
    }

    // Phase 3.
    let hard_unsat = r1.outcome == Outcome::HardUnsat;
    let (relaxed, dec2) = encode_with(m, &EncodeOptions { relax: Some(big) });
    debug_assert_eq!(dec, dec2);
    let t1 = now();
    let mut polls = 0u64;
    let r2 = {
        let mut stop = || {
            polls += 1;
            if let Some(b) = budget {
                return polls >= b;
            }
            now() - t0 >= limit_ms.max(t1 - t0 + 0.3 * limit_ms)
        };
        let mut imp = |cost: u64, bits: &[bool]| {
            improvements += 1;
            progress(cost, &decode(&dec, bits));
        };
        maxsat::solve(&relaxed, &mso, &mut Hooks { terminate: Some(&mut stop), improved: Some(&mut imp) })
    };
    let el = now() - t0;
    match r2.outcome {
        Outcome::Optimum | Outcome::Feasible => {
            let roster = decode(&dec, &r2.model);
            let c = check(m, &roster);
            debug_assert_eq!(r2.cost, Some(c.relaxed_cost(big)), "solver cost differs from the checker's");
            if c.valid() {
                // The strict pass only ran out of time.
                let status = if r2.outcome == Outcome::Optimum && !hard_unsat { Status::Optimal } else { Status::Best };
                let lb = r2.lower_bound.min(c.cost);
                finish(status, roster, Some(c.cost), lb, improvements, el)
            } else {
                finish(Status::Conflict, roster, r2.cost, r2.lower_bound, improvements, el)
            }
        }
        _ => Solved {
            status: Status::NotFound,
            roster: None,
            check: None,
            cost: None,
            lower_bound: r1.lower_bound,
            capacity: cap,
            size,
            elapsed_ms: el,
            improvements,
        },
    }
}

/// xorshift64* (deterministic neighbourhoods, the same in the page and the CLI).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

/// Cells to free in one large-neighbourhood step: `free[p][d]`. Alternates between a few
/// people (favouring those named in violations) over the whole month, and a run of days
/// for everyone.
fn neighbourhood(m: &Model, r: &Roster, rng: &mut Rng, step: u64, grow: usize) -> Vec<Vec<bool>> {
    let n = m.people.len();
    let mut free = vec![vec![false; m.days]; n];
    let c = check(m, r);
    let named: Vec<usize> = c.violations.iter().filter_map(|v| v.who).collect();
    match step % 3 {
        0 | 1 => {
            let k = (2 + grow / 2 + rng.below(3)).min(n.div_ceil(2)).max(1);
            let mut chosen: Vec<usize> = Vec::new();
            if !named.is_empty() {
                chosen.push(named[rng.below(named.len())]);
            }
            while chosen.len() < k {
                let p = rng.below(n);
                if !chosen.contains(&p) {
                    chosen.push(p);
                }
            }
            let (a, len) = if step % 3 == 0 {
                (0, m.days)
            } else {
                let len = (m.days / 2).max(1);
                (rng.below(m.days - len + 1), len)
            };
            for &p in &chosen {
                for cell in &mut free[p][a..a + len] {
                    *cell = true;
                }
            }
        }
        _ => {
            let len = (4 + grow + rng.below(4)).min(m.days);
            let a = rng.below(m.days - len + 1);
            for row in free.iter_mut() {
                for cell in row.iter_mut().skip(a).take(len) {
                    *cell = true;
                }
            }
        }
    }
    free
}

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

/// "5일(화)" (or "2/5(화)" when the period does not start on the 1st).
pub fn day_label(m: &Model, d: usize) -> String {
    let (_, mo, dd) = m.date(d);
    let w = WEEKDAYS[m.weekday(d)];
    if m.start.2 == 1 && mo == m.start.1 { format!("{dd}일({w})") } else { format!("{mo}/{dd}({w})") }
}

fn day_short(m: &Model, d: usize) -> String {
    let (_, mo, dd) = m.date(d);
    if m.start.2 == 1 && mo == m.start.1 { format!("{dd}일") } else { format!("{mo}/{dd}") }
}

/// One violation in plain Korean.
pub fn describe(m: &Model, v: &Violation) -> String {
    let who = v.who.map_or("", |p| m.people[p].name.as_str());
    let day = v.day.map(|d| day_label(m, d)).unwrap_or_default();
    let code = |c: usize| m.code_name(c).to_string();
    let span_days = |v: &Violation| -> String {
        let d0 = v.day.unwrap_or(0);
        let in_month = v.span - v.prev;
        let last = d0 + in_month.saturating_sub(1);
        let from = if v.prev > 0 { String::from("지난달부터 ") } else { String::new() };
        if in_month <= 1 {
            format!("{from}{}", day_short(m, d0))
        } else {
            format!("{from}{}~{}", day_short(m, d0), day_short(m, last))
        }
    };
    match v.rule {
        "cover_min" => format!(
            "{day} {} {}명 부족 (필요 {}명, 배정 {}명)",
            code(v.code.unwrap_or(0)),
            v.how_much,
            v.limit,
            v.actual
        ),
        "cover_max" => format!(
            "{day} {} {}명 많음 (최대 {}명, 배정 {}명)",
            code(v.code.unwrap_or(0)),
            v.how_much,
            v.limit,
            v.actual
        ),
        "skill" => format!(
            "{day} {}에 '{}' 이상 {}명 부족 (필요 {}명)",
            code(v.code.unwrap_or(0)),
            m.grades.get(v.grade.unwrap_or(0)).map_or("", String::as_str),
            v.how_much,
            v.limit
        ),
        "forbid" => {
            let pat = &m.rules.patterns[v.code.unwrap_or(0)];
            let seq: Vec<String> = pat.iter().map(|&c| code(c)).collect();
            format!("{who}: {} {} 순서 (하지 않기로 한 순서)", span_days(v), seq.join("→"))
        }
        "night_row" => format!("{who}: {} 밤 근무 {}일 연속 (최대 {}일)", span_days(v), v.actual, v.limit),
        "work_row" => format!("{who}: {} {}일 연속 근무 (최대 {}일)", span_days(v), v.actual, v.limit),
        "off_after_night" => format!(
            "{who}: 밤 근무 뒤 {}일은 쉬어야 하는데 {day}에 {} 근무",
            v.limit,
            v.code.map(code).unwrap_or_default()
        ),
        "off_count" => {
            let (lo, hi) = m.off_range(v.who.unwrap_or(0));
            format!("{who}: 휴무 {}일 (정한 범위 {lo}~{hi}일)", v.actual)
        }
        "night_count" => format!("{who}: 밤 근무 {}번 (최대 {}번)", v.actual, v.limit),
        "request" => {
            let kind = if v.hard { "꼭 지킬 요청" } else { "요청" };
            format!("{who}: {day} {} {kind}이 반영되지 않음", v.code.map(code).unwrap_or_default())
        }
        "pin" => format!("{who}: {day} 고정한 '{}'가 바뀜", v.code.map(code).unwrap_or_default()),
        "cannot" => format!("{who}: {day} '{}'는 할 수 없는 근무", v.code.map(code).unwrap_or_default()),
        "fair_nights" | "fair_weekends" | "fair_holidays" => {
            let what = match v.rule {
                "fair_nights" => "밤 근무",
                "fair_weekends" => "주말 근무",
                _ => "공휴일 근무",
            };
            let [n, w, h] = m.fair_bands();
            let (lo, hi) = match v.rule {
                "fair_nights" => n,
                "fair_weekends" => w,
                _ => h,
            };
            let band = if lo == hi { format!("{lo}번") } else { format!("{lo}~{hi}번") };
            format!("{who}: {what} {}번 (고르게 나누면 {band})", v.actual)
        }
        other => format!("{who} {day} {other}"),
    }
}

/// Counts per person: one entry per code, then nights, weekend and holiday working days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonStats {
    /// Days with each code (shifts, then off).
    pub per_code: Vec<usize>,
    /// Night shifts.
    pub nights: usize,
    /// Weekend days worked.
    pub weekends: usize,
    /// Public holidays worked.
    pub holidays: usize,
    /// Days off.
    pub off: usize,
}

/// Per-person counts.
pub fn stats(m: &Model, r: &Roster) -> Vec<PersonStats> {
    let off = m.off();
    (0..m.people.len())
        .map(|p| {
            let row = &r.cells[p];
            let mut per_code = vec![0; m.codes()];
            for &c in row {
                per_code[c] += 1;
            }
            PersonStats {
                nights: row.iter().filter(|&&c| m.is_night(c)).count(),
                weekends: (0..m.days).filter(|&d| m.is_weekend(d) && row[d] != off).count(),
                holidays: (0..m.days).filter(|&d| m.is_holiday(d) && row[d] != off).count(),
                off: per_code[off],
                per_code,
            }
        })
        .collect()
}

/// The spread (max - min) of a count over the people it applies to.
pub fn spread(values: impl Iterator<Item = usize>) -> usize {
    let v: Vec<usize> = values.collect();
    match (v.iter().max(), v.iter().min()) {
        (Some(a), Some(b)) => a - b,
        _ => 0,
    }
}

fn look_for(m: &Model, c: usize) -> Look {
    let fill = if c == m.off() {
        Fill::Added
    } else if m.is_night(c) {
        Fill::Removed
    } else if c % 2 == 1 {
        Fill::Changed
    } else {
        Fill::None
    };
    Look { fill, ..Look::default() }
}

/// The printable workbook: the roster (codes colored, counts per person and per day) and
/// a sheet listing what the roster breaks.
pub fn xlsx(m: &Model, r: &Roster, title: &str) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    w.start_sheet("근무표", SheetOptions { header_rows: 2, ..SheetOptions::default() });
    let st = stats(m, r);
    let codes = m.codes();
    let num = |n: usize| n.to_string();
    // Header rows: title, then day numbers with weekdays.
    let mut head: Vec<String> = vec![title.to_string(), String::from("등급")];
    let mut head2: Vec<String> = vec![String::new(), String::new()];
    for d in 0..m.days {
        let (_, _, dd) = m.date(d);
        head.push(dd.to_string());
        let mut wd = WEEKDAYS[m.weekday(d)].to_string();
        if m.is_holiday(d) {
            wd.push_str("·공");
        }
        head2.push(wd);
    }
    for c in 0..codes {
        head.push(m.code_name(c).to_string());
        head2.push(String::from("수"));
    }
    head.extend(["주말".to_string(), "공휴일".to_string()]);
    head2.extend(["근무".to_string(), "근무".to_string()]);
    w.push_row(&head.iter().map(|s| Value::Text(s)).collect::<Vec<_>>());
    w.push_row(&head2.iter().map(|s| Value::Text(s)).collect::<Vec<_>>());
    for (p, person) in m.people.iter().enumerate() {
        let grade = m.grades.get(person.grade).cloned().unwrap_or_default();
        let counts: Vec<String> =
            st[p].per_code.iter().map(|&n| num(n)).chain([num(st[p].weekends), num(st[p].holidays)]).collect();
        let mut cells: Vec<(Value<'_>, Look)> =
            vec![(Value::Text(&person.name), Look::default()), (Value::Text(&grade), Look::default())];
        for d in 0..m.days {
            let c = r.cells[p][d];
            cells.push((Value::Text(m.code_name(c)), look_for(m, c)));
        }
        for s in &counts {
            cells.push((Value::Number(s), Look::default()));
        }
        w.push_row_styled(&cells);
    }
    w.push_row(&[]);
    for s in 0..m.shifts.len() {
        let label = format!("{} 인원", m.shifts[s].code);
        let counts: Vec<String> =
            (0..m.days).map(|d| num((0..m.people.len()).filter(|&p| r.cells[p][d] == s).count())).collect();
        let mut cells: Vec<(Value<'_>, Look)> =
            vec![(Value::Text(&label), Look { bold: true, ..Look::default() }), (Value::Empty, Look::default())];
        for (d, n) in counts.iter().enumerate() {
            let short = n.parse::<usize>().unwrap_or(0) < m.cover[d][s].min;
            cells.push((
                Value::Number(n),
                Look { fill: if short { Fill::Removed } else { Fill::None }, ..Look::default() },
            ));
        }
        w.push_row_styled(&cells);
    }

    let c = check(m, r);
    w.start_sheet("점검", SheetOptions { header_rows: 1, ..SheetOptions::default() });
    w.push_row(&[Value::Text("구분"), Value::Text("내용")]);
    if c.violations.is_empty() {
        w.push_row(&[Value::Text("확인"), Value::Text("정한 조건을 모두 지켰어요")]);
    }
    for v in &c.violations {
        let kind = if v.hard { "꼭 지킬 조건" } else { "가능하면" };
        let text = describe(m, v);
        w.push_row(&[Value::Text(kind), Value::Text(&text)]);
    }
    let legend = legend(m);
    w.push_row(&[]);
    w.push_row(&[Value::Text("근무 코드"), Value::Text(&legend)]);
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).expect("workbook parts have short names");
    }
    z.finish(b"")
}

/// "D 낮, E 저녁, N 밤, O 휴무".
pub fn legend(m: &Model) -> String {
    let mut s = String::new();
    for c in 0..m.codes() {
        if !s.is_empty() {
            s.push_str(", ");
        }
        let name = if c == m.off() { &m.off_name } else { &m.shifts[c].name };
        let _ = write!(s, "{} {}", m.code_name(c), name);
    }
    s
}
