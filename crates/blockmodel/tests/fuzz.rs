//! Hostile input: mutated model and plan JSON, garbage solver bits, plans with indices out
//! of range, models built in code that break the reader's guarantees. Nothing panics;
//! every accepted model reads back from its own JSON unchanged, encodes, checks and bounds.

mod common;

use blockmodel::json::{self, Value};
use blockmodel::{Model, Plan, Rule, Section, bound, check, decode, encode};
use common::*;

const TOKENS: &[&str] = &[
    "\"",
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "-1",
    "0",
    "4294967296",
    "99999999999999999999",
    "null",
    "true",
    "false",
    "\"A\"",
    "\"apart\"",
    "\"rooms\"",
    "\"sections\"",
    "\"per_block\"",
    "\"min\"",
    "\"max\"",
    "1.5",
    "\\u0000",
    "\u{feff}",
    "물리학",
];

fn mutate(rng: &mut Rng, seed: &str) -> String {
    let mut b = seed.as_bytes().to_vec();
    for _ in 0..rng.range(1, 4) {
        if b.is_empty() {
            break;
        }
        let at = rng.below(b.len() as u64) as usize;
        match rng.below(5) {
            0 => b[at] = rng.below(128) as u8,
            1 => {
                b.remove(at);
            }
            2 => {
                let t = TOKENS[rng.below(TOKENS.len() as u64) as usize].as_bytes();
                b.splice(at..at, t.iter().copied());
            }
            3 => {
                let end = (at + rng.range(1, 40) as usize).min(b.len());
                let chunk = b[at..end].to_vec();
                let to = rng.below(b.len() as u64) as usize;
                b.splice(to..to, chunk);
            }
            _ => {
                let end = (at + rng.range(1, 20) as usize).min(b.len());
                b.drain(at..end);
            }
        }
    }
    String::from_utf8_lossy(&b).into_owned()
}

#[test]
fn mutated_json() {
    let mut rng = Rng::new(4242);
    let mut seeds: Vec<String> = (0..40).map(|_| random_model(&mut rng, MEDIUM).to_json()).collect();
    seeds.push(school(7, 30, 6, 5).to_json());
    let (mut accepted, mut rejected, mut deep) = (0u64, 0u64, 0u64);
    for i in 0..60_000u64 {
        let seed = &seeds[(i % seeds.len() as u64) as usize];
        let text = mutate(&mut rng, seed);
        let m = match Model::from_json(&text) {
            Err(_) => {
                rejected += 1;
                continue;
            }
            Ok(m) => m,
        };
        accepted += 1;
        assert_eq!(Model::from_json(&m.to_json()).as_ref(), Ok(&m), "round trip of an accepted mutant");
        if i % 4 != 0 {
            continue;
        }
        let (w, dec) = encode(&m).unwrap();
        let bits: Vec<bool> = (0..w.num_vars).map(|_| rng.chance(1, 2)).collect();
        if let Ok(p) = decode(&dec, &bits) {
            let _ = check(&m, &p).unwrap();
        }
        let (p, _) = random_plan(&mut rng, &m, &dec);
        let rep = check(&m, &p).unwrap();
        let _ = blockmodel::json::to_string(&rep.to_value());
        let b = bound(&m).unwrap();
        let _ = b.to_value(&m);
        // A plan's own JSON reads back; mutated plan JSON never panics.
        let pj = p.to_json(&m);
        assert_eq!(Plan::from_json(&m, &pj).as_ref(), Ok(&p));
        let _ = Plan::from_json(&m, &mutate(&mut rng, &pj));
        deep += 1;
    }
    println!(
        "fuzz: 60,000 mutated model JSON ({accepted} accepted, {rejected} rejected), {deep} encoded, decoded from random bits, checked, bounded and round-tripped, no panic"
    );
}

fn count_nodes(v: &Value) -> usize {
    1 + match v {
        Value::Arr(a) => a.iter().map(count_nodes).sum(),
        Value::Obj(m) => m.iter().map(|(_, x)| count_nodes(x)).sum(),
        _ => 0,
    }
}

