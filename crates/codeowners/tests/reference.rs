//! Oracle conformance: for every case in the generated corpus, this crate must
//! resolve the same owners as github.com/hmarr/codeowners (GitHub dialect) and
//! as codeowners-utils / the `ignore` engine (gitignore dialect).

mod corpus;

use codeowners::{Dialect, Ruleset};
use corpus::SUITES;

#[test]
fn matches_both_oracles() {
    let mut cases = 0usize;
    let mut divergent = 0usize;
    let mut gh_fail = 0usize;
    let mut gi_fail = 0usize;
    let mut first_fail = String::new();

    for suite in SUITES {
        let rs = Ruleset::parse(suite.text)
            .unwrap_or_else(|e| panic!("parse {} failed: {:?}", suite.label, e));
        for (path, exp_github, exp_gitignore) in suite.cases {
            cases += 1;
            if exp_github != exp_gitignore {
                divergent += 1;
            }
            let got_github = rs.owners_string(Dialect::GitHub, path);
            let got_gitignore = rs.owners_string(Dialect::Gitignore, path);
            if got_github != *exp_github {
                gh_fail += 1;
                if first_fail.is_empty() {
                    first_fail = format!(
                        "GitHub {}  path={:?}  got={:?} want={:?}\n{}",
                        suite.label, path, got_github, exp_github, suite.text
                    );
                }
            }
            if got_gitignore != *exp_gitignore {
                gi_fail += 1;
                if first_fail.is_empty() {
                    first_fail = format!(
                        "gitignore {}  path={:?}  got={:?} want={:?}\n{}",
                        suite.label, path, got_gitignore, exp_gitignore, suite.text
                    );
                }
            }
        }
    }

    if gh_fail != 0 || gi_fail != 0 {
        panic!(
            "oracle mismatch: github={} gitignore={} of {} cases\nfirst:\n{}",
            gh_fail, gi_fail, cases, first_fail
        );
    }
    println!(
        "oracle: owners == hmarr/codeowners (GitHub) and codeowners-utils (gitignore) on {} cases ({} dialect-divergent)",
        cases, divergent
    );
}

#[test]
fn divergence_matches_oracle_disagreement() {
    // The divergence flag must coincide with the two oracles disagreeing.
    let mut checked = 0usize;
    for suite in SUITES {
        let rs = Ruleset::parse(suite.text).unwrap();
        for (path, exp_github, exp_gitignore) in suite.cases {
            let flagged = rs.is_divergent(path);
            let oracle_disagrees = exp_github != exp_gitignore;
            assert_eq!(
                flagged, oracle_disagrees,
                "divergence flag {} != oracle {} for {} path={:?}",
                flagged, oracle_disagrees, suite.label, path
            );
            checked += 1;
        }
    }
    println!("divergence: flag <=> oracle disagreement on {} cases", checked);
}
