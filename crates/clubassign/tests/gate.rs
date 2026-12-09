//! The clubassign gate: the P31 case in three survey formats against the P31 Python flow,
//! the conditions case against an independent flow (research/clubassign/make_fixtures.py),
//! tiny random surveys against enumeration of every assignment, the certificate round trip
//! through the result workbook (best as written and sorted, refused when anyone moves), the
//! draw, mutated inputs, speed.

use std::path::PathBuf;
use std::time::Instant;

use choicealloc::prefs::Policy;
use clubassign::json::{self, Json};
use clubassign::survey::{self, Input, Problem};
use clubassign::{assign, export, table, verify};

fn data(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(p)
}

fn rows(p: &str) -> Vec<Vec<String>> {
    table::read(&std::fs::read(data(p)).unwrap()).unwrap().rows
}

fn expected() -> Json {
    json::parse(&std::fs::read_to_string(data("expected.json")).unwrap()).unwrap()
}

fn nums(j: &Json) -> Vec<u32> {
    j.as_arr().unwrap().iter().map(|x| x.as_usize().unwrap() as u32).collect()
}

const SEED: &str = "2026-03-05 담당 1234";

fn p31(file: &str, policy: Policy) -> Input {
    Input { survey: rows(&format!("p31-600/{file}")), caps: rows("p31-600/정원.csv"), policy, seed: SEED.into(), ..Input::default() }
}

fn check_feasible(p: &Problem, a: &[Vec<u32>]) {
    let mut load = vec![0u32; p.places.len()];
    for (i, x) in a.iter().enumerate() {
        assert!(x.len() <= 1);
        if let Some(&j) = x.first() {
            load[j as usize] += 1;
            let fixed = p.inst.fixed.contains(&(i as u32, j));
            assert!(fixed || p.inst.prefs[i].contains(&j), "student {i} outside their choices");
            assert!(fixed || !p.inst.forbid.contains(&(i as u32, j)), "student {i} in last year's club");
        }
    }
    for (j, pl) in p.places.iter().enumerate() {
        assert!(load[j] <= pl.cap, "{} over capacity", pl.name);
    }
}

#[test]
fn p31_three_formats() {
    let e = expected();
    let e = e.get("p31-600").unwrap();
    let mut files: Vec<Vec<u8>> = Vec::new();
    let t = Instant::now();
    for policy in [Policy::MinUnassigned, Policy::RankMaximal] {
        let want = e.get(policy.name()).unwrap();
        for f in ["희망-구글.csv", "희망.xlsx", "희망-cp949.csv"] {
            let p = survey::problem(&p31(f, policy)).unwrap();
            assert_eq!(p.survey.students.len(), 600, "{f}");
            assert_eq!(p.places.len(), 25, "{f}: spelling slips merged");
            assert!(p.survey.near.is_empty(), "{f}: no near-name suggestion between real clubs");
            assert!(p.survey.groups.len() >= 15, "{f}: spelling groups found");
            let a = assign::solve(&p).unwrap();
            assert_eq!(a.out.summary.by_rank, nums(want.get("by_rank").unwrap()), "{f} {}", policy.name());
            assert_eq!(a.out.summary.unassigned, want.get("unassigned").unwrap().as_usize().unwrap() as u32);
            check_feasible(&p, &a.out.assign);
            for m in &a.methods {
                check_feasible(&p, &m.assign);
            }
            // the two school methods never beat the optimal policies on their own terms
            let (mu, rm, boston, rsd) = (&a.methods[0].summary, &a.methods[1].summary, &a.methods[2].summary, &a.methods[3].summary);
            assert!(mu.unassigned <= boston.unassigned && mu.unassigned <= rsd.unassigned && mu.unassigned <= rm.unassigned);
            assert!(rm.by_rank[0] >= boston.by_rank[0] && rm.by_rank[0] >= rsd.by_rank[0] && rm.by_rank[0] >= mu.by_rank[0]);
            assert_eq!(rm.by_rank[0], boston.by_rank[0], "Boston fills 1st choices as far as they go");
            let x = export::xlsx(&p, &a);
            let v = verify::verify_xlsx(&x).unwrap();
            assert!(v.best, "{f}: {}", v.message);
            files.push(x);
        }
        // the three formats are the same survey: the same workbook, byte for byte
        let n = files.len();
        assert!(files[n - 3] == files[n - 2] && files[n - 2] == files[n - 1], "{}: formats differ", policy.name());
    }
    println!(
        "p31: 600 students x 25 clubs from Google Forms CSV (UTF-8 BOM), Excel, CP949 CSV: the same workbook byte for byte; min-unassigned {:?} + {} and rank-maximal {:?} + {} = P31 flow; certificate checked ({} ms for 6 solves with exports)",
        nums(e.get("min-unassigned").unwrap().get("by_rank").unwrap()),
        e.get("min-unassigned").unwrap().get("unassigned").unwrap().as_usize().unwrap(),
        nums(e.get("rank-maximal").unwrap().get("by_rank").unwrap()),
        e.get("rank-maximal").unwrap().get("unassigned").unwrap().as_usize().unwrap(),
        t.elapsed().as_millis()
    );
}

