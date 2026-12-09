//! Oracle conformance: for every expression in the generated corpus, this crate
//! must agree with npm spdx-expression-parse v5.0.0 on validity and, when valid,
//! on the canonical AST.

mod corpus;

use corpus::CASES;

#[test]
fn matches_spdx_expression_parse() {
    let mut n = 0usize;
    let mut valid = 0usize;
    let mut fails = 0usize;
    let mut first = String::new();

    for c in CASES {
        n += 1;
        match spdx::parse(c.input) {
            Ok(e) => {
                valid += 1;
                let got = e.canonical();
                if !c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!("VALIDITY input={:?} got=valid({:?}) want=invalid", c.input, got);
                    }
                } else if got != c.ast {
                    fails += 1;
                    if first.is_empty() {
                        first = format!("AST input={:?}\n  got ={:?}\n  want={:?}", c.input, got, c.ast);
                    }
                }
            }
            Err(_) => {
                if c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!("VALIDITY input={:?} got=invalid want=valid ({:?})", c.input, c.ast);
                    }
                }
            }
        }
    }

    if fails != 0 {
        panic!("spdx-expression-parse mismatch: {} of {} cases\nfirst: {}", fails, n, first);
    }
    println!(
        "oracle: {} expressions ({} valid) match npm spdx-expression-parse v5.0.0 exactly (0 mismatch)",
        n, valid
    );
}

#[test]
fn documented_examples_hold() {
    // Case rules: operators case-insensitive, license ids case-sensitive.
    assert!(spdx::is_valid("MIT or Apache-2.0"));
    assert!(!spdx::is_valid("mit OR Apache-2.0"));

    // Precedence: AND binds tighter than OR; parens are structural only.
    assert_eq!(
        spdx::canonical("MIT OR Apache-2.0 AND BSD-3-Clause").unwrap(),
        "(or MIT (and Apache-2.0 BSD-3-Clause))"
    );
    assert_eq!(
        spdx::canonical("(MIT OR Apache-2.0) AND BSD-3-Clause").unwrap(),
        "(and (or MIT Apache-2.0) BSD-3-Clause)"
    );
    assert_eq!(spdx::canonical("(MIT)").unwrap(), "MIT");

    // `+` operator and the "no space before +" rule.
    assert!(spdx::is_valid("GPL-2.0+"));
    assert!(!spdx::is_valid("GPL-2.0 +"));

    // WITH binds an exception id only.
    assert_eq!(
        spdx::canonical("GPL-2.0 WITH Classpath-exception-2.0").unwrap(),
        "(GPL-2.0 WITH Classpath-exception-2.0)"
    );
    assert!(!spdx::is_valid("GPL-2.0 WITH MIT"));

    // References.
    assert!(spdx::is_valid("LicenseRef-23"));
    assert_eq!(
        spdx::canonical("DocumentRef-spdx-tool-1.2:LicenseRef-MIT-Style-2").unwrap(),
        "DocumentRef-spdx-tool-1.2:LicenseRef-MIT-Style-2"
    );
    assert!(!spdx::is_valid("LicenseRef-x+")); // a reference cannot take `+`

    // NOASSERTION / NONE are not valid expression-parse input.
    assert!(!spdx::is_valid("NOASSERTION"));

    println!("documented: SPDX expression rules hold");
}
