//! Every call es-hangul 2.4.0's own test suite makes, with es-hangul's answer
//! (tests/data/spec-cases.jsonl, recorded by research/hangulkit/capture_spec.mjs).

mod common;

#[test]
fn es_hangul_spec_cases() {
    let data = include_str!("data/spec-cases.jsonl");
    let mut t = common::Tally::default();
    for line in data.lines().filter(|l| !l.is_empty()) {
        t.record(line);
    }
    println!("{}", t.summary("spec"));
    t.dump("spec");
    assert!(t.total > 900, "spec corpus too small: {}", t.total);
    assert!(t.failures.is_empty(), "{} mismatches:\n{}", t.failures.len(), t.failures.join("\n"));
}
