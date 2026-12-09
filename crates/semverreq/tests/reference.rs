//! Oracle conformance: for every (version, range) in the generated corpus, this
//! crate must agree with node-semver on range validity and on satisfaction.

mod corpus;

use corpus::CASES;
use semverreq::{satisfies, valid_range};

#[test]
fn matches_node_semver() {
    let mut n = 0usize;
    let mut sat_count = 0usize;
    let mut valid_fail = 0usize;
    let mut sat_fail = 0usize;
    let mut first = String::new();

    for c in CASES {
        n += 1;
        if c.sat {
            sat_count += 1;
        }
        let got_valid = valid_range(c.range);
        if got_valid != c.valid {
            valid_fail += 1;
            if first.is_empty() {
                first = format!(
                    "VALID range={:?}  got={} want={}",
                    c.range, got_valid, c.valid
                );
            }
        }
        // satisfies is false for an invalid range in both this crate and node.
        let got_sat = satisfies(c.v, c.range);
        if got_sat != c.sat {
            sat_fail += 1;
            if first.is_empty() {
                first = format!(
                    "SAT v={:?} range={:?}  got={} want={}",
                    c.v, c.range, got_sat, c.sat
                );
            }
        }
    }

    if valid_fail != 0 || sat_fail != 0 {
        panic!(
            "node-semver mismatch: valid={} sat={} of {} cases\nfirst: {}",
            valid_fail, sat_fail, n, first
        );
    }
    println!(
        "oracle: valid_range + satisfies == node-semver on {} cases ({} satisfied)",
        n, sat_count
    );
}