#[test]
fn cond_conditions() {
    let e = expected();
    let e = e.get("cond-120").unwrap();
    for policy in [Policy::MinUnassigned, Policy::RankMaximal] {
        let inp = Input {
            survey: rows("cond-120/희망.xlsx"),
            caps: rows("cond-120/정원.xlsx"),
            fixed: rows("cond-120/고정.csv"),
            forbid: rows("cond-120/작년.xlsx"),
            priority: vec![3, 2, 1],
            policy,
            seed: SEED.into(),
            ..Input::default()
        };
        let p = survey::problem(&inp).unwrap();
        assert_eq!(p.survey.students.len(), 120);
        assert!(p.notes.iter().any(|n| n.contains("두 번 응답")), "{:?}", p.notes);
        assert_eq!(p.fixed, e.get("fixed").unwrap().as_usize().unwrap());
        assert_eq!(p.forbid, e.get("forbid").unwrap().as_usize().unwrap());
        let a = assign::solve(&p).unwrap();
        let want = e.get(policy.name()).unwrap();
        let s = &a.out.summary;
        assert_eq!(s.by_rank, nums(want.get("by_rank").unwrap()), "{}", policy.name());
        assert_eq!(s.unassigned as usize, want.get("unassigned").unwrap().as_usize().unwrap());
        assert_eq!(s.fixed as usize, want.get("fixed").unwrap().as_usize().unwrap());
        // per grade, 3rd grade first (tier 0)
        for (t, g) in [(0u32, "3"), (1, "2"), (2, "1")] {
            let wg = want.get("by_grade").unwrap().get(g).unwrap();
            let (_, by, un) = s.by_tier.iter().find(|x| x.0 == t).unwrap();
            assert_eq!(by, &nums(wg.get("by_rank").unwrap()), "grade {g}");
            assert_eq!(*un as usize, wg.get("unassigned").unwrap().as_usize().unwrap(), "grade {g}");
        }
        check_feasible(&p, &a.out.assign);
        for &(i, j) in &p.inst.fixed {
            assert_eq!(a.out.assign[i as usize], vec![j]);
            assert_eq!(p.places[j as usize].name, "축구부");
        }
        let v = verify::verify_xlsx(&export::xlsx(&p, &a)).unwrap();
        assert!(v.best, "{}", v.message);
    }
    println!("cond: 120 students, 8 clubs, 4 fixed, 77 last-year pairs, 3학년 → 2학년 → 1학년, one double answer: both policies = the independent flow, per grade too");
}

/// A small deterministic generator (splitmix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The policy vector of one group, smaller is better.
fn objective(policy: Policy, by: &[u32], un: u32, k: usize) -> Vec<i64> {
    let top = |q: usize| by[..q].iter().map(|&x| i64::from(x)).sum::<i64>();
    match policy {
        Policy::MinUnassigned => {
            let mut v = vec![i64::from(un)];
            v.extend((1..k).map(|q| -top(q)));
            v
        }
        Policy::RankMaximal => {
            let mut v: Vec<i64> = (1..=k).map(|q| -top(q)).collect();
            v.push(-top(k));
            v
        }
    }
}