fn random_leaf(rng: &mut Rng) -> Value {
    match rng.below(9) {
        0 => Value::Int(rng.below(6) as i64),
        1 => Value::Int(-(rng.below(3) as i64) - 1),
        2 => Value::Int([28, 100_000, 100_001, 4_294_967_295, i64::MAX][rng.below(5) as usize]),
        3 => json::s(["A", "B", "C", "", " ", "물리학", "화학", "1", "2"][rng.below(9) as usize]),
        4 => json::s(["apart", "sections", "min", "max", "per_block", "kind", "3학점"][rng.below(7) as usize]),
        5 => Value::Null,
        6 => Value::Bool(rng.chance(1, 2)),
        7 => Value::Arr(
            (0..rng.below(4)).map(|_| json::s(["A", "B", "물리학", "화학"][rng.below(4) as usize])).collect(),
        ),
        _ => json::obj([("min", Value::Int(rng.below(4) as i64)), ("max", Value::Int(rng.below(4) as i64))]),
    }
}

/// Replace, drop or duplicate the `k`-th node (pre-order).
fn mutate_node(rng: &mut Rng, v: &mut Value, k: &mut usize) -> bool {
    if *k == 0 {
        *v = random_leaf(rng);
        return true;
    }
    *k -= 1;
    match v {
        Value::Arr(a) => {
            for i in 0..a.len() {
                if *k == 0 && rng.chance(1, 3) {
                    if rng.chance(1, 2) {
                        a.remove(i);
                    } else {
                        let x = a[i].clone();
                        a.insert(i, x);
                    }
                    return true;
                }
                if mutate_node(rng, &mut a[i], k) {
                    return true;
                }
            }
            false
        }
        Value::Obj(m) => {
            for i in 0..m.len() {
                if *k == 0 && rng.chance(1, 4) {
                    m.remove(i);
                    return true;
                }
                if mutate_node(rng, &mut m[i].1, k) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// Mutations of the parsed tree: almost all stay valid JSON, so many more reach the
/// model's own checks (and get past them) than byte mutations do.
#[test]
fn mutated_trees() {
    let mut rng = Rng::new(777);
    let seeds: Vec<Value> = (0..40).map(|_| random_model(&mut rng, MEDIUM).to_value()).collect();
    let (mut accepted, mut rejected) = (0u64, 0u64);
    for i in 0..40_000u64 {
        let mut v = seeds[(i % seeds.len() as u64) as usize].clone();
        for _ in 0..rng.range(1, 3) {
            let mut k = rng.below(count_nodes(&v) as u64) as usize;
            mutate_node(&mut rng, &mut v, &mut k);
        }
        match Model::from_value(&v) {
            Err(e) => {
                assert!(!e.msg.is_empty());
                rejected += 1;
            }
            Ok(m) => {
                accepted += 1;
                assert_eq!(Model::from_json(&m.to_json()).as_ref(), Ok(&m), "round trip of an accepted mutant");
                if i % 4 == 0 {
                    let (_, dec) = encode(&m).unwrap();
                    let (p, _) = random_plan(&mut rng, &m, &dec);
                    let _ = check(&m, &p).unwrap();
                    let _ = bound(&m).unwrap();
                }
            }
        }
    }
    println!("fuzz: 40,000 mutated model trees ({accepted} accepted, {rejected} rejected), no panic");
    assert!(accepted > 1000 && rejected > 10_000);
}

#[test]
fn plans_out_of_range() {
    let mut rng = Rng::new(99);
    for _ in 0..2000 {
        let m = random_model(&mut rng, SMALL);
        let (_, dec) = encode(&m).unwrap();
        let (mut p, _) = random_plan(&mut rng, &m, &dec);
        let big =
            |rng: &mut Rng| if rng.chance(1, 2) { rng.below(5) as usize } else { usize::MAX - rng.below(3) as usize };
        for _ in 0..rng.range(1, 3) {
            p.sections.push(Section {
                course: big(&mut rng),
                block: big(&mut rng),
                teacher: if rng.chance(1, 2) { Some(big(&mut rng)) } else { None },
                students: (0..rng.below(3)).map(|_| big(&mut rng)).collect(),
            });
            p.dropped.push((big(&mut rng), big(&mut rng)));
        }
        let rep = check(&m, &p).unwrap();
        assert!(!rep.feasible() || p.sections.iter().all(|s| s.course < m.courses.len()));
    }
    println!("fuzz: 2,000 plans with sections, teachers, students and drops out of range checked, no panic");
}

#[test]
fn bad_models_in_code() {
    let mut rng = Rng::new(9);
    let base = loop {
        let m = random_model(&mut rng, SMALL);
        if !m.teachers.is_empty() && m.students.iter().any(|s| !s.courses.is_empty()) && m.courses.len() >= 2 {
            break m;
        }
    };
    let mut bad: Vec<Model> = Vec::new();
    let edit = |f: &dyn Fn(&mut Model)| {
        let mut m = base.clone();
        f(&mut m);
        m
    };
    bad.push(edit(&|m| m.blocks.clear()));
    bad.push(edit(&|m| m.blocks[0].id = String::from(" ")));
    bad.push(edit(&|m| {
        let b = m.blocks[0].clone();
        m.blocks.push(b);
    }));
    bad.push(edit(&|m| m.courses[0].blocks.clear()));
    bad.push(edit(&|m| m.courses[0].blocks.push(99)));
    bad.push(edit(&|m| m.courses[0].blocks = vec![0, 0]));
    bad.push(edit(&|m| m.courses[0].kind = String::from("다른 종류")));
    bad.push(edit(&|m| m.courses[0].min = 0));
    bad.push(edit(&|m| {
        m.courses[0].min = 3;
        m.courses[0].max = Some(2);
    }));
    bad.push(edit(&|m| m.courses[0].min_sections = m.courses[0].max_sections + 1));
    bad.push(edit(&|m| m.courses[0].per_block = m.courses[0].max_sections + 1));
    bad.push(edit(&|m| {
        m.courses[0].max_sections = 2;
        m.courses[0].per_block = 0;
    }));
    bad.push(edit(&|m| m.courses[1].id = m.courses[0].id.clone()));
    bad.push(edit(&|m| m.teachers[0].courses.push(99)));
    bad.push(edit(&|m| m.teachers[0].courses = vec![1, 0]));
    bad.push(edit(&|m| m.teachers[0].max = Some(u32::MAX)));
    bad.push(edit(&|m| m.teachers[0].blocks.clear()));
    bad.push(edit(&|m| m.teachers[0].blocks.push(99)));
    bad.push(edit(&|m| m.teachers[0].blocks.insert(0, 1)));
    bad.push(edit(&|m| {
        let t = m.teachers[0].clone();
        m.teachers.push(t);
    }));
    bad.push(edit(&|m| {
        let s = m.students.iter().position(|s| !s.courses.is_empty()).unwrap();
        let c = m.students[s].courses[0];
        m.students[s].courses.push(c);
    }));
    bad.push(edit(&|m| m.students[0].courses.push(99)));
    bad.push(edit(&|m| m.students[0].courses = vec![0; 65]));
    bad.push(edit(&|m| {
        let s = m.students[0].clone();
        m.students.push(s);
    }));
    bad.push(edit(&|m| m.rules.push(Rule::Apart(vec![0]))));
    bad.push(edit(&|m| m.rules.push(Rule::Apart(vec![0, 99]))));
    bad.push(edit(&|m| m.rules.push(Rule::Apart(vec![1, 0]))));
    let lab = |courses: Vec<usize>, rooms: u32, name: &str| Rule::Rooms { name: String::from(name), courses, rooms };
    bad.push(edit(&|m| m.rules.push(lab(vec![], 1, "과학실"))));
    bad.push(edit(&|m| m.rules.push(lab(vec![0, 99], 1, "과학실"))));
    bad.push(edit(&|m| m.rules.push(lab(vec![1, 0], 1, "과학실"))));
    bad.push(edit(&|m| m.rules.push(lab(vec![0], 0, "과학실"))));
    bad.push(edit(&|m| m.rules.push(lab(vec![0], 100_001, "과학실"))));
    bad.push(edit(&|m| m.rules.push(lab(vec![0], 1, " "))));
    assert!(base.validate().is_ok());
    for (i, m) in bad.iter().enumerate() {
        assert!(m.validate().is_err(), "bad model {i} passes validate");
        assert!(encode(m).is_err(), "bad model {i}");
        assert!(check(m, &Plan::default()).is_err(), "bad model {i}");
        assert!(bound(m).is_err(), "bad model {i}");
    }
    println!("fuzz: {} invalid models built in code rejected by validate, encode, check and bound", bad.len());
}
