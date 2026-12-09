//! Oracle conformance for license satisfaction: for every (expression, approved
//! licenses) case, this crate must agree with npm spdx-satisfies v6.0.1 on the
//! result (and on whether the oracle throws).

mod satisfies_corpus;

use satisfies_corpus::CASES;

#[test]
fn matches_spdx_satisfies() {
    let mut n = 0usize;
    let mut valid = 0usize;
    let mut satisfied = 0usize;
    let mut fails = 0usize;
    let mut first = String::new();

    for c in CASES {
        n += 1;
        match spdx::satisfies(c.expr, c.licenses) {
            Ok(got) => {
                valid += 1;
                if got {
                    satisfied += 1;
                }
                if !c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!(
                            "THROW expr={:?} licenses={:?} got=Ok({}) want=throw",
                            c.expr, c.licenses, got
                        );
                    }
                } else if got != c.result {
                    fails += 1;
                    if first.is_empty() {
                        first = format!(
                            "RESULT expr={:?} licenses={:?} got={} want={}",
                            c.expr, c.licenses, got, c.result
                        );
                    }
                }
            }
            Err(_) => {
                if c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!(
                            "THROW expr={:?} licenses={:?} got=Err want=Ok({})",
                            c.expr, c.licenses, c.result
                        );
                    }
                }
            }
        }
    }

    if fails != 0 {
        panic!("spdx-satisfies mismatch: {} of {} cases\nfirst: {}", fails, n, first);
    }
    println!(
        "satisfies: {} cases ({} valid, {} satisfied) match npm spdx-satisfies v6.0.1 exactly (0 mismatch)",
        n, valid, satisfied
    );
}

#[test]
fn documented_satisfaction_holds() {
    assert_eq!(spdx::satisfies("MIT", &["ISC", "MIT"]), Ok(true));
    assert_eq!(spdx::satisfies("MIT", &["ISC", "Apache-2.0"]), Ok(false));
    assert_eq!(spdx::satisfies("Apache-2.0 AND MIT", &["MIT", "Apache-2.0"]), Ok(true));
    // GPL version ranges.
    assert_eq!(spdx::satisfies("GPL-3.0", &["GPL-2.0-or-later"]), Ok(true));
    assert_eq!(spdx::satisfies("GPL-2.0", &["GPL-3.0-or-later"]), Ok(false));
    assert_eq!(spdx::satisfies("AGPL-3.0", &["AGPL-3.0-only"]), Ok(true));
    // Exceptions must match.
    assert_eq!(
        spdx::satisfies("GPL-2.0 WITH Classpath-exception-2.0", &["GPL-2.0"]),
        Ok(false)
    );
    // Approved licenses must be simple; invalid input throws.
    assert!(spdx::satisfies("MIT", &["MIT OR ISC"]).is_err());
    assert!(spdx::satisfies("not-a-license", &["MIT"]).is_err());
    println!("documented: satisfaction semantics hold");
}
