//! Corpus oracle: the detector must flag exactly the hex strings Go, Python and
//! Node decode differently, as recorded in research/round21.

use hexguard::{hazards, is_divergent, Hazard};

struct Case {
    input: &'static [u8],
    hazards: &'static [Hazard],
}

const CASES: &[Case] = &[
    Case { input: b"deadbeef", hazards: &[] },
    Case { input: b"DEADBEEF", hazards: &[] },
    Case { input: b"dead beef", hazards: &[Hazard::Whitespace] },
    Case { input: b"0xdead", hazards: &[Hazard::InvalidChar, Hazard::OddLength] },
    Case { input: b"dea", hazards: &[Hazard::OddLength] },
    Case { input: b"xy", hazards: &[Hazard::InvalidChar] },
    Case { input: b"de_ad", hazards: &[Hazard::InvalidChar] },
    Case { input: b"deadg", hazards: &[Hazard::InvalidChar] },
    Case { input: b"", hazards: &[] },
    Case { input: b"dead  ", hazards: &[Hazard::Whitespace] },
    Case { input: b"  dead", hazards: &[Hazard::Whitespace] },
    Case { input: b"de ad", hazards: &[Hazard::Whitespace] },
    Case { input: b"d e a d", hazards: &[Hazard::Whitespace] },
    Case { input: b"ab\tcd", hazards: &[Hazard::Whitespace] },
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
    assert_eq!(divergent, 11, "expected 11 divergent corpus cases");
    println!("detector: flags exactly the 11/14 hex strings Go/Python/Node decode differently");
}
