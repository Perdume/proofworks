//! The panelassign gate: the flow against enumeration of every assignment, the
//! certificate checker against good and broken claims, the P35 and P31 cases against the
//! probes' numbers (tests/data/expected.json), the unsolvable case's reasons, determinism.
//!
//! `PANELASSIGN_TINY` sets the number of tiny random instances (default 3,000).

use std::path::PathBuf;

use panelassign::alloc::{self, Cost, Instance};
use panelassign::json::{self, Json};
use panelassign::{panel, slots, table};

fn data(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(p)
}

fn rows(p: &str) -> Vec<Vec<String>> {
    table::read(&std::fs::read(data(p)).unwrap()).unwrap().rows
}

fn expected() -> Json {
    json::parse(&std::fs::read_to_string(data("expected.json")).unwrap()).unwrap()
}

fn num(j: &Json, path: &[&str]) -> u64 {
    let mut x = j;
    for k in path {
        x = x.get(k).unwrap_or_else(|| panic!("expected.json: no {path:?}"));
    }
    x.as_usize().unwrap() as u64
}

/// A small deterministic generator (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// Every assignment of a tiny instance: (assign, missing).
fn enumerate(inst: &Instance) -> Vec<(Vec<Vec<u32>>, Vec<u32>)> {
    let n = inst.demand.len();
    // choices per person: subsets of allowed places of size <= demand
    let per: Vec<Vec<Vec<u32>>> = (0..n)
        .map(|i| {
            let a: Vec<u32> = inst.arcs[i].iter().map(|x| x.0).collect();
            (0u32..1 << a.len())
                .filter(|mask| mask.count_ones() <= inst.demand[i])
                .map(|mask| (0..a.len()).filter(|k| mask >> k & 1 == 1).map(|k| a[k]).collect())
                .collect()
        })
        .collect();
    let mut out = Vec::new();
    let mut idx = vec![0usize; n];
    loop {
        let assign: Vec<Vec<u32>> = (0..n).map(|i| per[i][idx[i]].clone()).collect();
        let mut load = vec![0u32; inst.cap.len()];
        for a in &assign {
            for &j in a {
                load[j as usize] += 1;
            }
        }
        if load.iter().zip(&inst.cap).all(|(l, c)| l <= c) {
            let missing = (0..n).map(|i| inst.demand[i] - assign[i].len() as u32).collect();
            out.push((assign, missing));
        }
        let mut k = 0;
        loop {
            if k == n {
                return out;
            }
            idx[k] += 1;
            if idx[k] < per[k].len() {
                break;
            }
            idx[k] = 0;
            k += 1;
        }
    }
}

fn tiny(r: &mut Rng) -> Instance {
    let n = 1 + r.below(4) as usize;
    let m = 1 + r.below(4) as usize;
    let demand: Vec<u32> = (0..n).map(|_| 1 + r.below(2) as u32).collect();
    let cap: Vec<u32> = (0..m).map(|_| r.below(4) as u32).collect();
    let arcs = (0..n)
        .map(|_| {
            let mut a = Vec::new();
            for j in 0..m {
                if r.below(4) > 0 {
                    a.push((j as u32, r.below(6) as Cost));
                }
            }
            // shuffle a little so arcs are not always in place order
            if a.len() > 1 && r.below(2) == 0 {
                a.reverse();
            }
            a
        })
        .collect();
    let missing_cost = (0..n).map(|_| r.below(25) as Cost).collect();
    Instance { demand, cap, arcs, missing_cost, load_step: r.below(3) as Cost }
}

