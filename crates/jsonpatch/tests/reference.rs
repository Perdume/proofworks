//! Conformance against the official json-patch/json-patch-tests suite
//! (RFC 6902). For each case the document and patch are parsed with the crate's
//! own JSON parser and the patch is applied: error cases must fail, success
//! cases must yield a document deep-equal (order-independent for objects) to
//! the suite's `expected`.

#[path = "corpus.rs"]
mod corpus;

use corpus::CASES;
use jsonpatch::{parse, patch};

#[test]
fn official_suite() {
    let mut mismatches = 0usize;
    let mut errors = 0usize;
    let mut successes = 0usize;

    for c in CASES.iter() {
        let doc = parse(c.doc).expect("suite doc must parse");
        let p = parse(c.patch).expect("suite patch must parse");
        let got = patch(doc, &p);

        if c.err {
            errors += 1;
            if got.is_ok() {
                mismatches += 1;
                eprintln!("MISMATCH [{}]: expected error, got Ok", c.name);
            }
        } else {
            successes += 1;
            let expected = parse(c.expected.unwrap()).expect("suite expected must parse");
            match got {
                Ok(v) if v.deep_eq(&expected) => {}
                Ok(v) => {
                    mismatches += 1;
                    eprintln!(
                        "MISMATCH [{}]: got {}, want {}",
                        c.name,
                        jsonpatch::to_string(&v),
                        jsonpatch::to_string(&expected)
                    );
                }
                Err(e) => {
                    mismatches += 1;
                    eprintln!("MISMATCH [{}]: expected Ok, got {:?}", c.name, e);
                }
            }
        }
    }

    println!(
        "oracle: {}/{} json-patch-tests (RFC 6902) cases, {} mismatch ({} success, {} error)",
        CASES.len() - mismatches,
        CASES.len(),
        mismatches,
        successes,
        errors
    );
    assert_eq!(mismatches, 0, "{mismatches} suite mismatches");
}

#[test]
fn documented_examples() {
    use jsonpatch::{parse_pointer, patch_str, resolve};

    // RFC 6901 pointer escaping: ~1 -> '/', ~0 -> '~'.
    assert_eq!(parse_pointer("/a~1b/c~0d").unwrap(), ["a/b", "c~d"]);
    let doc = parse(r#"{"a/b":{"c~d":42}}"#).unwrap();
    assert_eq!(resolve(&doc, "/a~1b/c~0d").unwrap(), &parse("42").unwrap());

    // RFC 6902 move and test.
    let out = patch_str(
        r#"{"foo":{"bar":"baz"},"qux":{}}"#,
        r#"[{"op":"move","from":"/foo/bar","path":"/qux/bar"}]"#,
    )
    .unwrap();
    assert_eq!(out, parse(r#"{"foo":{},"qux":{"bar":"baz"}}"#).unwrap());

    // test failure is an error, not a panic.
    assert!(patch_str(r#"{"a":1}"#, r#"[{"op":"test","path":"/a","value":2}]"#).is_err());

    println!("documented: RFC 6901 pointer escaping and RFC 6902 move/test hold");
}
