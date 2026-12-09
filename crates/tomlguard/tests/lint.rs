//! The lint against its corpus and the recorded parser runs.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{canonical, crate_dir};
use tomlguard::{Rule, Value, Version, lint, parse};

struct Row {
    parser: String,
    verdict: String,
    detail: String,
}

fn record() -> BTreeMap<String, Vec<Row>> {
    let text = std::fs::read_to_string(crate_dir().join("tests/data/oracle_record.tsv")).unwrap();
    let mut m: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        m.entry(f[0].to_string()).or_default().push(Row { parser: f[1].into(), verdict: f[2].into(), detail: f[3].into() });
    }
    m
}

fn corpus() -> BTreeMap<String, String> {
    let dir = crate_dir().join("tests/data/lint");
    let mut m = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        m.insert(p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap());
    }
    m
}

/// `big-integer-03.toml` -> Some(BigInteger); `clean-01` / `agree-*` -> None.
fn file_rule(name: &str) -> Option<Rule> {
    let stem = name.strip_suffix(".toml").unwrap();
    let base = &stem[..stem.rfind('-').unwrap()];
    if base == "clean" || base.starts_with("agree-") {
        return None;
    }
    Some(Rule::from_code(base).unwrap_or_else(|| panic!("{name}: no rule {base}")))
}

#[test]
fn findings_match_the_corpus() {
    let mut n = 0;
    for (name, text) in corpus() {
        let got: BTreeSet<Rule> = lint(&text).unwrap().into_iter().map(|f| f.rule).collect();
        let want: BTreeSet<Rule> = file_rule(&name).into_iter().collect();
        assert_eq!(got, want, "{name}");
        n += 1;
    }
    // Every rule has at least one example.
    let covered: BTreeSet<Rule> = corpus().keys().filter_map(|n| file_rule(n)).collect();
    assert_eq!(covered.len(), Rule::ALL.len());
    println!("lint: {n} corpus files, each with exactly its rule's findings");
}

#[test]
fn claims_match_the_record() {
    let rec = record();
    let docs = corpus();
    assert_eq!(rec.keys().collect::<Vec<_>>(), docs.keys().collect::<Vec<_>>(), "record and corpus list different files");
    let mut by_rule: BTreeMap<Option<Rule>, BTreeSet<String>> = BTreeMap::new();
    let mut rows = 0;
    for (name, rs) in &rec {
        // The record's reference value is today's tomlguard value.
        let t = parse(&docs[name], Version::V1_1).unwrap();
        let r = rs.iter().find(|r| r.parser == "tomlguard").unwrap();
        assert_eq!(r.verdict, "ref");
        assert_eq!(r.detail, canonical(&Value::Table(t)), "{name}: record is stale");
        let entry = by_rule.entry(file_rule(name)).or_default();
        for r in rs.iter().filter(|r| r.parser != "tomlguard") {
            rows += 1;
            assert!(["same", "differs", "rejects"].contains(&r.verdict.as_str()), "{name}: {}", r.verdict);
            if r.verdict != "same" {
                entry.insert(r.parser.clone());
            }
        }
    }
    for rule in Rule::ALL {
        let got = by_rule.get(&Some(rule)).cloned().unwrap_or_default();
        let want: BTreeSet<String> = rule.read_differently_by().iter().map(|s| s.to_string()).collect();
        assert_eq!(got, want, "{}: read_differently_by() does not match the record", rule.code());
        assert!(!got.is_empty(), "{}: no recorded divergence", rule.code());
    }
    // Clean documents and the candidate hazards that no parser trips over:
    // only the TOML 0.5 parser (uiri/toml) reads any of them differently.
    let quiet = by_rule.get(&None).cloned().unwrap_or_default();
    assert!(quiet.iter().all(|p| p == "pytoml"), "{quiet:?}");
    println!("lint: {} rules, claims match {rows} recorded parser runs", Rule::ALL.len());
}
