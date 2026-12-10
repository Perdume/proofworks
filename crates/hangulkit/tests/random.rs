//! Seeded random differential corpus: es-hangul's own answers for random inputs to every
//! function (tests/data/random.jsonl, research/hangulkit/random_corpus.mjs, seed 1).
//! `HANGULKIT_CORPUS=<file>` checks another corpus (verify-full: a fresh, larger one).

mod common;

#[test]
fn es_hangul_random_corpus() {
    let (name, data) = match std::env::var("HANGULKIT_CORPUS") {
        Ok(p) => ("fresh", std::fs::read_to_string(p).expect("read corpus")),
        Err(_) => ("random", include_str!("data/random.jsonl").to_string()),
    };
    let mut t = common::Tally::default();
    for line in data.lines().filter(|l| !l.is_empty()) {
        t.record(line);
    }
    println!("{}", t.summary(name));
    t.dump(name);
    assert!(t.total >= 8000, "corpus too small: {}", t.total);
    assert!(t.failures.is_empty(), "{} mismatches:\n{}", t.failures.len(), t.failures.join("\n"));
}