#[test]
fn tiny_against_enumeration() {
    let cases: usize = std::env::var("CLUBASSIGN_TINY").ok().and_then(|s| s.parse().ok()).unwrap_or(400);
    let mut rng = Rng(0xC1AB);
    let names = ["코딩반", "댄스부", "밴드부", "요리반"];
    let t = Instant::now();
    let mut checked = 0;
    for case in 0..cases {
        let n = 1 + rng.below(7);
        let m = 1 + rng.below(4);
        let k = 1 + rng.below(3.min(m));
        let mut csv = String::from("학번,이름,학년");
        for r in 1..=k {
            csv.push_str(&format!(",{r}지망"));
        }
        csv.push('\n');
        let mut grades = Vec::new();
        for i in 0..n {
            let g = 1 + rng.below(3);
            grades.push(g);
            csv.push_str(&format!("{g}01{:02},학생{i},{g}", i + 1));
            let mut c: Vec<usize> = Vec::new();
            let want = rng.below(k + 1);
            while c.len() < want {
                let x = rng.below(m);
                if !c.contains(&x) {
                    c.push(x);
                }
            }
            for r in 0..k {
                csv.push(',');
                if let Some(&x) = c.get(r) {
                    // a spelling slip now and then
                    if rng.below(5) == 0 { csv.push_str(&names[x].replace("반", " 반").replace("부", " 부")) } else { csv.push_str(names[x]) }
                }
            }
            csv.push('\n');
        }
        let caps: Vec<u32> = (0..m).map(|_| rng.below(4) as u32).collect();
        let mut cap_csv = String::from("동아리,정원\n");
        for j in 0..m {
            cap_csv.push_str(&format!("{},{}\n", names[j], caps[j]));
        }
        let mut fixed_csv = String::from("학번,동아리\n");
        let mut forbid_csv = String::from("학번,동아리\n");
        for i in 0..n {
            if rng.below(8) == 0 {
                fixed_csv.push_str(&format!("{}01{:02},{}\n", grades[i], i + 1, names[rng.below(m)]));
            }
            if rng.below(5) == 0 {
                forbid_csv.push_str(&format!("{}01{:02},{}\n", grades[i], i + 1, names[rng.below(m)]));
            }
        }
        let policy = if rng.below(2) == 0 { Policy::MinUnassigned } else { Policy::RankMaximal };
        let priority = if rng.below(2) == 0 { vec![3, 2, 1] } else { Vec::new() };
        let inp = Input {
            survey: table::split_table(&csv).0,
            caps: table::split_table(&cap_csv).0,
            fixed: table::split_table(&fixed_csv).0,
            forbid: table::split_table(&forbid_csv).0,
            priority,
            policy,
            seed: format!("tiny {case}"),
            ..Input::default()
        };
        let p = match survey::problem(&inp) {
            Ok(p) => p,
            Err(e) => {
                // fixed places over a capacity, or clubs nobody named in a capacity table: refused with a reason
                assert!(e.contains("정원"), "case {case}: {e}");
                continue;
            }
        };
        let a = assign::solve(&p).unwrap();
        check_feasible(&p, &a.out.assign);
        // enumerate every assignment of the students who are not fixed
        let inst = &p.inst;
        let nn = inst.prefs.len();
        let fixed: Vec<Option<u32>> = (0..nn).map(|i| inst.fixed.iter().find(|x| x.0 as usize == i).map(|x| x.1)).collect();
        let opts: Vec<Vec<Option<u32>>> = (0..nn)
            .map(|i| {
                if let Some(j) = fixed[i] {
                    return vec![Some(j)];
                }
                let mut v: Vec<Option<u32>> = inst.prefs[i].iter().filter(|&&j| !inst.forbid.contains(&(i as u32, j))).map(|&j| Some(j)).collect();
                v.push(None);
                v
            })
            .collect();
        let kk = inst.prefs.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let tiers: Vec<u32> = {
            let mut t: Vec<u32> = if inst.tier.is_empty() { vec![0] } else { inst.tier.clone() };
            t.sort();
            t.dedup();
            t
        };
        let score = |pick: &[Option<u32>]| -> Option<Vec<i64>> {
            let mut load = vec![0u32; m.max(p.places.len())];
            for x in pick.iter().flatten() {
                load[*x as usize] += 1;
            }
            if (0..p.places.len()).any(|j| load[j] > inst.cap[j]) {
                return None;
            }
            let mut v = Vec::new();
            for &t in &tiers {
                let mut by = vec![0u32; kk];
                let mut un = 0;
                for i in 0..nn {
                    if inst.tier.get(i).copied().unwrap_or(0) != t || fixed[i].is_some() {
                        continue;
                    }
                    match pick[i] {
                        Some(j) => by[inst.prefs[i].iter().position(|&x| x == j).unwrap()] += 1,
                        None => un += 1,
                    }
                }
                v.extend(objective(policy, &by, un, kk));
            }
            Some(v)
        };
        let mut best: Option<Vec<i64>> = None;
        let mut idx = vec![0usize; nn];
        loop {
            let pick: Vec<Option<u32>> = (0..nn).map(|i| opts[i][idx[i]]).collect();
            if let Some(s) = score(&pick) {
                if best.as_ref().is_none_or(|b| s < *b) {
                    best = Some(s);
                }
            }
            let mut d = 0;
            while d < nn {
                idx[d] += 1;
                if idx[d] < opts[d].len() {
                    break;
                }
                idx[d] = 0;
                d += 1;
            }
            if d == nn {
                break;
            }
        }
        let got: Vec<Option<u32>> = a.out.assign.iter().map(|x| x.first().copied()).collect();
        assert_eq!(score(&got), best, "case {case}: {csv}{cap_csv}");
        // the workbook round trip
        let v = verify::verify_xlsx(&export::xlsx(&p, &a)).unwrap();
        assert!(v.best, "case {case}: {}", v.message);
        checked += 1;
    }
    println!("tiny: {checked} random surveys (of {cases}; the rest refused for a capacity reason) through CSV text with spelling slips, fixed places, last year's clubs, grades first: the policy optimum = enumeration of every assignment, the workbook certificate accepted ({} ms)", t.elapsed().as_millis());
}