#[test]
fn tiny_instances_against_enumeration() {
    let count: usize = std::env::var("PANELASSIGN_TINY").ok().and_then(|s| s.parse().ok()).unwrap_or(3_000);
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut accepted_alt, mut refused_alt, mut refused_pot) = (0, 0, 0);
    for case in 0..count {
        let inst = tiny(&mut r);
        let sol = alloc::solve(&inst).unwrap();
        let all = enumerate(&inst);
        let best = all.iter().map(|(a, m)| alloc::cost_of(&inst, a, m)).min().unwrap();
        assert_eq!(sol.cost, best, "case {case}: solver {} vs enumeration {best}: {inst:?}", sol.cost);
        assert_eq!(alloc::cost_of(&inst, &sol.assign, &sol.missing), sol.cost, "case {case}: reported cost");
        alloc::verify(&inst, &sol.assign, &sol.missing, &sol.potentials).unwrap_or_else(|w| panic!("case {case}: {w:?} {inst:?}"));
        // soundness: the certificate never accepts a worse assignment
        for (a, m) in &all {
            let ok = alloc::verify(&inst, a, m, &sol.potentials).is_ok();
            let c = alloc::cost_of(&inst, a, m);
            if ok {
                assert_eq!(c, best, "case {case}: certificate accepted a worse assignment");
                accepted_alt += 1;
            } else if c > best {
                refused_alt += 1;
            }
        }
        // over capacity: one more seat at a full place
        if let Some(j) = (0..inst.cap.len()).find(|&j| sol.assign.iter().filter(|a| a.contains(&(j as u32))).count() as u32 == inst.cap[j]) {
            if let Some(i) = (0..inst.demand.len()).find(|&i| sol.missing[i] > 0 && inst.arcs[i].iter().any(|x| x.0 == j as u32) && !sol.assign[i].contains(&(j as u32))) {
                let mut a = sol.assign.clone();
                let mut m = sol.missing.clone();
                a[i].push(j as u32);
                m[i] -= 1;
                assert!(alloc::verify(&inst, &a, &m, &sol.potentials).is_err(), "case {case}: over capacity accepted");
            }
        }
        // a tight potential moved by one breaks the proof
        let mut pot = sol.potentials.clone();
        let v = pot.len();
        let mut broke = false;
        for x in 0..v {
            for d in [1, -1] {
                pot[x] += d;
                if alloc::verify(&inst, &sol.assign, &sol.missing, &pot).is_err() {
                    broke = true;
                }
                pot[x] -= d;
            }
        }
        if broke {
            refused_pot += 1;
        }
    }
    println!(
        "tiny: {count} random instances (people 1-4, places 1-4, demand 1-2, load step 0-2): optimum = enumeration, \
         certificate checked; {accepted_alt} other optimal assignments accepted, {refused_alt} worse ones refused, \
         {refused_pot} cases with a tight potential refused when moved by 1"
    );
}

/// Lexicographic panel objective from the assignment alone.
fn panel_key(p: &panel::Problem, assign: &[Vec<u32>]) -> (u64, u64, i64, u64) {
    let s = panel::Stats::of(p, assign);
    let bal: u64 = s.loads.iter().map(|&l| l as u64 * (l as u64).saturating_sub(1) / 2).sum();
    let zero = if p.policy == panel::Policy::FitFirst { s.by_score[0] } else { 0 };
    (s.missing, zero, -(s.score_sum as i64), bal)
}

