//! Solving made-up schools: every plan is judged by the engine's checker, a spare block gives
//! a proven optimum, the tight case improves on plain linear search, the time limit holds,
//! and the special endings (relaxed, no plan, nothing found) say so.

mod common;

use std::time::Instant;

use blockmodel::{Model, check};
use blockplan::first::first_plan;
use blockplan::solve::{SolveOptions, Solved, Status, solve, to_satkit};
use common::*;
use satkit::maxsat::{self, Hooks, Options};

fn run(m: &Model, o: SolveOptions) -> (Solved, Vec<u64>) {
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    let mut seen = Vec::new();
    // Plans along the way may leave choices out even when the model forbids it (the
    // relaxed search); each is valid otherwise and costs what it says.
    let mut judged = m.clone();
    judged.allow_drop = true;
    let s = solve(m, &o, &mut now, &mut |cost, plan| {
        let r = check(&judged, plan).unwrap();
        assert!(r.feasible());
        assert_eq!(r.cost, cost);
        seen.push(cost);
    })
    .unwrap();
    (s, seen)
}

/// The answer agrees with the checker and with what was reported along the way.
fn sound(m: &Model, s: &Solved, seen: &[u64]) {
    let plan = s.plan.as_ref().unwrap();
    let r = check(&s.model, plan).unwrap();
    assert!(r.feasible(), "{:?}", r.violations);
    assert_eq!(Some(r.cost), s.cost);
    assert_eq!(s.report.as_ref().unwrap(), &r);
    assert!(s.lower_bound <= r.cost);
    assert!(s.bound.drops <= s.lower_bound);
    assert_eq!(seen.last().copied(), s.cost, "the last plan reported is the answer");
    assert!(seen.windows(2).all(|w| w[0] > w[1]), "each report is better: {seen:?}");
    assert_eq!(s.model.students.len(), m.students.len());
}

fn polls(n: u64) -> SolveOptions {
    SolveOptions { seconds: 600.0, polls: Some(n), start: None }
}

#[test]
fn spare_block_is_proven() {
    let p = project_for(&kids(11, 240, 5), 6, 10);
    let (s, seen) = run(&p.model, polls(40_000));
    assert_eq!(s.status, Status::Optimal);
    assert_eq!(s.cost, Some(0));
    sound(&p.model, &s, &seen);
    println!("school 240x5 in 6 blocks: optimum 0, {} improvements, {:.0} ms", s.improvements, s.elapsed_ms);
}

/// Plain linear search with the same total budget, for comparison.
fn plain(m: &Model, budget: u64) -> Option<u64> {
    let (w, _) = blockmodel::encode(m).unwrap();
    let base = to_satkit(&w);
    let mut n = 0u64;
    let mut stop = || {
        n += 1;
        n >= budget
    };
    maxsat::solve(&base, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None }).cost
}

fn full() -> bool {
    std::env::var_os("BLOCKPLAN_FULL").is_some()
}

#[test]
fn tight_case() {
    // As many blocks as choices: every student's courses must use every block. Plain linear
    // search with 20% more budget leaves 25 out (measured; `verify-full` runs it again).
    // Starting from the first plan this school ends at 13 (9 before it); on eight other such
    // schools the first plan gives 105 left out in all against 118 (measured).
    let p = project_for(&kids(12, 240, 5), 5, 10);
    let (s, seen) = run(&p.model, polls(4_000));
    sound(&p.model, &s, &seen);
    assert!(s.steps > 0, "re-solving steps ran");
    println!("tight 240x5 in 5 blocks, 4,000 polls: {} left out after {} steps", s.cost.unwrap(), s.steps);
    assert!(s.cost.unwrap() <= 13, "{}", s.cost.unwrap());
    if full() {
        let lin = plain(&p.model, 4_800).unwrap();
        println!("  plain linear search, 4,800 polls: {lin} left out");
        assert!(s.cost.unwrap() < lin);
    }
}

#[test]
fn same_budget_same_plan() {
    let p = project_for(&kids(16, 120, 5), 5, 10);
    let (a, _) = run(&p.model, polls(3_000));
    let (b, _) = run(&p.model, polls(3_000));
    assert_eq!(a.plan, b.plan);
    assert_eq!((a.cost, a.lower_bound, a.steps), (b.cost, b.lower_bound, b.steps));
}