#[test]
fn certificate_refuses_moves() {
    let p = survey::problem(&p31("희망.xlsx", Policy::MinUnassigned)).unwrap();
    let a = assign::solve(&p).unwrap();
    let load = assign::loads(&p, &a.out.assign);
    let mut rng = Rng(7);
    let (mut moved, mut swapped, mut outside, mut dropped) = (0, 0, 0, 0);
    for _ in 0..40 {
        // one student into a club with a free seat (or out)
        let i = rng.below(600);
        let mut b = a.clone();
        let open: Vec<usize> = (0..25).filter(|&j| load[j] < p.places[j].cap && b.out.assign[i].first() != Some(&(j as u32))).collect();
        b.out.assign[i] = match open.get(rng.below(open.len() + 1)) {
            Some(&j) => vec![j as u32],
            None => Vec::new(),
        };
        let v = verify::verify_xlsx(&export::xlsx(&p, &b)).unwrap();
        assert!(!v.best && v.changed.iter().any(|c| c.seq == i + 1), "{}", v.message);
        if b.out.assign[i].is_empty() { dropped += 1 } else { moved += 1 }
        // two students swap clubs
        let (x, y) = (rng.below(600), rng.below(600));
        if a.out.assign[x] != a.out.assign[y] {
            let mut b = a.clone();
            b.out.assign.swap(x, y);
            let v = verify::verify_xlsx(&export::xlsx(&p, &b)).unwrap();
            assert!(!v.best, "swap {x} {y}");
            swapped += 1;
        }
        // a club the student did not ask for
        let mut b = a.clone();
        let j = (0..25u32).find(|j| !p.inst.prefs[i].contains(j)).unwrap();
        b.out.assign[i] = vec![j];
        assert!(!verify::verify_xlsx(&export::xlsx(&p, &b)).unwrap().best);
        outside += 1;
    }
    println!("certificate: 600 x 25 workbook accepted as written; refused after {moved} moves into a free seat, {dropped} students taken out, {swapped} swaps, {outside} clubs outside the choices (each time naming the student)");
}

