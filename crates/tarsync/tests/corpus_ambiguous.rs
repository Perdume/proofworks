//! Every minimized ambiguity witness is rejected with its rule.
use std::path::Path;
use tarsync::{gz, verify_with, Policy, Rule};

#[test]
fn ambiguity_corpus_is_rejected_with_the_right_rule() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/ambiguous");
    let index = std::fs::read_to_string(dir.join("INDEX.tsv")).unwrap();
    let (mut rules, mut witnesses) = (std::collections::BTreeSet::new(), 0);
    for line in index.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let (file, code, status) = (f[0], f[1], f[2]);
        let want = Rule::parse(code).unwrap_or_else(|| panic!("unknown rule {code}"));
        let mut a = std::fs::read(dir.join(file)).unwrap();
        if file.ends_with(".gz") {
            a = gz::gunzip(&a, 1 << 26).unwrap();
        }
        let got = verify_with(&a, Policy::AMBIGUITY_ONLY).map(|_| ()).map_err(|e| e.rule);
        assert_eq!(got, Err(want), "{file}");
        rules.insert(want);
        if status == "witness" {
            witnesses += 1;
        }
    }
    eprintln!("ambiguity corpus: {} rules covered, {witnesses} with a recorded reader split", rules.len());
    assert!(witnesses >= 24, "need at least 24 witnessed classes");
    // every ambiguity rule except the ones that cannot be hit without a
    // policy has a corpus entry
    for r in Rule::ALL.iter().filter(|r| !r.is_policy()) {
        assert!(rules.contains(r), "no corpus entry for {} {}", r.code(), r.name());
    }
}

/// The reproducers of FINDINGS.md get the verdict recorded in their index
/// (all but F3, which only differs in mtime, are rejected).
#[test]
fn finding_reproducers_get_their_recorded_verdict() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/findings");
    let index = std::fs::read_to_string(dir.join("INDEX.tsv")).unwrap();
    let mut n = 0;
    for line in index.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let a = std::fs::read(dir.join(f[0])).unwrap();
        let got = match verify_with(&a, Policy::AMBIGUITY_ONLY) {
            Ok(_) => "OK".to_string(),
            Err(e) => e.rule.code().to_string(),
        };
        assert_eq!(got, f[2], "{}", f[0]);
        n += 1;
    }
    assert!(n >= 8);
}
