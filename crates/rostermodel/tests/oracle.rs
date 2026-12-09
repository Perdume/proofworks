//! The checker against an independent Python checker written from the README
//! (research/rostermodel/oracle.py), on a committed corpus of 400 random models with a random
//! roster each; `ROSTERMODEL_ORACLE=FILE` runs a fresh corpus instead (make verify-full).

use rostermodel::json::{self, Value};
use rostermodel::{Model, Roster, score};

fn run(path: &str) -> usize {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        let v = json::parse(line).unwrap();
        let m = Model::from_value(v.get("model").unwrap()).unwrap_or_else(|e| panic!("line {}: {e}", i + 1));
        let r = Roster::from_value(&m, v.get("roster").unwrap()).unwrap();
        let want = match (v.get("hard"), v.get("cost")) {
            (Some(Value::Int(h)), Some(Value::Int(c))) => (*h as u64, *c as u64),
            _ => panic!("line {}: no hard/cost", i + 1),
        };
        assert_eq!(score(&m, &r).unwrap(), want, "line {}: {line}", i + 1);
        n += 1;
    }
    n
}

#[test]
fn committed_corpus() {
    let n = run(&format!("{}/tests/data/oracle-400.jsonl", env!("CARGO_MANIFEST_DIR")));
    assert_eq!(n, 400);
    println!("oracle: {n} committed cases, hard units and cost equal to the Python checker");
}

#[test]
fn fresh_corpus() {
    let Ok(path) = std::env::var("ROSTERMODEL_ORACLE") else { return };
    let n = run(&path);
    println!("oracle: {n} fresh cases from {path}, hard units and cost equal to the Python checker");
}