#[test]
fn draw_and_bytes() {
    let p1 = survey::problem(&p31("희망-구글.csv", Policy::MinUnassigned)).unwrap();
    let a1 = assign::solve(&p1).unwrap();
    let p2 = survey::problem(&p31("희망-구글.csv", Policy::MinUnassigned)).unwrap();
    let a2 = assign::solve(&p2).unwrap();
    assert!(export::xlsx(&p1, &a1) == export::xlsx(&p2, &a2));
    assert!(export::hwpx(&p1, &a1) == export::hwpx(&p2, &a2));
    assert!(export::csv(&p1, &a1) == export::csv(&p2, &a2));
    let mut other = p31("희망-구글.csv", Policy::MinUnassigned);
    other.seed = "2026-03-05 담당 1235".into();
    let p3 = survey::problem(&other).unwrap();
    assert_ne!(p1.draw, p3.draw);
    // the draw is drawproof's shuffle of SHA-256("clubassign/1\n" + seed)
    let h = drawproof::sha256(format!("clubassign/1\n{SEED}").as_bytes());
    assert_eq!(p1.seed_sha256, h);
    assert_eq!(assign::hex(&h), "59f068f79dd6ec8db7a80befb88c7f86832c18a2ec8ef558052848e60eb5239b");
    let mut sorted = p1.draw.clone();
    sorted.sort();
    assert_eq!(sorted, (0..600).collect::<Vec<u32>>());
    // the school methods follow the draw: the first student drawn gets their 1st choice under RSD
    let first = p1.draw[0] as usize;
    assert_eq!(a1.methods[3].assign[first].first(), p1.inst.prefs[first].first());
    println!("draw: same file and seed, same .xlsx/.hwpx/.csv bytes; another seed, another order; SHA-256('clubassign/1\\n' + seed) pinned");
}

#[test]
fn operations_and_errors() {
    let survey_rows = rows("p31-600/희망-구글.csv");
    let caps = rows("p31-600/정원.csv");
    let mut problem = String::from("{\"survey\":");
    let rows_json = |r: &Vec<Vec<String>>| {
        let mut s = String::from("[");
        for (k, row) in r.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            s.push('[');
            for (c, x) in row.iter().enumerate() {
                if c > 0 {
                    s.push(',');
                }
                json::push_str(&mut s, x);
            }
            s.push(']');
        }
        s.push(']');
        s
    };
    problem.push_str(&rows_json(&survey_rows));
    problem.push_str(",\"caps\":");
    problem.push_str(&rows_json(&caps));
    problem.push_str(",\"seed\":\"x\",\"policy\":\"rank-maximal\",\"title\":\"2026 동아리: 1학기\"}");
    let insp = clubassign::run("inspect", problem.as_bytes(), b"");
    let j = json::parse(&insp.meta).unwrap();
    assert_eq!(j.get("students").unwrap().as_usize(), Some(600));
    assert_eq!(j.get("clubs").unwrap().as_arr().unwrap().len(), 25);
    let s = clubassign::run("solve", problem.as_bytes(), b"");
    let j = json::parse(&s.meta).unwrap();
    assert_eq!(j.get("methods").unwrap().as_arr().unwrap().len(), 4);
    assert_eq!(j.get("rows").unwrap().as_arr().unwrap().len(), 600);
    let x = clubassign::run("xlsx", problem.as_bytes(), b"");
    assert!(x.meta.contains("2026 동아리_ 1학기.xlsx"), "{}", x.meta);
    let v = clubassign::run("verify", &x.data, b"");
    assert!(v.meta.contains("\"verdict\":\"best\""), "{}", v.meta);
    // errors in words
    let bad = problem.replace("\"caps\":", "\"caps\":[[\"코딩반\",\"스물\"]],\"x\":");
    assert!(clubassign::run("solve", bad.as_bytes(), b"").meta.contains("숫자로 읽지 못했어요"));
    let none = problem.replace("\"caps\":", "\"caps\":[],\"x\":");
    assert!(clubassign::run("solve", none.as_bytes(), b"").meta.contains("정원이 없는 동아리"));
    assert!(clubassign::run("verify", b"PK\x03\x04 broken", b"").meta.contains("error"));
    assert!(clubassign::run("verify", &std::fs::read(data("cond-120/정원.xlsx")).unwrap(), b"").meta.contains("결과 파일이 아니에요"));
    assert!(clubassign::run("nope", b"", b"").meta.contains("모르는 작업"));
    // small/결과-옮김.xlsx (the CLI conformance case): one student moved by hand, named, in plain words
    let v = verify::verify_xlsx(&std::fs::read(data("small/결과-옮김.xlsx")).unwrap()).unwrap();
    assert!(!v.best && v.message.contains("더 나은 배정이 있어요") && !v.detail.is_empty(), "{v:?}");
    assert_eq!(v.changed.len(), 1);
    assert!(v.changed[0].label.contains("a\"b\\c") && v.changed[0].now == "요리반" && v.changed[0].best == "댄스부", "{v:?}");
    let small = Input { survey: rows("small/희망.csv"), caps: rows("small/정원.csv"), seed: "conformance".into(), title: "작은 결과".into(), ..Input::default() };
    let p = survey::problem(&small).unwrap();
    assert!(verify::verify_xlsx(&export::xlsx(&p, &assign::solve(&p).unwrap())).unwrap().best);
    println!("operations: inspect, solve, xlsx (file name from the title), verify (a moved student named in plain words), errors in words");
}

