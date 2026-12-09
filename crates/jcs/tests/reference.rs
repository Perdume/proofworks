//! Conformance against the official cyberphone/json-canonicalization test
//! vectors (RFC 8785) and a large number-formatting differential against
//! ECMAScript `JSON.stringify` (research/round36).

#[path = "corpus.rs"]
mod corpus;

use corpus::{FILE_CASES, NUMBERS};
use jcs::{canonicalize, format_number};

#[test]
fn official_file_vectors() {
    let mut mismatches = 0usize;
    for c in FILE_CASES.iter() {
        match canonicalize(c.input) {
            Ok(got) if got == c.output => {}
            Ok(got) => {
                mismatches += 1;
                eprintln!("MISMATCH [{}]:\n  got  {}\n  want {}", c.name, got, c.output);
            }
            Err(e) => {
                mismatches += 1;
                eprintln!("MISMATCH [{}]: parse error {:?}", c.name, e);
            }
        }
    }
    println!(
        "oracle: {}/{} RFC 8785 official file vectors, {} mismatch",
        FILE_CASES.len() - mismatches,
        FILE_CASES.len(),
        mismatches
    );
    assert_eq!(mismatches, 0);
}

#[test]
fn number_differential() {
    let mut mismatches = 0usize;
    for (bits, expected) in NUMBERS.iter() {
        let got = format_number(f64::from_bits(*bits));
        if got != *expected {
            mismatches += 1;
            if mismatches <= 20 {
                eprintln!("MISMATCH bits={bits:#x}: got {got}, want {expected}");
            }
        }
    }
    println!(
        "oracle: {}/{} ECMAScript number-formatting cases (JSON.stringify differential), {} mismatch",
        NUMBERS.len() - mismatches,
        NUMBERS.len(),
        mismatches
    );
    assert_eq!(mismatches, 0);
}

#[test]
fn documented_examples() {
    // Whitespace removed, keys sorted, numbers reformatted.
    assert_eq!(
        canonicalize(r#"{ "b": 1, "a": [2e-3, 4.50] }"#).unwrap(),
        r#"{"a":[0.002,4.5],"b":1}"#
    );
    // UTF-16 code-unit key order puts an astral-plane key (surrogate D83D..)
    // before U+FB33, even though its code point is larger.
    let out = canonicalize("{\"\u{1f602}\":1,\"\u{fb33}\":2}").unwrap();
    assert_eq!(out, "{\"\u{1f602}\":1,\"\u{fb33}\":2}");
    // Minimal string escaping: control chars use short escapes or lowercase \u.
    // Input JSON text is the 10 chars  "  \  u  0  0  0  f  \  t  "
    assert_eq!(canonicalize("\"\\u000f\\t\"").unwrap(), "\"\\u000f\\t\"");

    println!("documented: whitespace removal, key sorting, number and string canonicalization hold");
}
