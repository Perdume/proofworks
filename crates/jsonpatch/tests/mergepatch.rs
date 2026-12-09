//! Conformance for RFC 7386 JSON Merge Patch: the RFC Appendix A table plus a
//! differential corpus generated from the npm `json-merge-patch` reference
//! (research/round35). For each case merge_patch(doc, patch) must deep-equal
//! the expected result.

#[path = "merge_corpus.rs"]
mod merge_corpus;

use jsonpatch::{merge_patch, parse, to_string};
use merge_corpus::MERGE_CASES;

#[test]
fn merge_suite() {
    let mut mismatches = 0usize;
    for (i, c) in MERGE_CASES.iter().enumerate() {
        let doc = parse(c.doc).expect("doc must parse");
        let patch = parse(c.patch).expect("patch must parse");
        let expected = parse(c.expected).expect("expected must parse");
        let got = merge_patch(doc, &patch);
        if !got.deep_eq(&expected) {
            mismatches += 1;
            eprintln!(
                "MISMATCH #{i}: doc={} patch={} -> {}, want {}",
                c.doc,
                c.patch,
                to_string(&got),
                to_string(&expected)
            );
        }
    }
    println!(
        "oracle: {}/{} RFC 7386 merge-patch cases (15 appendix + {} reference-differential), {} mismatch",
        MERGE_CASES.len() - mismatches,
        MERGE_CASES.len(),
        MERGE_CASES.len() - 15,
        mismatches
    );
    assert_eq!(mismatches, 0, "{mismatches} merge-patch mismatches");
}

#[test]
fn merge_properties() {
    use jsonpatch::merge_patch_str;

    // A patch with no null members, applied twice, is idempotent.
    let once = merge_patch_str(r#"{"a":{"x":1}}"#, r#"{"a":{"y":2},"b":3}"#).unwrap();
    let twice = merge_patch(once.clone(), &parse(r#"{"a":{"y":2},"b":3}"#).unwrap());
    assert!(once.deep_eq(&twice), "null-free merge patch should be idempotent");

    // A non-object patch replaces the target wholesale.
    assert_eq!(merge_patch_str(r#"{"a":1}"#, r#"["x"]"#).unwrap(), parse(r#"["x"]"#).unwrap());
    assert_eq!(merge_patch_str(r#"{"a":1}"#, "null").unwrap(), parse("null").unwrap());

    // Arrays are replaced, not merged.
    assert_eq!(
        merge_patch_str(r#"{"a":[1,2,3]}"#, r#"{"a":[9]}"#).unwrap(),
        parse(r#"{"a":[9]}"#).unwrap()
    );

    println!("documented: RFC 7386 idempotence, wholesale replacement, array replacement hold");
}
