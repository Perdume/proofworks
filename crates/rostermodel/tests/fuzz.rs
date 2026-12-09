//! Hostile input: mutated model and roster JSON, garbage solver bits, models built in code
//! with out-of-range fields. Nothing panics; every accepted model encodes, checks and reads
//! back from its own JSON unchanged.

mod common;

use common::*;
use rostermodel::json::{self, Value};
use rostermodel::{Days, Kind, Model, Roster, Rule, capacity, check, decode, encode};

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
    "\"work\"",
    "\"off\"",
    "\"all\"",
    "\"N\"",
    "\"cover\"",
    "\"fair\"",
    "\"weekend\"",
    "1.5",
    "\\u0000",
    "\u{feff}",
    "가",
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
    seeds.push(std::fs::read_to_string(format!("{}/tests/data/p13.json", env!("CARGO_MANIFEST_DIR"))).unwrap());
    let (mut accepted, mut rejected, mut rosters) = (0u64, 0u64, 0u64);
    for i in 0..100_000u64 {
        let seed = &seeds[(i % seeds.len() as u64) as usize];
        let text = mutate(&mut rng, seed);
        match Model::from_json(&text) {
            Err(_) => rejected += 1,
            Ok(m) => {
                accepted += 1;
                assert_eq!(Model::from_json(&m.to_json()).as_ref(), Ok(&m), "round trip of an accepted mutant");
                let cells = m.people.len() * m.days as usize * m.shifts.len();
                if cells <= 4_000 && i % 4 == 0 {
                    let (w, dec) = encode(&m).unwrap();
                    let bits: Vec<bool> = (0..w.num_vars).map(|_| rng.chance(1, 2)).collect();
                    let _ = decode(&dec, &bits);
                    let r = random_roster(&mut rng, &m);
                    let rep = check(&m, &r).unwrap();
                    let _ = rep.to_json(&m);
                    let _ = capacity(&m).unwrap();
                    // A roster's own JSON reads back; mutated roster JSON never panics.
                    let rj = r.to_json(&m);
                    assert_eq!(Roster::from_json(&m, &rj).as_ref(), Ok(&r));
                    let _ = Roster::from_json(&m, &mutate(&mut rng, &rj));
                    rosters += 1;
                }
            }
        }
    }
    println!(
        "fuzz: 100,000 mutated model JSON ({accepted} accepted, {rejected} rejected), {rosters} encoded, checked and round-tripped, no panic"
    );
}

#[test]
fn bad_models_in_code() {
    let mut rng = Rng::new(9);
    let base = random_model(&mut rng, SMALL);
    let mut bad = Vec::new();
    let mut m = base.clone();
    m.days = 0;
    bad.push(m);
    let mut m = base.clone();
    m.first_weekday = 9;
    bad.push(m);
    let mut m = base.clone();
    m.people[0].history.push(60);
    bad.push(m);
    let mut m = base.clone();
    m.people[0].cannot = 1 << 63;
    bad.push(m);
    let mut m = base.clone();
    m.holidays = vec![m.days + 1];
    bad.push(m);
    let rule = |kind| Rule { kind, weight: None, label: None, people: None, grade: None };
    for kind in [
        Kind::Cover { shifts: 0, min: 0, max: None, days: Days::All },
        Kind::Cover { shifts: 1, min: 3, max: Some(2), days: Days::All },
        Kind::Count { shifts: 1, min: 0, max: None, days: Days::List(vec![2, 1]) },
        Kind::Forbid { pattern: vec![] },
        Kind::Request { who: 99, day: 1, shifts: 1, want: true },
        Kind::Request { who: 0, day: 0, shifts: 1, want: true },
        Kind::RestAfter { shifts: 1, rest: 2, rest_days: 0 },
        Kind::MaxRun { shifts: 1 << 40, max: 1 },
    ] {
        let mut m = base.clone();
        m.rules.push(rule(kind));
        bad.push(m);
    }
    let mut m = base.clone();
    m.rules.push(Rule { people: Some(vec![50]), ..rule(Kind::Fair { shifts: 1, days: Days::All }) });
    bad.push(m);
    let r = Roster::new(base.people.len(), base.days, 0);
    for m in &bad {
        assert!(m.validate().is_err());
        assert!(encode(m).is_err());
        assert!(capacity(m).is_err());
        if m.people.len() == base.people.len() && m.days == base.days {
            assert!(check(m, &r).is_err());
        }
    }
    // A roster of the wrong size, or with a shift that does not exist.
    assert!(check(&base, &Roster::new(base.people.len() + 1, base.days, 0)).is_err());
    assert!(check(&base, &Roster::new(base.people.len(), base.days, 63)).is_err());
    println!("fuzz: {} invalid models built in code rejected by validate, encode, capacity and check", bad.len());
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
        0 => Value::Int(rng.below(8) as i64),
        1 => Value::Int(-(rng.below(3) as i64) - 1),
        2 => Value::Int([31, 62, 400, 401, 4_294_967_295, i64::MAX][rng.below(6) as usize]),
        3 => json::s(["D", "E", "N", "O", "work", "off", "all", "X", ""][rng.below(9) as usize]),
        4 => json::s(
            ["cover", "forbid", "max_run", "rest_after", "count", "request", "fair", "weekend", "holidays", "sat"]
                [rng.below(10) as usize],
        ),
        5 => Value::Null,
        6 => Value::Bool(rng.chance(1, 2)),
        7 => Value::Arr((0..rng.below(4)).map(|_| Value::Int(rng.range(0, 40) as i64)).collect()),
        _ => Value::Arr(vec![json::s("N"), json::s("D")]),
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
        }
        Value::Obj(m) => {
            for i in 0..m.len() {
                if *k == 0 && rng.chance(1, 3) {
                    m.remove(i);
                    return true;
                }
                if mutate_node(rng, &mut m[i].1, k) {
                    return true;
                }
            }
        }
        _ => {}
    }
    false
}

#[test]
fn mutated_values() {
    let mut rng = Rng::new(777);
    let (mut accepted, mut encoded) = (0u64, 0u64);
    for i in 0..60_000u64 {
        let shape = if i % 2 == 0 { SMALL } else { MEDIUM };
        let mut v = random_model(&mut rng, shape).to_value();
        for _ in 0..rng.range(1, 3) {
            let mut k = rng.below(count_nodes(&v) as u64) as usize;
            mutate_node(&mut rng, &mut v, &mut k);
        }
        let Ok(m) = Model::from_value(&v) else { continue };
        accepted += 1;
        assert_eq!(Model::from_json(&m.to_json()).as_ref(), Ok(&m));
        if m.people.len() * m.days as usize * m.shifts.len() <= 4_000 {
            let (w, dec) = encode(&m).unwrap();
            let bits: Vec<bool> = (0..w.num_vars).map(|_| rng.chance(1, 2)).collect();
            let _ = decode(&dec, &bits);
            let r = random_roster(&mut rng, &m);
            check(&m, &r).unwrap();
            capacity(&m).unwrap();
            encoded += 1;
        }
    }
    println!("fuzz: 60,000 structurally mutated models ({accepted} accepted, {encoded} encoded and checked), no panic");
}
