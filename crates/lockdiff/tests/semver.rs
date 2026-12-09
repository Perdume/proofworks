//! lockdiff's version questions against node-semver 7.8.6 (bundled in npm
//! 12.2.3): `semver.compare`, `semver.diff` and `semver.satisfies(b, '^' + a)`
//! for 8,852 version pairs taken from real lockfile changes and node-semver's
//! own diff tests (tests/data/semver.tsv, research/lockdiff/semver.js).

use std::cmp::Ordering;

#[test]
fn matches_node_semver() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/semver.tsv");
    let text = std::fs::read_to_string(path).unwrap();
    let mut n = 0;
    let mut bad = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "bad line {line:?}");
        let (a, b) = (f[0], f[1]);
        n += 1;
        if f[2] == "invalid" {
            if let Some(c) = lockdiff::level::compare(a, b) {
                bad.push(format!(
                    "{a:?} {b:?}: node-semver rejects a version, lockdiff compares {c:?}"
                ));
            }
            continue;
        }
        let want = match f[2] {
            "-1" => Ordering::Less,
            "0" => Ordering::Equal,
            "1" => Ordering::Greater,
            x => panic!("cmp {x:?}"),
        };
        let got = lockdiff::level::compare(a, b);
        if got != Some(want) {
            bad.push(format!(
                "compare({a:?}, {b:?}): node-semver {want:?}, lockdiff {got:?}"
            ));
        }
        let got = lockdiff::level::diff(a, b)
            .map(|l| l.name())
            .unwrap_or("null");
        if got != f[3] {
            bad.push(format!(
                "diff({a:?}, {b:?}): node-semver {}, lockdiff {got}",
                f[3]
            ));
        }
        let got = !lockdiff::level::leaves_caret(a, b);
        if got.to_string() != f[4] {
            bad.push(format!(
                "satisfies({b:?}, ^{a:?}): node-semver {}, lockdiff {got}",
                f[4]
            ));
        }
    }
    assert!(n > 8000, "only {n} pairs");
    assert!(
        bad.is_empty(),
        "{} of {n} pairs differ:\n{}",
        bad.len(),
        bad[..bad.len().min(30)].join("\n")
    );
    println!("semver: {n}/{n} pairs identical to node-semver");
}
