//! Offline differential evidence: a fixed 4,000-input sample with the answers of
//! Python's built-in codec (IDNA2003) and the `idna` package (IDNA2008),
//! produced by research/idnaguard/oracle_python.py. Rows marked with a class are
//! documented Python-side differences (FINDINGS.md); every other row must match.
mod common;

use idnaguard::{idna2003, idna2008};

#[test]
fn matches_python_except_documented_classes() {
    let (mut rows, mut equal, mut documented) = (0, 0, 0);
    for line in include_str!("data/python_oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "{line}");
        let input = common::unescape_braces(f[0]);
        let class = f[4];
        let want = |x: &str| {
            if x == "!ERR" {
                None
            } else {
                Some(x.to_string())
            }
        };
        let got03 = idna2003::to_ascii(&input, &idna2003::Config::LOOKUP)
            .ok()
            .map(|s| s.to_ascii_lowercase());
        let got08m = idna2008::to_ascii(&input, &idna2008::Config::MAPPED).ok();
        let got08s = idna2008::to_ascii(&input, &idna2008::Config::STRICT).ok();
        rows += 1;
        for (tag, got, exp) in [
            ("2003", got03, want(f[1])),
            ("2008m", got08m, want(f[2])),
            ("2008s", got08s, want(f[3])),
        ] {
            if got == exp {
                equal += 1;
            } else {
                assert!(
                    class
                        .split(',')
                        .any(|c| c.starts_with(&format!("{tag}:")) && !c.ends_with("UNEXPLAINED")),
                    "{input:?} {tag}: idnaguard {got:?}, Python {exp:?}, no documented class"
                );
                documented += 1;
            }
        }
    }
    assert_eq!(rows, 4000);
    eprintln!(
        "python oracle sample: {rows} inputs x 3, {equal} identical, {documented} documented differences"
    );
    assert!(documented < 40);
}

#[test]
fn detector_flags_every_python_browser_split() {
    // External ground truth: rows where Python's built-in codec accepts the
    // input and produces a different ASCII domain than the browser algorithm.
    // The detector must call every one of them DIVERGENT with a browser mismatch.
    use idnaguard::compare::{Verdict, compare};
    let mut splits = 0;
    for line in include_str!("data/python_oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let input = common::unescape_braces(f[0]);
        if f[1] == "!ERR" || f[4].contains("2003:") {
            continue;
        }
        let Ok(browser) = idnaguard::whatwg::domain_to_ascii(&input, false) else {
            continue;
        };
        if browser == f[1] {
            continue;
        }
        splits += 1;
        let r = compare(&input);
        assert_eq!(
            r.verdict,
            Verdict::Divergent,
            "{input:?}: browser {browser}, python {}",
            f[1]
        );
        assert!(r.browser_mismatch(), "{input:?}");
    }
    eprintln!("python/browser splits in the sample, all flagged: {splits}");
    assert!(splits >= 5, "{splits}");
}