/// The README table: five made-up schools, plain linear search against blockplan with the
/// same deterministic budget (`verify-full` only).
#[test]
fn schools_table() {
    if !full() {
        return;
    }
    println!("| school | choices | blockplan | plain linear search |");
    println!("|---|---|---|---|");
    for (name, seed, n, k, nb, budget) in [
        ("240 students, 5 choices, 6 blocks", 21, 240, 5, 6, 8_000),
        ("240 students, 5 choices, 5 blocks", 22, 240, 5, 5, 8_000),
        ("240 students, 6 choices, 6 blocks", 23, 240, 6, 6, 8_000),
        ("300 students, 4 choices, 4 blocks", 24, 300, 4, 4, 8_000),
        ("60 students, 5 choices, 5 blocks", 14, 60, 5, 5, 8_000),
    ] {
        let p = project_for(&kids(seed, n, k), nb, 10);
        let (s, seen) = run(&p.model, polls(budget));
        sound(&p.model, &s, &seen);
        let lin = plain(&p.model, budget * 6 / 5);
        let choices: usize = p.model.students.iter().map(|s| s.courses.len()).sum();
        let lb = if s.lower_bound > 0 { format!(", at least {}", s.lower_bound) } else { String::new() };
        println!(
            "| {name} | {choices} | {} left out ({}{lb}) | {} |",
            s.cost.unwrap(),
            s.status.code(),
            lin.map_or(String::from("none"), |c| format!("{c} left out"))
        );
        assert!(lin.is_none_or(|l| s.cost.unwrap() <= l), "{name}");
    }
}

#[test]
fn start_plan_is_the_floor() {
    // The tight school: a short search, then the course of the first section fixed to the
    // blocks it is in, and a second search from that plan. Its first plan is the start, the
    // answer leaves out no more, and the course stays where it was fixed.
    let p = project_for(&kids(22, 120, 5), 5, 6);
    let (s1, _) = run(&p.model, polls(600));
    let (plan, c1) = (s1.plan.clone().unwrap(), s1.cost.unwrap());
    let c = plan.sections[0].course;
    let mut blocks: Vec<usize> = plan.sections.iter().filter(|x| x.course == c).map(|x| x.block).collect();
    blocks.sort_unstable();
    blocks.dedup();
    let mut fixed = p.model.clone();
    fixed.courses[c].blocks = blocks.clone();
    let (s2, seen) = run(&fixed, SolveOptions { start: Some(plan.clone()), ..polls(300) });
    sound(&fixed, &s2, &seen);
    assert_eq!(s2.started, Some(c1));
    assert_eq!(seen.first(), Some(&c1), "the first plan reported is the start");
    assert!(s2.cost.unwrap() <= c1);
    assert!(s2.plan.as_ref().unwrap().sections.iter().filter(|x| x.course == c).all(|x| blocks.contains(&x.block)));
    // A start that no longer fits (the course now kept out of those blocks) is ignored.
    let mut moved = p.model.clone();
    moved.courses[c].blocks = (0..moved.blocks.len()).filter(|b| !blocks.contains(b)).collect();
    let (s3, seen) = run(&moved, SolveOptions { start: Some(plan.clone()), ..polls(300) });
    sound(&moved, &s3, &seen);
    assert_eq!(s3.started, None);
    // When every choice must be placed, a start that leaves some out is used by the relaxed
    // search that follows.
    let mut strict = p.model.clone();
    strict.allow_drop = false;
    let (s4, seen) = run(&strict, SolveOptions { start: Some(plan), ..polls(300) });
    assert!(matches!(s4.status, Status::Best | Status::Relaxed), "{:?}", s4.status);
    assert_eq!(s4.started, Some(c1));
    assert!(s4.cost.unwrap() <= c1 && seen.first() == Some(&c1));
    println!(
        "start plan: 120 students, {c1} left out after 600 polls; a course fixed and 300 more polls from there: {}; every choice required: {}",
        s2.cost.unwrap(),
        s4.cost.unwrap()
    );
}

#[test]
fn time_limit_holds() {
    let p = project_for(&kids(13, 240, 5), 5, 10);
    let t0 = Instant::now();
    let (s, seen) = run(&p.model, SolveOptions { seconds: 2.0, ..SolveOptions::default() });
    let el = t0.elapsed().as_secs_f64();
    sound(&p.model, &s, &seen);
    assert!(el < 4.0, "2 s limit took {el:.1} s");
    println!("tight 240x5, 2 s: {} left out, {} steps, {el:.2} s", s.cost.unwrap(), s.steps);
}

#[test]
fn small_school_gets_a_lower_bound() {
    // 60 students choosing from 20 courses with few takers each: single sections, and many
    // choices cannot fit (a separate annealing search finds 44 at best, sizes ignored).
    let p = project_for(&kids(14, 60, 5), 5, 10);
    let (s, seen) = run(&p.model, polls(10_000));
    sound(&p.model, &s, &seen);
    println!(
        "small 60x5 in 5 blocks: {:?}, {} left out, lower bound {} (hand-checkable {})",
        s.status,
        s.cost.unwrap(),
        s.lower_bound,
        s.bound.drops
    );
    assert_eq!(s.status, Status::Best);
    assert!(s.lower_bound >= 2, "core-guided search proves some choices must go");
    assert!(s.cost.unwrap() <= 50);
}