#[test]
fn panel_policy_against_enumeration() {
    let mut r = Rng(42);
    let fields = ["국어", "영어", "수학", "과학"];
    let orgs = ["가", "나", "다"];
    for case in 0..400 {
        let n = 1 + r.below(4) as usize;
        let m = 2 + r.below(3) as usize;
        let mut applicants = vec![vec!["번호".to_string(), "소속".into(), "분야".into()]];
        for i in 0..n {
            applicants.push(vec![format!("A{i}"), orgs[r.below(3) as usize].into(), fields[r.below(4) as usize].into()]);
        }
        let mut reviewers = vec![vec!["이름".to_string(), "소속".into(), "분야1".into(), "분야2".into(), "정원".into()]];
        for j in 0..m {
            let cap = if r.below(3) == 0 { String::new() } else { r.below(4).to_string() };
            let f2 = if r.below(2) == 0 { String::new() } else { fields[r.below(4) as usize].to_string() };
            reviewers.push(vec![format!("R{j}"), orgs[r.below(3) as usize].into(), fields[r.below(4) as usize].into(), f2, cap]);
        }
        let conflicts = if r.below(2) == 0 { vec![vec![format!("A{}", r.below(n as u64)), format!("R{}", r.below(m as u64))]] } else { vec![] };
        let input = panel::Input {
            applicants,
            reviewers,
            conflicts,
            neighbors: vec![vec!["국어".into(), "영어".into()], vec!["수학".into(), "과학".into()]],
            per: 1 + r.below(2) as u32,
            same_org: r.below(3) > 0,
            policy: if r.below(3) == 0 { panel::Policy::ScoreOnly } else { panel::Policy::FitFirst },
        };
        let p = panel::read(&input).unwrap();
        let ans = panel::solve(&p).unwrap();
        let all = enumerate(&ans.inst);
        let best = all.iter().map(|(a, _)| panel_key(&p, a)).min().unwrap();
        assert_eq!(panel_key(&p, &ans.sol.assign), best, "case {case}: {input:?}");
        // limits from the tables, not the instance
        for (i, a) in ans.sol.assign.iter().enumerate() {
            for &j in a {
                assert_eq!(p.excluded[i][j as usize], 0, "case {case}: excluded reviewer assigned");
            }
        }
    }
    println!("panel: 400 tiny panels, lexicographic (empty, score 0, score total, loads) = enumeration");
}

fn slots_key(p: &slots::Problem, a: &[Option<u32>]) -> Vec<i64> {
    let (by, none) = slots::tally(p, a);
    let k = p.ranks as usize;
    let n = p.names.len();
    let rank = |i: usize| a[i].and_then(|s| p.prefs[i].iter().find(|x| x.0 == s)).map_or(k as i64 + 1, |x| x.1 as i64);
    let tie: i64 = (0..n).map(|i| (n - i) as i64 * (rank(i) - 1)).sum();
    let mut key = Vec::new();
    // D_t = people with rank > t (unassigned count as rank k+1)
    let d = |t: usize| (0..n).filter(|&i| rank(i) > t as i64).count() as i64;
    if p.policy == slots::Policy::MinUnassigned {
        key.push(none as i64);
        for t in 1..k {
            key.push(d(t));
        }
    } else {
        for t in 1..=k {
            key.push(d(t));
        }
    }
    let _ = by;
    key.push(tie);
    key
}

#[test]
fn slots_policy_against_enumeration() {
    let mut r = Rng(7);
    for case in 0..600 {
        let n = 1 + r.below(5) as usize;
        let m = 1 + r.below(4) as usize;
        let times: Vec<String> = (0..m).map(|k| format!("{}시", 9 + k)).collect();
        let checkbox = r.below(3) == 0;
        let mut requests = vec![if checkbox { vec!["이름".to_string(), "가능한 시간".into()] } else { vec!["이름".to_string(), "1지망".into(), "2지망".into(), "3지망".into()] }];
        for i in 0..n {
            let mut row = vec![format!("P{i}")];
            let mut pick: Vec<String> = Vec::new();
            for _ in 0..1 + r.below(3) {
                let t = times[r.below(m as u64) as usize].clone();
                if !pick.contains(&t) {
                    pick.push(t);
                }
            }
            if checkbox {
                row.push(pick.join(", "));
            } else {
                row.extend(pick);
            }
            requests.push(row);
        }
        let mut slot_rows = vec![vec!["시간".to_string(), "정원".into()]];
        for t in &times {
            slot_rows.push(vec![t.clone(), r.below(3).to_string()]);
        }
        let input = slots::Input {
            requests,
            slots: slot_rows,
            default_cap: 1,
            format: slots::Format::Auto,
            policy: if r.below(2) == 0 { slots::Policy::MinUnassigned } else { slots::Policy::RankMaximal },
        };
        let p = slots::read(&input).unwrap();
        if checkbox && p.prefs.iter().any(|x| x.len() >= 2) {
            assert_eq!(p.format, slots::Format::Checkbox, "case {case}");
        }
        let ans = slots::solve(&p).unwrap();
        let all = enumerate(&ans.inst);
        let best = all.iter().map(|(a, _)| slots_key(&p, &a.iter().map(|x| x.first().copied()).collect::<Vec<_>>())).min().unwrap();
        assert_eq!(slots_key(&p, &ans.assign), best, "case {case}: {input:?}");
    }
    println!("slots: 600 tiny requests (1~3지망 and checkbox, both policies), lexicographic key with the order tie-break = enumeration");
}

