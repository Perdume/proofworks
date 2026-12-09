//! Conformance against the official httpwg/structured-field-tests suite
//! (RFC 8941). Parse and serialize are checked together: every accepted input
//! must re-serialize to the suite's canonical string, and every rejected input
//! must fail to parse. Because the canonical string is derived from the parsed
//! value, a wrong parse re-serializes to a different string and is caught here.

#[path = "corpus.rs"]
mod corpus;

use corpus::{Ht, CASES};
use sfield::{
    parse_dictionary, parse_item, parse_list, serialize_dictionary, serialize_item,
    serialize_list,
};

/// Parse `input` as `ht` and re-serialize to canonical form, or `Err`.
fn roundtrip(ht: Ht, input: &str) -> Result<String, ()> {
    match ht {
        Ht::Item => parse_item(input)
            .and_then(|v| serialize_item(&v))
            .map_err(|_| ()),
        Ht::List => parse_list(input)
            .and_then(|v| serialize_list(&v))
            .map_err(|_| ()),
        Ht::Dict => parse_dictionary(input)
            .and_then(|v| serialize_dictionary(&v))
            .map_err(|_| ()),
    }
}

#[test]
fn official_suite() {
    let mut mismatches = 0usize;
    let mut must_fail = 0usize;
    let mut can_fail = 0usize;
    let mut normal = 0usize;

    for c in CASES.iter() {
        let got = roundtrip(c.ht, c.input);
        if c.must_fail {
            must_fail += 1;
            if got.is_ok() {
                mismatches += 1;
                eprintln!("MISMATCH [{}]: expected parse failure, got Ok({:?})", c.name, got);
            }
        } else if c.can_fail {
            can_fail += 1;
            // A conformant parser may reject, or accept and re-serialize to canonical.
            if let Ok(s) = &got {
                if s != c.canonical {
                    mismatches += 1;
                    eprintln!(
                        "MISMATCH [{}]: accepted but serialized {:?}, want {:?}",
                        c.name, s, c.canonical
                    );
                }
            }
        } else {
            normal += 1;
            match &got {
                Ok(s) if s == c.canonical => {}
                Ok(s) => {
                    mismatches += 1;
                    eprintln!(
                        "MISMATCH [{}]: serialized {:?}, want {:?}",
                        c.name, s, c.canonical
                    );
                }
                Err(()) => {
                    mismatches += 1;
                    eprintln!(
                        "MISMATCH [{}]: expected Ok({:?}), got parse failure",
                        c.name, c.canonical
                    );
                }
            }
        }
    }

    println!(
        "oracle: {}/{} official structured-field-tests (RFC 8941) cases, {} mismatch ({} must-fail, {} can-fail, {} canonical round-trip)",
        CASES.len() - mismatches,
        CASES.len(),
        mismatches,
        must_fail,
        can_fail,
        normal
    );
    assert_eq!(mismatches, 0, "{mismatches} suite mismatches");
}

/// A couple of RFC 8941 examples exercised through the public API shape.
#[test]
fn documented_examples() {
    use sfield::{BareItem, Member};

    // §3.2 Dictionary with a boolean shorthand and a parameter.
    let d = parse_dictionary("a=?0, b, c; foo=bar").unwrap();
    assert_eq!(serialize_dictionary(&d).unwrap(), "a=?0, b, c;foo=bar");
    match &d.entries[1].1 {
        Member::Item(it) => assert_eq!(it.value, BareItem::Boolean(true)),
        _ => panic!("b should be boolean true"),
    }

    // §3.1 List of inner lists with parameters.
    let l = parse_list("(\"foo\"; a=1;b=2);lvl=5, (\"bar\" \"baz\");lvl=1").unwrap();
    assert_eq!(
        serialize_list(&l).unwrap(),
        "(\"foo\";a=1;b=2);lvl=5, (\"bar\" \"baz\");lvl=1"
    );

    // §3.3.4 Byte sequence round-trips through base64.
    let it = parse_item(":aGVsbG8=:").unwrap();
    assert_eq!(it.value, BareItem::ByteSeq(b"hello".to_vec()));
    assert_eq!(serialize_item(&it).unwrap(), ":aGVsbG8=:");

    println!("documented: RFC 8941 dictionary, inner-list and byte-sequence examples round-trip via the public API");
}
