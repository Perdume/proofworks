//! Corpus oracle: the detector must flag exactly the percent-encoded strings
//! Go, Python and Node decode differently, as recorded in research/round22.

use pctguard::{hazards, is_divergent, Hazard};

mod oracle;

struct Case {
    input: &'static [u8],
    hazards: &'static [Hazard],
}

const CASES: &[Case] = &[
    Case { input: b"a%20b", hazards: &[] },
    Case { input: b"a+b", hazards: &[Hazard::PlusChar] },
    Case { input: b"%2", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"%", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"%gg", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"%2G", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"%E2%82%AC", hazards: &[] },
    Case { input: b"%ff", hazards: &[Hazard::InvalidUtf8] },
    Case { input: b"%C0%80", hazards: &[Hazard::InvalidUtf8] },
    Case { input: b"100%", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"%%20", hazards: &[Hazard::MalformedPercent] },
    Case { input: b"a%2fb", hazards: &[] },
    Case { input: b"%2e%2e%2f", hazards: &[] },
    Case { input: b"abc", hazards: &[] },
    Case { input: b"%41", hazards: &[] },
];

#[test]
fn detector_matches_recorded_divergence() {
    let mut divergent = 0;
    for c in CASES {
        assert_eq!(hazards(c.input), c.hazards.to_vec(), "hazards for {:?}", c.input);
        let want = !c.hazards.is_empty();
        assert_eq!(is_divergent(c.input), want, "is_divergent {:?}", c.input);
        if want {
            divergent += 1;
        }
    }
    assert_eq!(divergent, 9, "expected 9 divergent corpus cases");
    println!("detector: flags exactly the 9/15 percent-encoded strings Go/Python/Node decode differently");
}

/// CASES are exactly the recorded oracle inputs, and a case carries hazards iff
/// the reference decoders disagree on it. tests/oracle.rs is derived from the
/// Go / Python / Node outputs and re-derived by `make verify-full`.
#[test]
fn cases_match_recorded_oracle() {
    assert_eq!(CASES.len(), oracle::ORACLE.len(), "case count vs oracle");
    for (c, &(input, divergent)) in CASES.iter().zip(oracle::ORACLE) {
        assert_eq!(c.input, input, "case order vs oracle");
        assert_eq!(!c.hazards.is_empty(), divergent, "oracle divergence for {:?}", input);
    }
    println!("oracle: {} cases match the recorded Go/Python/Node divergence", CASES.len());
}
