//! Every line of the official NormalizationTest.txt (Unicode 18.0.0; the
//! 17.0.0 file is a subset, checked by research/unorm/make_test_data.py),
//! every unlisted code point, and the library's own invariants on every column.

#[test]
fn normalization_test_18() {
    let r = unorm::conformance::run(include_str!("data/NormalizationTest.txt"));
    for f in &r.failures {
        eprintln!("{f}");
    }
    assert_eq!(r.version, Some((18, 0, 0)));
    assert_eq!(r.version, Some(unorm::UNICODE_VERSION));
    assert_eq!(r.lines, 20_171);
    assert!(r.unlisted > 1_000_000, "{}", r.unlisted);
    assert_eq!(r.failed, 0, "{} failures", r.failed);
    assert!(r.passed());
    eprintln!(
        "NormalizationTest 18.0.0: {} lines, {} checks, {} unlisted code points",
        r.lines, r.checks, r.unlisted
    );
}