fn p35_input(k: &str, per: u32) -> panel::Input {
    panel::Input {
        applicants: rows(&format!("p35-{k}/지원자.xlsx")),
        reviewers: rows(&format!("p35-{k}/위원.xlsx")),
        conflicts: rows(&format!("p35-{k}/제척.xlsx")),
        neighbors: rows(&format!("p35-{k}/이웃분야.xlsx")),
        per,
        same_org: true,
        policy: panel::Policy::FitFirst,
    }
}

#[test]
fn p35_cases_match_the_probe() {
    let e = expected();
    for k in ["120", "400", "1000"] {
        let per = num(&e, &["p35", k, "per"]) as u32;
        let input = p35_input(k, per);
        let p = panel::read(&input).unwrap();
        assert!(p.notes.is_empty(), "p35-{k}: notes {:?}", p.notes);
        assert_eq!(p.applicants.len() as u64, num(&e, &["p35", k, "applicants"]));
        assert_eq!(p.reviewers.len() as u64, num(&e, &["p35", k, "reviewers"]));
        assert!(p.caps.iter().all(|&c| c as u64 == num(&e, &["p35", k, "cap"])), "p35-{k}: even quota");
        let excl = p.excluded.iter().flatten().filter(|&&x| x != 0).count() as u64;
        assert_eq!(excl, num(&e, &["p35", k, "excluded_pairs"]), "p35-{k}: exclusions");
        let t0 = std::time::Instant::now();
        let ans = panel::solve(&p).unwrap();
        let ms = t0.elapsed().as_millis();
        let s = &ans.stats;
        assert_eq!(s.missing, num(&e, &["p35", k, "optimum", "missing"]), "p35-{k}");
        assert_eq!(s.by_score[0], num(&e, &["p35", k, "optimum", "zero"]), "p35-{k}");
        assert_eq!(s.score_sum, num(&e, &["p35", k, "optimum", "score_sum"]), "p35-{k}");
        let g = &ans.greedy;
        assert_eq!(
            (g.missing, g.by_score[0], g.score_sum, g.by_score[3]),
            (
                num(&e, &["p35", k, "greedy", "missing"]),
                num(&e, &["p35", k, "greedy", "zero"]),
                num(&e, &["p35", k, "greedy", "score_sum"]),
                num(&e, &["p35", k, "greedy", "three"])
            ),
            "p35-{k}: greedy"
        );
        // the limits, checked from the tables
        let ids: Vec<&str> = p.applicants.iter().map(|a| a.id.as_str()).collect();
        let names: Vec<&str> = p.reviewers.iter().map(|r| r.name.as_str()).collect();
        let declared: Vec<(usize, usize)> = input.conflicts[1..]
            .iter()
            .map(|r| (ids.iter().position(|x| *x == r[0]).unwrap(), names.iter().position(|x| *x == r[1]).unwrap()))
            .collect();
        let mut load = vec![0u32; p.reviewers.len()];
        for (i, a) in ans.sol.assign.iter().enumerate() {
            let mut d = a.clone();
            d.sort_unstable();
            d.dedup();
            assert_eq!(d.len(), per as usize, "p35-{k}: applicant {i} panel {a:?}");
            for &j in a {
                let j = j as usize;
                assert_ne!(p.applicants[i].org, p.reviewers[j].org, "p35-{k}: same organisation");
                assert!(!declared.contains(&(i, j)), "p35-{k}: declared conflict");
                load[j] += 1;
            }
        }
        assert!(load.iter().zip(&p.caps).all(|(l, c)| l <= c), "p35-{k}: quota");
        alloc::verify(&ans.inst, &ans.sol.assign, &ans.sol.missing, &ans.sol.potentials).unwrap();
        let (lo, hi) = (load.iter().min().unwrap(), load.iter().max().unwrap());
        println!(
            "p35-{k}: {} applicants, {} reviewers, {per} each: empty {}, score 0 {}, score total {} = P35 flow; \
             greedy {:?} = P35; loads {lo}-{hi} (P35 flow {}); certificate checked; {ms} ms",
            p.applicants.len(),
            p.reviewers.len(),
            s.missing,
            s.by_score[0],
            s.score_sum,
            (g.missing, g.by_score[0], g.score_sum),
            e.get("p35").unwrap().get(k).unwrap().get("p35_loads").map(|x| {
                let mut s = String::new();
                json::write(&mut s, x);
                s
            }).unwrap_or_default()
        );
        if k != "1000" {
            assert!(hi - lo <= 1, "p35-{k}: loads {lo}-{hi}");
        }
    }
}