fn model(json: &str) -> Model {
    Model::from_json(json).unwrap()
}

#[test]
fn every_choice_required_but_impossible() {
    // Three courses chosen together, two blocks: one must give.
    let m = model(
        r#"{"blocks": ["A", "B"], "courses": ["물리학", "화학", "경제"], "allow_drop": false,
            "students": [{"id": "1", "courses": ["물리학", "화학", "경제"]}, {"id": "2", "courses": ["화학"]}]}"#,
    );
    let (s, seen) = run(&m, polls(5_000));
    assert_eq!(s.status, Status::Relaxed);
    assert_eq!(s.cost, Some(1));
    assert_eq!(s.lower_bound, 1);
    assert!(s.model.allow_drop);
    sound(&m, &s, &seen);
    // Possible after all: the answer is the strict model's.
    let m = model(
        r#"{"blocks": ["A", "B", "C"], "courses": ["물리학", "화학", "경제"], "allow_drop": false,
            "students": [{"id": "1", "courses": ["물리학", "화학", "경제"]}]}"#,
    );
    let (s, seen) = run(&m, polls(5_000));
    assert_eq!(s.status, Status::Optimal);
    assert_eq!(s.cost, Some(0));
    assert!(!s.model.allow_drop);
    sound(&m, &s, &seen);
}

#[test]
fn contradicting_settings_have_no_plan() {
    // A section of 지리 must open, but only two students chose it and a section needs five.
    let m = model(
        r#"{"blocks": ["A", "B"], "courses": [{"id": "지리", "min": 5, "sections": {"min": 1}}, "화학"],
            "students": [{"id": "1", "courses": ["지리", "화학"]}, {"id": "2", "courses": ["지리"]}]}"#,
    );
    let (s, _) = run(&m, polls(5_000));
    assert_eq!(s.status, Status::NoPlan);
    assert!(s.plan.is_none() && s.cost.is_none());
}

#[test]
fn first_plan_in_no_time() {
    // No time to search: the first plan, made without search, is the answer.
    let p = project_for(&kids(15, 240, 5), 5, 10);
    let first = first_plan(&p.model).unwrap();
    let (s, seen) = run(&p.model, polls(1));
    assert_eq!(s.status, Status::Best);
    assert_eq!(seen, [first.dropped.len() as u64]);
    assert_eq!(s.plan.as_ref(), Some(&first));
    sound(&p.model, &s, &seen);
}

#[test]
fn nothing_found_in_no_time() {
    // Sizes the first plan cannot meet (C2 opens with its 3 takers in one block only if C0,
    // C1 and C3 make room), and no time to search.
    let m = model(
        r#"{"blocks":[{"id":"A","rooms":3},{"id":"B","rooms":1}],
        "courses":[{"id":"C0","min":1,"max":5,"sections":1},{"id":"C1","min":1,"max":4,"sections":1},
        {"id":"C2","min":3,"max":6,"sections":1},{"id":"C3","min":2,"max":3,"sections":{"min":1,"max":2}}],
        "students":[{"id":"S0","courses":["C0","C1","C2","C3"]},{"id":"S1","courses":["C0","C1","C2","C3"]},
        {"id":"S2","courses":["C1"]},{"id":"S3","courses":["C3"]},{"id":"S4","courses":["C0","C2"]}]}"#,
    );
    assert!(first_plan(&m).is_none());
    let (s, seen) = run(&m, polls(1));
    assert_eq!(s.status, Status::NotFound);
    assert!(s.plan.is_none() && seen.is_empty());
    // with time, the search finds one
    let (s, seen) = run(&m, polls(2_000));
    sound(&m, &s, &seen);
}

