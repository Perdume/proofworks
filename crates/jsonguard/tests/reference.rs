//! Corpus oracle: the divergence detector must flag exactly the documents that
//! Go `encoding/json`, Python `json.loads` and Node `JSON.parse` read
//! differently, as recorded in research/round17/json.

use jsonguard::{hazards, is_divergent, parse, Hazard};

mod oracle;

struct Case {
    name: &'static str,
    doc: &'static [u8],
    hazards: &'static [Hazard],
    // whether strict parse() accepts it (NaN/Infinity/trailing-data etc. rejected)
    strict_ok: bool,
}

const CASES: &[Case] = &[
    Case { name: "bigint_over_2p53", doc: b"{\"n\": 9007199254740993}",
        hazards: &[Hazard::UnsafeInteger], strict_ok: true },
    Case { name: "bigint_over_2p63", doc: b"{\"n\": 100000000000000000001}",
        hazards: &[Hazard::UnsafeInteger], strict_ok: true },
    Case { name: "huge_exp", doc: b"{\"n\": 1e999}",
        hazards: &[Hazard::Overflow], strict_ok: true },
    Case { name: "neg_huge_exp", doc: b"{\"n\": -1e999}",
        hazards: &[Hazard::Overflow], strict_ok: true },
    Case { name: "nan_literal", doc: b"{\"n\": NaN}",
        hazards: &[Hazard::NanInfinityLiteral], strict_ok: false },
    Case { name: "inf_literal", doc: b"{\"n\": Infinity}",
        hazards: &[Hazard::NanInfinityLiteral], strict_ok: false },
    Case { name: "dup_key", doc: b"{\"a\": 1, \"a\": 2}",
        hazards: &[], strict_ok: true },
    Case { name: "dup_key_types", doc: b"{\"a\": 1, \"a\": \"x\"}",
        hazards: &[], strict_ok: true },
    Case { name: "lone_surrogate", doc: b"{\"s\": \"\\ud800\"}",
        hazards: &[Hazard::LoneSurrogate], strict_ok: true },
    Case { name: "surrogate_pair", doc: b"{\"s\": \"\\ud83d\\ude00\"}",
        hazards: &[], strict_ok: true },
    Case { name: "leading_zero", doc: b"{\"n\": 01}",
        hazards: &[], strict_ok: false },
    Case { name: "plus_number", doc: b"{\"n\": +1}",
        hazards: &[], strict_ok: false },
    Case { name: "trailing_comma", doc: b"{\"a\": 1,}",
        hazards: &[], strict_ok: false },
    Case { name: "trailing_data", doc: b"{\"a\": 1}x",
        hazards: &[], strict_ok: false },
    // A UTF-8 BOM before the document. As text, which is what this oracle
    // hands the three parsers, all of them reject it; as bytes, Python's
    // json.loads and fetch in Node drop the mark and read the rest
    // (tests/bytes.rs).
    Case { name: "bom_prefix", doc: b"\xef\xbb\xbf{\"a\": 1}",
        hazards: &[Hazard::ByteOrderMark], strict_ok: false },
    Case { name: "neg_zero", doc: b"{\"n\": -0}",
        hazards: &[Hazard::NegativeZero], strict_ok: true },
    // With a fraction or an exponent it is a float to Python too, sign and all.
    Case { name: "neg_zero_frac", doc: b"{\"n\": -0.0}",
        hazards: &[], strict_ok: true },
    Case { name: "neg_zero_exp", doc: b"{\"n\": -0e5}",
        hazards: &[], strict_ok: true },
    Case { name: "frac_precision", doc: b"{\"n\": 0.1}",
        hazards: &[], strict_ok: true },
    Case { name: "deep_frac", doc: b"{\"n\": 1.0000000000000002}",
        hazards: &[], strict_ok: true },
    Case { name: "empty_doc", doc: b"",
        hazards: &[], strict_ok: false },
    Case { name: "bare_value", doc: b"42",
        hazards: &[], strict_ok: true },
];

/// A hazard of the step that turns bytes into text. The oracle here hands
/// every parser text, so the readers' part in these is checked against the
/// bytes record instead (tests/bytes.rs).
fn byte_stage(hazard: &Hazard) -> bool {
    matches!(hazard, Hazard::ByteOrderMark | Hazard::Utf16OrUtf32)
}

/// The hazards of a case that the text oracle can see.
fn text_stage(c: &Case) -> bool {
    c.hazards.iter().any(|h| !byte_stage(h))
}

#[test]
fn detector_matches_recorded_divergence() {
    let mut divergent = 0;
    for c in CASES {
        assert_eq!(hazards(c.doc), c.hazards.to_vec(), "hazards for {}", c.name);
        assert_eq!(is_divergent(c.doc), !c.hazards.is_empty(), "is_divergent for {}", c.name);
        if text_stage(c) {
            divergent += 1;
        }
    }
    assert_eq!(divergent, 8, "expected 8 divergent corpus cases");
    println!("detector: hazards() flags exactly the 8/{} cases Go/Python/Node read differently as text (and the byte order mark, which parts them as bytes)", CASES.len());
}

#[test]
fn strict_parse_accepts_and_rejects() {
    for c in CASES {
        let got = parse(c.doc).is_ok();
        assert_eq!(got, c.strict_ok, "strict parse for {} (err or ok wrong)", c.name);
    }
    println!("strict parser: RFC 8259 accept/reject correct on all corpus cases");
}

#[test]
fn numbers_kept_lossless() {
    // the exact source token is preserved, never pre-rounded to f64
    if let Ok(jsonguard::Value::Object(m)) = parse(b"{\"n\": 100000000000000000001}") {
        if let jsonguard::Value::Number(num) = &m[0].1 {
            assert_eq!(num.raw, "100000000000000000001");
            assert_eq!(num.kind, jsonguard::NumberKind::UnsafeInteger);
        } else {
            panic!("not a number");
        }
    } else {
        panic!("parse failed");
    }
    println!("lossless: large integer token preserved exactly");
}

/// CASES are exactly the recorded oracle documents, and a case carries hazards
/// iff Go, Python and Node disagree on it. tests/oracle.rs is derived from the
/// recorded parser outputs and re-derived by `make verify-full`.
#[test]
fn cases_match_recorded_oracle() {
    assert_eq!(CASES.len(), oracle::ORACLE.len(), "case count vs oracle");
    for (c, &(name, doc, divergent)) in CASES.iter().zip(oracle::ORACLE) {
        assert_eq!((c.name, c.doc), (name, doc), "case order / bytes vs oracle");
        assert_eq!(text_stage(c), divergent, "oracle divergence for {}", name);
    }
    println!("oracle: {} documents match the recorded Go/Python/Node divergence", CASES.len());
}
