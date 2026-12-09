//! Corpus oracle: the detector must flag exactly the integer strings that Go,
//! Python, Node and C parse differently, as recorded in research/round19.

use numguard::{hazards, is_divergent, Hazard};

mod oracle;

struct Case {
    input: &'static str,
    hazards: &'static [Hazard],
}

const CASES: &[Case] = &[
    Case { input: "10", hazards: &[] },
    Case { input: " 10", hazards: &[Hazard::Whitespace] },
    Case { input: "10 ", hazards: &[Hazard::Whitespace] },
    Case { input: " 10 ", hazards: &[Hazard::Whitespace] },
    Case { input: "+10", hazards: &[] },
    Case { input: "-10", hazards: &[] },
    Case { input: "010", hazards: &[Hazard::LeadingZeroOctal] },
    Case { input: "0x10", hazards: &[Hazard::RadixPrefix] },
    Case { input: "0X1F", hazards: &[Hazard::RadixPrefix] },
    Case { input: "0o17", hazards: &[Hazard::RadixPrefix] },
    Case { input: "0b101", hazards: &[Hazard::RadixPrefix] },
    Case { input: "1_000", hazards: &[Hazard::Underscore] },
    Case { input: "10abc", hazards: &[Hazard::TrailingGarbage] },
    Case { input: "0xg", hazards: &[Hazard::RadixPrefix] },
    Case { input: "abc", hazards: &[] },
    Case { input: "", hazards: &[Hazard::Empty] },
    Case { input: "9999999999999999999999", hazards: &[Hazard::Overflow] },
    Case { input: "-0", hazards: &[] },
    Case { input: "  -5  ", hazards: &[Hazard::Whitespace] },
    Case { input: "１２３", hazards: &[Hazard::NonAsciiDigit] }, // fullwidth digits
    Case { input: "١٢٣", hazards: &[Hazard::NonAsciiDigit] },    // Arabic-Indic digits
    Case { input: "0000", hazards: &[] },
];

#[test]
fn detector_matches_recorded_divergence() {
    let mut divergent = 0;
    for c in CASES {
        assert_eq!(
            hazards(c.input.as_bytes()),
            c.hazards.to_vec(),
            "hazards for {:?}",
            c.input
        );
        let want = !c.hazards.is_empty();
        assert_eq!(is_divergent(c.input.as_bytes()), want, "is_divergent {:?}", c.input);
        if want {
            divergent += 1;
        }
    }
    assert_eq!(divergent, 16, "expected 16 divergent corpus cases");
    println!("detector: flags exactly the 16/22 integer strings Go/Python/Node/C read differently");
}

/// CASES are exactly the recorded oracle inputs, and a case carries hazards iff
/// the reference parsers disagree on it. tests/oracle.rs is derived from the
/// Go / Python / Node / C outputs and re-derived by `make verify-full`.
#[test]
fn cases_match_recorded_oracle() {
    assert_eq!(CASES.len(), oracle::ORACLE.len(), "case count vs oracle");
    for (c, &(input, divergent)) in CASES.iter().zip(oracle::ORACLE) {
        assert_eq!(c.input, input, "case order vs oracle");
        assert_eq!(!c.hazards.is_empty(), divergent, "oracle divergence for {:?}", input);
    }
    println!("oracle: {} cases match the recorded Go/Python/Node/C divergence", CASES.len());
}