/// The first plan on made-up schools (a spare block, as many blocks as choices, special
/// rooms, teachers with loads, an `apart` rule): the checker accepts it, the search reports
/// it first and ends no worse.
#[test]
fn first_plan_starts_the_search() {
    let spare = project_for(&kids(11, 240, 5), 6, 10).model;
    let tight = project_for(&kids(12, 240, 5), 5, 10).model;
    let mut rules = spare.clone();
    let idx = |m: &Model, names: &[&str]| -> Vec<usize> {
        let mut v: Vec<usize> = names.iter().map(|n| m.course_index(n).unwrap()).collect();
        v.sort_unstable();
        v
    };
    let science = idx(&rules, &["물리학", "화학", "생명과학", "지구과학"]);
    rules.rules.push(blockmodel::Rule::Rooms { name: String::from("과학실"), courses: science, rooms: 2 });
    rules.rules.push(blockmodel::Rule::Apart(idx(&rules, &["경제", "프로그래밍"])));
    for (k, c) in (0..rules.courses.len()).enumerate() {
        let max = rules.courses[c].max_sections.div_ceil(2).max(1);
        let all: Vec<usize> = (0..rules.blocks.len()).collect();
        rules.teachers.push(blockmodel::Teacher {
            id: format!("교사{k}a"),
            courses: vec![c],
            max: Some(max),
            blocks: all.clone(),
        });
        let mut two = vec![c, (c + 1) % rules.courses.len()];
        two.sort_unstable();
        rules
            .teachers
            .push(blockmodel::Teacher { id: format!("교사{k}b"), courses: two, max: Some(max), blocks: all });
    }
    rules.validate().unwrap();
    for (name, m) in [("spare block", &spare), ("tight", &tight), ("labs, apart, teachers", &rules)] {
        let first = first_plan(m).unwrap_or_else(|| panic!("{name}: no first plan"));
        let r = check(m, &first).unwrap();
        assert!(r.feasible(), "{name}: {:?}", r.violations);
        let (s, seen) = run(m, polls(2_000));
        sound(m, &s, &seen);
        assert_eq!(seen[0], r.cost, "{name}: the first plan is reported first");
        println!("first plan, {name}: {} left out, {} after the search", r.cost, s.cost.unwrap());
    }
}

#[test]
fn special_rooms_are_kept() {
    // 240 students in 6 blocks of 10 rooms; the four sciences share 2 labs, 프로그래밍 the
    // one computer room.
    let p = project_for(&kids(5, 240, 5), 6, 10);
    let free = p.model.clone();
    let mut m = p.model.clone();
    let idx = |names: &[&str]| -> Vec<usize> {
        let mut v: Vec<usize> = names.iter().map(|n| m.course_index(n).unwrap()).collect();
        v.sort_unstable();
        v
    };
    let science = idx(&["물리학", "화학", "생명과학", "지구과학"]);
    let computer = idx(&["프로그래밍"]);
    m.rules.push(blockmodel::Rule::Rooms { name: String::from("과학실"), courses: science.clone(), rooms: 2 });
    m.rules.push(blockmodel::Rule::Rooms { name: String::from("컴퓨터실"), courses: computer.clone(), rooms: 1 });
    m.validate().unwrap();
    let per_block = |plan: &blockmodel::Plan, of: &[usize]| -> Vec<usize> {
        (0..m.blocks.len())
            .map(|b| plan.sections.iter().filter(|s| s.block == b && of.contains(&s.course)).count())
            .collect()
    };
    let (a, seen) = run(&free, polls(3000));
    sound(&free, &a, &seen);
    let before = per_block(a.plan.as_ref().unwrap(), &science);
    let (s, seen) = run(&m, polls(3000));
    sound(&m, &s, &seen);
    let plan = s.plan.as_ref().unwrap();
    let after = per_block(plan, &science);
    assert!(after.iter().all(|&k| k <= 2), "{after:?}");
    assert!(per_block(plan, &computer).iter().all(|&k| k <= 1));
    // the sciences need more sections than 2 labs in 6 blocks hold: the bound says so
    let b = blockmodel::bound(&m).unwrap();
    let words = b.messages(&m);
    assert!(words.iter().any(|w| w.starts_with("과학실 2개를 함께 쓰는 ")), "{words:?}");
    assert!(b.drops <= s.cost.unwrap());
    println!(
        "special rooms: science sections per block {before:?} without labs, {after:?} with 2 labs; left out {} → {} (bound {})",
        a.cost.unwrap(),
        s.cost.unwrap(),
        b.drops
    );
    assert!(before.iter().any(|&k| k > 2), "the free plan would not need the labs: {before:?}");
    // the workbook's 점검 sheet names each special room and its use, block by block
    let q = blockplan::project::Project { model: m.clone(), ..p.clone() };
    let book = blockplan::table::xlsx_sheets(&blockplan::export::xlsx(&q, plan, &[], None)).unwrap();
    let rows = &book.iter().find(|s| s.0 == "점검").unwrap().1;
    let labs: Vec<&str> = rows.iter().filter(|r| r[0] == "특별실").map(|r| r[1].as_str()).collect();
    let names = |of: &[usize]| of.iter().map(|&c| m.courses[c].id.as_str()).collect::<Vec<_>>().join(", ");
    let used = |of: &[usize]| {
        per_block(plan, of)
            .iter()
            .enumerate()
            .map(|(b, k)| format!("{} {k}", m.blocks[b].id))
            .collect::<Vec<_>>()
            .join(", ")
    };
    assert_eq!(
        labs,
        [
            format!("과학실 2개: {} (블록마다 쓰는 반: {})", names(&science), used(&science)),
            format!("컴퓨터실 1개: 프로그래밍 (블록마다 쓰는 반: {})", used(&computer)),
        ]
    );
}
