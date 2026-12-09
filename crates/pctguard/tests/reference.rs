//! Corpus oracle: the detector must flag exactly the percent-encoded strings
//! Go, Python and Node decode differently, as recorded in research/round22.

use pctguard::{hazards, is_divergent, Hazard};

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
