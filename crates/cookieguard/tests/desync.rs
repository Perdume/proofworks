//! The desync detector against the parser models (which match the real
//! parsers byte for byte on the corpus, see tests/models.rs).
//!
//! 1. Soundness of the audit: every corpus header that any two stacks read
//!    differently, or that any stack reads differently from the browser, has
//!    at least one `request::audit` finding. A header without findings is read
//!    the same way by all ten stacks.
//! 2. Every header Go and Python split differently is flagged (CANDIDATES-14
//!    gate 4).
//! 3. Browser-like headers in the safe profile (token names, cookie-octet
//!    values, `"; "`) are consistent across all stacks.
//! 4. The reproducers of FINDINGS.md.
mod common;
#[path = "common/corpus.rs"]
mod corpus;

use cookieguard::desync::{Kind, analyze};
use cookieguard::models::Model;
use cookieguard::request::audit;

fn soundness(headers: &[Vec<u8>], label: &str) {
    let (mut inconsistent, mut split_go_py, mut flagged_clean, mut silent) = (0usize, 0usize, 0usize, Vec::new());
    let mut from_browser_inconsistent = 0usize;
    for h in headers {
        let r = analyze(h);
        if r.split(Model::Go, Model::Python) {
            split_go_py += 1;
            assert!(!r.consistent() && !r.audit.findings.is_empty(), "Go/Python split not flagged: {h:?}");
        }
        if r.consistent() {
            if !r.audit.findings.is_empty() {
                flagged_clean += 1;
            }
            continue;
        }
        inconsistent += 1;
        if r.audit.from_browser() {
            from_browser_inconsistent += 1;
        }
        if r.audit.findings.is_empty() && silent.len() < 10 {
            silent.push(String::from_utf8_lossy(h).into_owned());
        }
    }
    assert!(silent.is_empty(), "{label}: stacks disagree on headers without findings: {silent:?}");
    println!(
        "desync[{label}]: {} headers, {inconsistent} read differently by some stack (all flagged by the audit; \
         {from_browser_inconsistent} of them a browser can send), {split_go_py} split Go and Python (all flagged), \
         {flagged_clean} flagged but consistent",
        headers.len()
    );
}

#[test]
fn audit_is_sound_on_corpus() {
    soundness(&corpus::standard(), "standard");
}

/// `make verify-full`: the deep corpus.
#[test]
#[ignore]
fn audit_is_sound_on_deep_corpus() {
    soundness(&corpus::deep(), "deep");
}

/// Browser-like headers without audit findings: unique token names (no `.`,
/// `$`, `%` or `+`, and not attribute names or Object.prototype keys),
/// unquoted cookie-octet values without `%` and `+`, joined with `"; "`.
#[test]
fn safe_profile_is_consistent() {
    const NAME: &[u8] = b"!#&'*-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ^_`abcdefghijklmnopqrstuvwxyz|~";
    const VALUE: &[u8] = b"!#$&'()*-./0123456789:<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_`abcdefghijklmnopqrstuvwxyz{|}~";
    let mut rng = corpus::Rng::new(0x5afe);
    let mut n = 0;
    let mut consistent = 0;
    while n < 40_000 {
        let k = 1 + rng.below(5);
        let mut names: Vec<Vec<u8>> = Vec::new();
        let mut h = Vec::new();
        for i in 0..k {
            let name: Vec<u8> = (0..1 + rng.below(6)).map(|_| NAME[rng.below(NAME.len())]).collect();
            let value: Vec<u8> = (0..rng.below(8)).map(|_| VALUE[rng.below(VALUE.len())]).collect();
            if names.contains(&name) {
                continue;
            }
            if i > 0 && !h.is_empty() {
                h.extend_from_slice(b"; ");
            }
            h.extend_from_slice(&name);
            h.push(b'=');
            h.extend_from_slice(&value);
            names.push(name);
        }
        let a = audit(&h);
        if !a.findings.is_empty() {
            continue;
        }
        n += 1;
        let r = analyze(&h);
        assert!(r.consistent(), "{:?}: {:?}", String::from_utf8_lossy(&h), r.differences);
        consistent += 1;
    }
    println!(
        "desync[safe]: {consistent} random browser-like headers without findings, all read identically by 10 stacks"
    );
}

fn get(h: &[u8], m: Model, name: &[u8]) -> Option<Option<Vec<u8>>> {
    let out = m.parse(h);
    m.get(&out, name).map(|v| v.map(<[u8]>::to_vec))
}

fn has(h: &[u8], m: Model, kind: Kind, name: &[u8]) -> bool {
    analyze(h).differences.iter().any(|d| d.model == m && d.kind == kind && d.name == name)
}

