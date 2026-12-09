//! Oracle tests for `uriref`:
//! * the RFC 3986 §5.4 reference-resolution examples (authoritative), and
//! * a differential against Go `net/url` `ResolveReference` (which matches the
//!   full §5.4 table) over authority-ful bases.
mod corpus;

use uriref::{remove_dot_segments, resolve};

#[test]
fn rfc3986_section_5_4() {
    // base from RFC 3986 §5.4.
    let base = "http://a/b/c/d;p?q";
    let normal = [
        ("g:h", "g:h"),
        ("g", "http://a/b/c/g"),
        ("./g", "http://a/b/c/g"),
        ("g/", "http://a/b/c/g/"),
        ("/g", "http://a/g"),
        ("//g", "http://g"),
        ("?y", "http://a/b/c/d;p?y"),
        ("g?y", "http://a/b/c/g?y"),
        ("#s", "http://a/b/c/d;p?q#s"),
        ("g#s", "http://a/b/c/g#s"),
        ("g?y#s", "http://a/b/c/g?y#s"),
        (";x", "http://a/b/c/;x"),
        ("g;x", "http://a/b/c/g;x"),
        ("g;x?y#s", "http://a/b/c/g;x?y#s"),
        ("", "http://a/b/c/d;p?q"),
        (".", "http://a/b/c/"),
        ("./", "http://a/b/c/"),
        ("..", "http://a/b/"),
        ("../", "http://a/b/"),
        ("../g", "http://a/b/g"),
        ("../..", "http://a/"),
        ("../../", "http://a/"),
        ("../../g", "http://a/g"),
    ];
    let abnormal = [
        ("../../../g", "http://a/g"),
        ("../../../../g", "http://a/g"),
        ("/./g", "http://a/g"),
        ("/../g", "http://a/g"),
        ("g.", "http://a/b/c/g."),
        (".g", "http://a/b/c/.g"),
        ("g..", "http://a/b/c/g.."),
        ("..g", "http://a/b/c/..g"),
        ("./../g", "http://a/b/g"),
        ("./g/.", "http://a/b/c/g/"),
        ("g/./h", "http://a/b/c/g/h"),
        ("g/../h", "http://a/b/c/h"),
        ("g;x=1/./y", "http://a/b/c/g;x=1/y"),
        ("g;x=1/../y", "http://a/b/c/y"),
        ("g?y/./x", "http://a/b/c/g?y/./x"),
        ("g?y/../x", "http://a/b/c/g?y/../x"),
        ("g#s/./x", "http://a/b/c/g#s/./x"),
        ("g#s/../x", "http://a/b/c/g#s/../x"),
        ("http:g", "http:g"), // strict mode keeps the scheme
    ];
    for (r, want) in normal.iter().chain(abnormal.iter()) {
        assert_eq!(resolve(base, r).as_deref(), Some(*want), "resolve({base:?}, {r:?})");
    }
    println!("oracle: {} RFC 3986 section 5.4 examples (normal + abnormal), 0 mismatch", normal.len() + abnormal.len());
}

#[test]
fn differential_against_net_url() {
    for (base, reference, resolved) in corpus::CASES {
        assert_eq!(resolve(base, reference).as_deref(), Some(*resolved), "resolve({base:?}, {reference:?})");
    }
    println!("oracle: {}/{} Go net/url ResolveReference cases, 0 mismatch", corpus::CASES.len(), corpus::CASES.len());
}

#[test]
fn remove_dot_segments_examples() {
    // RFC 3986 §5.2.4 worked examples.
    assert_eq!(remove_dot_segments("/a/b/c/./../../g"), "/a/g");
    assert_eq!(remove_dot_segments("mid/content=5/../6"), "mid/6");
    assert_eq!(remove_dot_segments("/a/b/../c/./d"), "/a/c/d");
    assert_eq!(remove_dot_segments(""), "");
    assert_eq!(remove_dot_segments("."), "");
    assert_eq!(remove_dot_segments("/."), "/");
    println!("documented: remove_dot_segments worked examples hold");
}