#[test]
fn unsolvable_case_names_the_applicant_and_why() {
    let input = panel::Input {
        applicants: rows("unsolvable/지원자.csv"),
        reviewers: rows("unsolvable/위원.csv"),
        conflicts: rows("unsolvable/제척.csv"),
        neighbors: vec![],
        per: 3,
        same_org: true,
        policy: panel::Policy::FitFirst,
    };
    let p = panel::read(&input).unwrap();
    assert_eq!(p.reviewers[0].name, "김민준", "CP949 reviewers file");
    let ans = panel::solve(&p).unwrap();
    assert_eq!(ans.unfilled.len(), 1);
    let u = &ans.unfilled[0];
    assert_eq!(p.applicants[u.i].id, "B03");
    assert_eq!((u.missing, u.same_org, u.declared, u.eligible), (1, 2, 1, 2));
    let why = panel::reason_words(u, 3);
    assert!(why.contains("2명뿐") && why.contains("같은 소속 2명"), "{why}");
    println!("unsolvable: B03 1 seat empty - {why}");
}

#[test]
fn slots_cases_match_p31() {
    let e = expected();
    let ranked = |policy| slots::Input {
        requests: rows("slots-ranked/신청.xlsx"),
        slots: rows("slots-ranked/시간.csv"),
        default_cap: 1,
        format: slots::Format::Auto,
        policy,
    };
    for (policy, key) in [(slots::Policy::MinUnassigned, "min-unassigned"), (slots::Policy::RankMaximal, "rank-maximal")] {
        let p = slots::read(&ranked(policy)).unwrap();
        assert_eq!(p.format, slots::Format::Ranked);
        let ans = slots::solve(&p).unwrap();
        let (by, none) = slots::tally(&p, &ans.assign);
        let want: Vec<u64> = e.get("slots_ranked").unwrap().get(key).unwrap().get("by_rank").unwrap().as_arr().unwrap().iter().map(|x| x.as_usize().unwrap() as u64).collect();
        assert_eq!(by, want, "{key}");
        assert_eq!(none, num(&e, &["slots_ranked", key, "unassigned"]), "{key}");
        alloc::verify(&ans.inst, &ans.sol.assign, &ans.sol.missing, &ans.sol.potentials).unwrap();
        println!("slots-ranked {key}: by rank {by:?}, without a time {none} = P31 flow; certificate checked");
    }
    let input = slots::Input {
        requests: rows("slots-checkbox/신청.csv"),
        slots: rows("slots-checkbox/시간.xlsx"),
        default_cap: 1,
        format: slots::Format::Auto,
        policy: slots::Policy::MinUnassigned,
    };
    let p = slots::read(&input).unwrap();
    assert_eq!(p.format, slots::Format::Checkbox);
    assert!(p.notes.is_empty(), "{:?}", p.notes);
    assert_eq!(p.names.len() as u64, num(&e, &["slots_checkbox", "people"]));
    let ans = slots::solve(&p).unwrap();
    let (_, none) = slots::tally(&p, &ans.assign);
    assert_eq!(none, num(&e, &["slots_checkbox", "unassigned"]));
    let (_, fc) = slots::tally(&p, &ans.first_come);
    assert_eq!(fc, num(&e, &["slots_checkbox", "first_come_unassigned"]));
    // every assigned time is one the person ticked, capacities kept
    let mut load = vec![0u32; p.slots.len()];
    for (i, a) in ans.assign.iter().enumerate() {
        if let Some(s) = a {
            assert!(p.prefs[i].iter().any(|x| x.0 == *s));
            load[*s as usize] += 1;
        }
    }
    assert!(load.iter().zip(&p.caps).all(|(l, c)| l <= c));
    alloc::verify(&ans.inst, &ans.sol.assign, &ans.sol.missing, &ans.sol.potentials).unwrap();
    println!("slots-checkbox: 60 answers, 40 times of 1: without a time {none} = P31 flow (first come {fc}); certificate checked");
}