#[test]
fn f1_empty_piece_hides_later_cookies_in_python() {
    let h = b"a=b; ; c=d";
    assert!(has(h, Model::Python, Kind::Hidden, b"c"));
    assert_eq!(get(h, Model::Go, b"c"), Some(Some(b"d".to_vec())));
    assert!(analyze(h).split(Model::Go, Model::Python));
}

#[test]
fn f2_space_in_one_value_hides_all_cookies_in_python() {
    let h = b"sid=1; a=x y";
    assert!(has(h, Model::Python, Kind::Hidden, b"sid"));
    assert!(has(h, Model::Werkzeug, Kind::Hidden, b"a"));
    assert!(has(h, Model::Tomcat, Kind::Hidden, b"a"));
    assert_eq!(get(h, Model::Go, b"a"), Some(Some(b"x y".to_vec())));
}

#[test]
fn f3_quoted_value_swallows_cookies() {
    let h = b"a=\"x; sid=secret; b=y\"; c=1";
    assert_eq!(get(h, Model::Python, b"a"), Some(Some(b"x; sid=secret; b=y".to_vec())));
    assert_eq!(get(h, Model::Werkzeug, b"a"), Some(Some(b"x; sid=secret; b=y".to_vec())));
    assert!(has(h, Model::Python, Kind::Hidden, b"sid"));
    assert_eq!(get(h, Model::Go, b"sid"), Some(Some(b"secret".to_vec())));
}

#[test]
fn f4_unicode_space_forges_a_prefixed_name() {
    // The browser checked no prefix rule for "\u{2000}__Host-sid".
    let h = "__Host-sid=real; \u{2000}__Host-sid=evil".as_bytes();
    let a = audit(h);
    assert!(a.get_prefixed(b"__Host-sid") == Some(&b"real"[..]));
    assert!(
        a.findings.iter().any(|f| matches!(f, cookieguard::request::Finding::UnicodeSpace { makes_prefix: true, .. }))
    );
    let out = Model::RustCookie.parse(h);
    let names: Vec<&[u8]> = out.pairs().iter().map(|(n, _)| n.as_slice()).collect();
    assert_eq!(names, [&b"__Host-sid"[..], b"__Host-sid"]);
    assert_eq!(get(h, Model::RustCookie, b"__Host-sid"), Some(Some(b"evil".to_vec())));
    // Django trims U+00A0 in its Latin-1 reading and keeps the last.
    let h = b"__Host-sid=real; \xa0__Host-sid=evil";
    assert_eq!(get(h, Model::Django, b"__Host-sid"), Some(Some(b"evil".to_vec())));
}

#[test]
fn f5_duplicates_first_or_last() {
    let h = b"sid=one; sid=two";
    for m in Model::ALL {
        let want: &[u8] = match m {
            Model::Python | Model::Django | Model::RustCookie => b"two",
            _ => b"one",
        };
        assert_eq!(get(h, m, b"sid"), Some(Some(want.to_vec())), "{}", m.id());
    }
}

#[test]
fn f6_invalid_utf8_loses_the_header_in_rust_cookie() {
    let r = analyze(b"a=\xff; sid=1");
    assert!(r.differences.iter().any(|d| d.model == Model::RustCookie && d.kind == Kind::Rejected));
    assert_eq!(get(b"a=\xff; sid=1", Model::Tomcat, b"a"), Some(Some("\u{fffd}".as_bytes().to_vec())));
}

#[test]
fn f7_decoding() {
    let h = b"a=x+y%41";
    assert_eq!(get(h, Model::Rack, b"a"), Some(Some(b"x yA".to_vec())));
    assert_eq!(get(h, Model::NodeCookie07, b"a"), Some(Some(b"x+yA".to_vec())));
    assert_eq!(get(h, Model::Php, b"a"), Some(Some(b"x+yA".to_vec())));
    assert_eq!(get(h, Model::Go, b"a"), Some(Some(b"x+y%41".to_vec())));
}

#[test]
fn f8_php_names() {
    let h = b"a.b=1; a b=2; a[x]=3; __Host.x=4";
    assert!(has(h, Model::Php, Kind::Phantom, b"a_b"));
    assert!(has(h, Model::Php, Kind::Hidden, b"a.b"));
    assert!(has(h, Model::Php, Kind::Hidden, b"a b"));
}

#[test]
fn f9_attribute_names_in_python() {
    let h = b"sid=1; path=/x; b=2";
    assert!(has(h, Model::Python, Kind::Hidden, b"path"));
    assert_eq!(analyze(h).affected(), [Model::Python]);
}
