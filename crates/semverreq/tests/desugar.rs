//! Oracle conformance for the printing and ordering API: `Range`'s `Display`
//! must equal node-semver's `new Range(r).range`, `Version`'s `Display` its
//! `new SemVer(v).version`, `Ord` its `compare`, and a max-by-`Ord` over the
//! satisfying versions its `maxSatisfying` (first of equals wins, as in node).
//! Corpus: tests/data/desugar.tsv, written by research/round27/ver/desugar.js.

use semverreq::{Range, Version};
use std::cmp::Ordering;

const DATA: &str = include_str!("data/desugar.tsv");

/// node's maxSatisfying: the first version that tests true and is greater
/// than every earlier satisfying version.
fn max_satisfying<'a>(range: &Range, pool: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(&str, Version)> = None;
    for &s in pool {
        let Some(v) = Version::parse(s) else { continue };
        if !range.test(&v) {
            continue;
        }
        if best.as_ref().is_none_or(|(_, b)| b < &v) {
            best = Some((s, v));
        }
    }
    best.map(|(s, _)| s)
}

#[test]
fn matches_node_semver_printing_and_ordering() {
    let (mut r, mut v, mut c, mut m) = (0usize, 0usize, 0usize, 0usize);
    let mut fails: Vec<String> = Vec::new();
    for line in DATA.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "R" => {
                r += 1;
                let got = Range::parse(f[1]).map(|x| x.to_string());
                let want = (f[2] == "1").then(|| f[3].to_string());
                if got != want {
                    fails.push(format!("range {:?}: got {got:?}, node {want:?}", f[1]));
                }
            }
            "V" => {
                v += 1;
                let got = Version::parse(f[1]).map(|x| x.to_string());
                let want = (f[2] == "1").then(|| f[3].to_string());
                if got != want {
                    fails.push(format!("version {:?}: got {got:?}, node {want:?}", f[1]));
                }
            }
            "C" => {
                c += 1;
                let (Some(a), Some(b)) = (Version::parse(f[1]), Version::parse(f[2])) else {
                    fails.push(format!("compare {:?} {:?}: a version does not parse", f[1], f[2]));
                    continue;
                };
                let want = match f[3] {
                    "-1" => Ordering::Less,
                    "0" => Ordering::Equal,
                    _ => Ordering::Greater,
                };
                if a.cmp(&b) != want {
                    fails.push(format!("compare {:?} {:?}: got {:?}, node {want:?}", f[1], f[2], a.cmp(&b)));
                }
            }
            "M" => {
                m += 1;
                let range = Range::parse(f[1]).expect("M rows only carry valid ranges");
                let got = max_satisfying(&range, &f[3..]);
                let want = (f[2] != "-").then_some(f[2]);
                if got != want {
                    fails.push(format!("maxSatisfying {:?}: got {got:?}, node {want:?}", f[1]));
                }
            }
            other => panic!("bad row kind {other:?}"),
        }
    }
    if !fails.is_empty() {
        panic!("{} mismatches with node-semver, first 20:\n{}", fails.len(), fails[..fails.len().min(400)].join("\n"));
    }
    println!(
        "documented: Display/Ord == node-semver on {r} desugared ranges, {v} printed versions, {c} comparisons, {m} maxSatisfying"
    );
}

/// Components near and above 2^53 and u64::MAX: no overflow panic (tests run
/// with overflow checks), and node's verdicts.
#[test]
fn huge_components_do_not_overflow() {
    for r in ["^18446744073709551615", "~18446744073709551615.1", ">18446744073709551615.x", "<=1.18446744073709551615.x",
        "1.2 - 18446744073709551615", "1 - 18446744073709551615.x", "^0.0.18446744073709551615", "^9007199254740991.0.0"]
    {
        assert!(Range::parse(r).is_none(), "{r} must be invalid, as in node");
    }
    assert_eq!(Range::parse("^9007199254740990").unwrap().to_string(), ">=9007199254740990.0.0 <9007199254740991.0.0-0");
}
