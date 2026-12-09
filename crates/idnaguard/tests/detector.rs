//! The multi-standard detector on known cases.
use idnaguard::compare::{Cause, Standard, Verdict, compare};

fn ok(r: &idnaguard::compare::Report, s: Standard) -> Option<&str> {
    r.outcome(s).result.as_deref().ok()
}

#[test]
fn sharp_s_resolves_to_two_domains() {
    let r = compare("faß.de");
    assert_eq!(r.verdict, Verdict::Divergent);
    assert!(r.browser_mismatch());
    assert_eq!(ok(&r, Standard::Browser), Some("xn--fa-hia.de"));
    assert_eq!(ok(&r, Standard::Idna2003), Some("fass.de"));
    assert_eq!(ok(&r, Standard::Uts46Transitional), Some("fass.de"));
    assert_eq!(ok(&r, Standard::Idna2008Mapped), Some("xn--fa-hia.de"));
    assert!(
        r.notes
            .iter()
            .any(|n| n.c == 'ß' && matches!(n.cause, Cause::Deviation(_)))
    );
    // capital sharp s: IDNA2003 never knew it (Unicode 5.1), browsers map it to ß
    let r = compare("FAẞ.de");
    assert_eq!(ok(&r, Standard::Browser), Some("xn--fa-hia.de"));
    assert_eq!(ok(&r, Standard::Idna2003), Some("xn--fa-64s.de"));
    assert_eq!(ok(&r, Standard::Uts46Transitional), Some("fass.de"));
    assert!(
        r.notes
            .iter()
            .any(|n| n.c == 'ẞ' && matches!(n.cause, Cause::NewerThanUnicode32(_)))
    );
}

#[test]
fn final_sigma_and_joiners() {
    let r = compare("βόλος.com");
    assert_eq!(r.verdict, Verdict::Divergent);
    assert_eq!(ok(&r, Standard::Browser), Some("xn--nxasmm1c.com"));
    assert_eq!(ok(&r, Standard::Idna2003), Some("xn--nxasmq6b.com"));
    // ZWNJ after a virama is valid CONTEXTJ: browsers keep it, IDNA2003 drops it
    let r = compare("a\u{94D}\u{200C}b");
    assert_eq!(r.verdict, Verdict::Divergent);
    assert_eq!(ok(&r, Standard::Browser), Some("xn--ab-fsf604u"));
    assert_eq!(ok(&r, Standard::Idna2003), Some("xn--ab-fsf"));
}

#[test]
fn idna2003_splits_labels_on_one_dot_leader() {
    let r = compare("ex\u{2024}ample.com");
    assert_eq!(ok(&r, Standard::Idna2003), Some("ex.ample.com"));
    assert_eq!(ok(&r, Standard::Browser), None);
    assert!(
        r.notes
            .iter()
            .any(|n| matches!(n.cause, Cause::Idna2003MakesDot(_)))
    );
}

#[test]
fn consistent_and_rejected() {
    let r = compare("bücher.example");
    assert_eq!(r.verdict, Verdict::Consistent);
    assert!(r.notes.is_empty());
    assert_eq!(compare("a\u{FFFF}b").verdict, Verdict::Rejected);
    // NUL: IDNA2003 passes ASCII labels through untouched, browsers reject it
    assert_eq!(compare("a\u{0}b").verdict, Verdict::PartlyRejected);
    // emoji: browsers and IDNA2003 accept, IDNA2008 rejects
    let r = compare("☕.example");
    assert_eq!(r.verdict, Verdict::PartlyRejected);
    assert_eq!(ok(&r, Standard::Browser), Some("xn--53h.example"));
}

#[test]
fn browser_ascii_pass_through() {
    // URL Standard: ASCII input is lowercased whatever UTS #46 says
    let r = compare("XN--ZZ.example");
    assert_eq!(ok(&r, Standard::Browser), Some("xn--zz.example"));
    assert_eq!(ok(&r, Standard::Idna2008Mapped), None);
}

#[test]
fn newer_than_unicode_32_case_pair() {
    // U+0370 GREEK CAPITAL LETTER HETA (Unicode 5.1): browsers lowercase it to
    // U+0371, RFC 3491 nameprep leaves it alone, so the ASCII forms differ.
    let r = compare("\u{370}.com");
    assert_eq!(r.verdict, Verdict::Divergent);
    assert_eq!(ok(&r, Standard::Browser), Some("xn--sva.com"));
    assert_eq!(ok(&r, Standard::Idna2003), Some("xn--rva.com"));
}

#[test]
fn separator_dots_get_no_mapping_note() {
    // U+FF21 needs mapping for unmapped IDNA2008; U+FF0E is a label separator
    // in every standard, so it gets no note.
    let r = compare("\u{FF21}\u{FF0E}com");
    assert_eq!(r.verdict, Verdict::PartlyRejected);
    let cs: Vec<char> = r.notes.iter().map(|n| n.c).collect();
    assert_eq!(cs, ['\u{FF21}']);
}