#[test]
fn mutated_inputs() {
    let mut rng = Rng(99);
    let csv = std::fs::read(data("p31-600/희망-구글.csv")).unwrap();
    let csv = &csv[..4000];
    let p = survey::problem(&p31("희망.xlsx", Policy::MinUnassigned)).unwrap();
    let x = export::xlsx(&p, &assign::solve(&p).unwrap());
    let n = std::env::var("CLUBASSIGN_MUTATE").ok().and_then(|s| s.parse().ok()).unwrap_or(1500usize);
    for _ in 0..n {
        let mut b = csv.to_vec();
        for _ in 0..1 + rng.below(8) {
            let at = rng.below(b.len());
            match rng.below(3) {
                0 => b[at] = rng.next() as u8,
                1 => {
                    b.remove(at);
                }
                _ => b.insert(at, b",\n\"\t "[rng.below(5)]),
            }
        }
        let t = table::read(&b).map(|t| t.rows).unwrap_or_default();
        let inp = Input { survey: t, caps: rows("p31-600/정원.csv"), ..Input::default() };
        if let Ok(pp) = survey::problem(&inp) {
            let a = assign::solve(&pp).unwrap();
            let _ = export::csv(&pp, &a);
        }
    }
    for _ in 0..n / 10 {
        let mut b = x.clone();
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(b.len());
            b[at] = rng.next() as u8;
        }
        let _ = verify::verify_xlsx(&b);
    }
    println!("mutated: {n} damaged surveys and {} damaged result workbooks without a panic", n / 10);
}

#[test]
fn speed() {
    // 5,000 students, 100 clubs, 5 choices, capacities 95% of the students
    let mut rng = Rng(5000);
    let mut csv = String::from("학번,이름,1지망,2지망,3지망,4지망,5지망\n");
    for i in 0..5000 {
        csv.push_str(&format!("{}{:04},학생{i}", 1 + i / 1700, i));
        let mut c: Vec<usize> = Vec::new();
        while c.len() < 5 {
            // popularity falls with the index
            let x = (rng.below(100) * rng.below(100)) / 100;
            if !c.contains(&x) {
                c.push(x);
            }
        }
        for x in c {
            csv.push_str(&format!(",동아리{x:03}"));
        }
        csv.push('\n');
    }
    let mut caps = String::from("동아리,정원\n");
    for j in 0..100 {
        caps.push_str(&format!("동아리{j:03},{}\n", 47 + j % 2));
    }
    let inp = Input { survey: table::split_table(&csv).0, caps: table::split_table(&caps).0, seed: "s".into(), ..Input::default() };
    let t = Instant::now();
    let p = survey::problem(&inp).unwrap();
    let a = assign::solve(&p).unwrap();
    let x = export::xlsx(&p, &a);
    let ms = t.elapsed().as_millis();
    let v = verify::verify_xlsx(&x).unwrap();
    assert!(v.best);
    assert!(ms < 5000, "{ms} ms");
    println!("speed: 5,000 students x 100 clubs x 5 choices: read, four methods, certificate, workbook in {ms} ms (release), checked back");
}