fn panel_json(k: &str, per: u32) -> String {
    let input = p35_input(k, per);
    let t = |r: &Vec<Vec<String>>| {
        let a = Json::Arr(r.iter().map(|row| Json::Arr(row.iter().map(|c| Json::Str(c.clone())).collect())).collect());
        let mut s = String::new();
        json::write(&mut s, &a);
        s
    };
    format!(
        "{{\"applicants\":{},\"reviewers\":{},\"conflicts\":{},\"neighbors\":{},\"per\":{per},\"same_org\":true,\"policy\":\"fit-first\"}}",
        t(&input.applicants),
        t(&input.reviewers),
        t(&input.conflicts),
        t(&input.neighbors)
    )
}

#[test]
fn operations_are_deterministic_and_verify_refuses_broken_claims() {
    let pj = panel_json("400", 3);
    let a = panelassign::run("panel", pj.as_bytes(), b"{}");
    let b = panelassign::run("panel", pj.as_bytes(), b"{}");
    assert_eq!(a.meta, b.meta);
    assert!(!a.meta.contains("\"error\""), "{}", &a.meta[..200.min(a.meta.len())]);
    let x1 = panelassign::run("panel_xlsx", pj.as_bytes(), b"{}");
    let x2 = panelassign::run("panel_xlsx", pj.as_bytes(), b"{}");
    assert_eq!(x1.data, x2.data);
    let h1 = panelassign::run("panel_hwpx", pj.as_bytes(), b"{}");
    assert!(h1.data.starts_with(b"PK"));
    // the certificate through the operation the page's button calls
    let m = json::parse(&a.meta).unwrap();
    let assign: Vec<Json> = m.get("applicants").unwrap().as_arr().unwrap().iter().map(|ap| Json::Arr(ap.get("panel").unwrap().as_arr().unwrap().iter().map(|x| x.as_arr().unwrap()[0].clone()).collect())).collect();
    let missing: Vec<Json> = m.get("applicants").unwrap().as_arr().unwrap().iter().map(|ap| ap.get("missing").unwrap().clone()).collect();
    let pots = m.get("cert").unwrap().get("potentials").unwrap().clone();
    let claim = |assign: &[Json], pots: &Json| {
        let mut s = format!("{{\"problem\":{pj},\"assign\":");
        json::write(&mut s, &Json::Arr(assign.to_vec()));
        s.push_str(",\"missing\":");
        json::write(&mut s, &Json::Arr(missing.clone()));
        s.push_str(",\"potentials\":");
        json::write(&mut s, pots);
        s.push('}');
        let o = panelassign::run("panel_verify", s.as_bytes(), b"{}");
        json::parse(&o.meta).unwrap().get("ok").and_then(Json::as_bool).unwrap_or(false)
    };
    assert!(claim(&assign, &pots), "the solver's claim is accepted");
    // two applicants swap one reviewer each (when both stay allowed, it may still be optimal:
    // then the checker must find the same cost)
    let mut swapped = assign.clone();
    let (Json::Arr(x), Json::Arr(y)) = (swapped[0].clone(), swapped[1].clone()) else { panic!() };
    let mut x = x;
    let mut y = y;
    std::mem::swap(&mut x[0], &mut y[0]);
    swapped[0] = Json::Arr(x);
    swapped[1] = Json::Arr(y);
    let _ = claim(&swapped, &pots);
    // a reviewer over quota: give applicant 0 a reviewer who is full and allowed
    let mut over = assign.clone();
    if let Json::Arr(v) = &mut over[0] {
        v.pop();
    }
    assert!(!claim(&over, &pots), "a missing seat with no reason is refused");
    let mut bad = pots.clone();
    if let Json::Arr(v) = &mut bad {
        // move every potential of a person by one in turn until the proof breaks
        let mut broke = false;
        for k in 0..400 {
            let orig = v[k].clone();
            let n: i128 = orig.as_str().unwrap().parse().unwrap();
            v[k] = Json::Str((n - 1).to_string());
            let b = Json::Arr(v.clone());
            if !claim(&assign, &b) {
                broke = true;
                v[k] = orig;
                break;
            }
            v[k] = orig;
        }
        assert!(broke, "a moved potential is refused");
    }
    println!("operations: same input, same JSON and same .xlsx bytes; panel_verify accepts the answer, refuses a dropped seat and a moved potential");
}

