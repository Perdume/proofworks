//! UTS #46 conformance against the official IdnaTestV2.txt (Unicode 18.0.0).
mod common;

use idnaguard::uts46::{self, Config, Error};

const DATA: &str = include_str!("data/IdnaTestV2.txt");

#[test]
fn idna_test_v2_strict_flags() {
    let (cases, skipped) = common::parse(DATA);
    let mut fails = Vec::new();
    let mut exact_codes = 0usize;
    let checks = cases.len() * 3;
    for c in &cases {
        let (u, ue) = uts46::to_unicode(&c.source, &Config::STRICT);
        let (an, ane) = uts46::to_ascii_lossy(&c.source, &Config::STRICT);
        let (at, ate) = uts46::to_ascii_lossy(&c.source, &Config::TRANSITIONAL);
        for (what, got, gote, exp, expe) in [
            ("toUnicode", &u, ue, &c.to_unicode, c.to_unicode_status),
            ("toAsciiN", &an, ane, &c.to_ascii_n, c.to_ascii_n_status),
            ("toAsciiT", &at, ate, &c.to_ascii_t, c.to_ascii_t_status),
        ] {
            if gote == expe {
                exact_codes += 1;
            }
            if got != exp || gote.is_empty() != expe.is_empty() {
                fails.push(format!(
                    "line {} {what}: {:?} -> {:?} {} expected {:?} {}",
                    c.line, c.source, got, gote, exp, expe
                ));
            }
        }
    }
    for f in fails.iter().take(40) {
        eprintln!("{f}");
    }
    eprintln!(
        "IdnaTestV2: {} cases ({} skipped: lone surrogates), {} checks, {} failures, exact status codes on {}/{}",
        cases.len(),
        skipped,
        checks,
        fails.len(),
        exact_codes,
        checks
    );
    assert!(fails.is_empty(), "{} conformance failures", fails.len());
}

#[test]
fn idna_test_v2_browser_flags() {
    // CheckHyphens, UseSTD3ASCIIRules and VerifyDnsLength off: drop V2, V3, U1, A4_1, A4_2.
    let off = [
        Error::HyphenAt3And4,
        Error::HyphenAtEdge,
        Error::Std3,
        Error::DomainLength,
        Error::LabelLength,
    ];
    let (cases, _) = common::parse(DATA);
    let mut fails = Vec::new();
    for c in &cases {
        let (u, ue) = uts46::to_unicode(&c.source, &Config::BROWSER);
        let (a, ae) = uts46::to_ascii_lossy(&c.source, &Config::BROWSER);
        let eu = common::without(c.to_unicode_status, &off);
        let ea = common::without(c.to_ascii_n_status, &off);
        if u != c.to_unicode || ue.is_empty() != eu.is_empty() {
            fails.push(format!(
                "line {} toUnicode {:?}: {:?} {} vs {:?} {}",
                c.line, c.source, u, ue, c.to_unicode, eu
            ));
        }
        if a != c.to_ascii_n || ae.is_empty() != ea.is_empty() {
            fails.push(format!(
                "line {} toASCII {:?}: {:?} {} vs {:?} {}",
                c.line, c.source, a, ae, c.to_ascii_n, ea
            ));
        }
    }
    for f in fails.iter().take(40) {
        eprintln!("{f}");
    }
    assert!(fails.is_empty(), "{} browser-profile failures", fails.len());
}

#[test]
#[ignore]
fn code_diff_report() {
    use std::collections::BTreeMap;
    let (cases, _) = common::parse(DATA);
    let mut groups: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for c in &cases {
        for (what, gote, expe) in [
            (
                "U",
                uts46::to_unicode(&c.source, &Config::STRICT).1,
                c.to_unicode_status,
            ),
            (
                "N",
                uts46::to_ascii_lossy(&c.source, &Config::STRICT).1,
                c.to_ascii_n_status,
            ),
            (
                "T",
                uts46::to_ascii_lossy(&c.source, &Config::TRANSITIONAL).1,
                c.to_ascii_t_status,
            ),
        ] {
            if gote != expe {
                let extra: Vec<_> = gote
                    .iter()
                    .filter(|e| !expe.contains(*e))
                    .map(|e| e.code())
                    .collect();
                let missing: Vec<_> = expe
                    .iter()
                    .filter(|e| !gote.contains(*e))
                    .map(|e| e.code())
                    .collect();
                let k = format!("{what} extra={extra:?} missing={missing:?}");
                let ent = groups.entry(k).or_insert((0, String::new()));
                ent.0 += 1;
                if ent.1.is_empty() {
                    ent.1 = format!("line {} {:?} got {} exp {}", c.line, c.source, gote, expe);
                }
            }
        }
    }
    for (k, (n, ex)) in &groups {
        eprintln!("{n:5} {k}  e.g. {ex}");
    }
}

#[test]
fn wpt_url_idna_test_v2() {
    // web-platform-tests url/resources/IdnaTestV2.json: what `new URL()` must
    // produce for a host (URL Standard domain parser, beStrict = false).
    let mut n = 0;
    let mut fails = Vec::new();
    for line in include_str!("data/wpt_IdnaTestV2.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let (input, output) = line.split_once('\t').unwrap();
        let input = common::unescape_braces(input);
        // The WPT harness cannot feed "" through `new URL()` and skips it; the
        // generator's expectation for it is not a browser result.
        if input.is_empty() {
            continue;
        }
        n += 1;
        let want = if output == "!FAIL" {
            None
        } else {
            Some(common::unescape_braces(output))
        };
        let got = idnaguard::whatwg::domain_to_ascii(&input, false).ok();
        if got != want {
            fails.push(format!("{input:?}: got {got:?}, WPT expects {want:?}"));
        }
    }
    for f in fails.iter().take(20) {
        eprintln!("{f}");
    }
    assert!(n > 2500, "{n}");
    assert!(fails.is_empty(), "{} of {n} WPT cases differ", fails.len());
}