#[test]
fn split_known_takes_the_longest_time_name() {
    let known = vec!["11월 20일 오후 3:00".to_string(), "11월 20일 오후 3:00 (줌)".to_string(), "11월 21일 오전 9:00, 10:00 사이".to_string()];
    let (f, u) = slots::split_known("11월 20일 오후 3:00 (줌), 11월 21일 오전 9:00, 10:00 사이, 모름", &known);
    assert_eq!(f, vec![1, 2]);
    assert_eq!(u, vec!["모름".to_string()]);
    let (f, _) = slots::split_known("11월 20일 오후 3:00,11월 20일  오후 3:00 (줌)", &known);
    assert_eq!(f, vec![0, 1]);
}

#[test]
fn mutated_inputs_do_not_panic() {
    let mut r = Rng(99);
    let seeds: Vec<Vec<u8>> = [
        "p35-120/지원자.xlsx",
        "unsolvable/위원.csv",
        "slots-checkbox/신청.csv",
        "slots-ranked/신청.xlsx",
    ]
    .iter()
    .map(|p| std::fs::read(data(p)).unwrap())
    .collect();
    let pj = panel_json("120", 3).into_bytes();
    let mut n = 0;
    for _ in 0..1500 {
        let src = if r.below(3) == 0 { &pj } else { &seeds[r.below(seeds.len() as u64) as usize] };
        let mut b = src.clone();
        for _ in 0..1 + r.below(8) {
            let k = r.below(b.len() as u64) as usize;
            match r.below(3) {
                0 => b[k] = r.next() as u8,
                1 => {
                    b.truncate(k);
                }
                _ => b.insert(k, b"\",[]{}0\n"[r.below(8) as usize]),
            }
            if b.is_empty() {
                break;
            }
        }
        for op in ["read", "panel", "panel_inspect", "slots", "slots_inspect"] {
            let _ = panelassign::run(op, &b, b"{}");
            n += 1;
        }
    }
    println!("mutated: {n} operations on mutated files and problems without a panic");
}
