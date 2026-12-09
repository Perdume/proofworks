//! FINDINGS.md reproducers. Each row is asserted twice: against the models
//! and against the readings of the *real* parsers in the oracle record
//! (go1.24.7 net/url, CPython 3.13.18 urllib, node 22), so a claim in the
//! report cannot drift from what the libraries do.
mod common;
use common::{esc_rec, rows, unesc};
use urlguard::{analyze, Backend, Verdict};

/// (id, input, WHATWG hostname, Go Hostname or None = error, Python hostname
/// or None = error; "" = no host)
const FINDINGS: &[(&str, &str, &str, Option<&str>, Option<&str>)] = &[
    // F1 backslash in the authority: WHATWG reads '\' as '/', Python keeps it
    ("F1", "http://evil.com\\@127.0.0.1/", "evil.com", None, Some("127.0.0.1")),
    ("F1", "http://127.0.0.1:80\\@evil.com/", "127.0.0.1", None, Some("evil.com")),
    ("F1", "wss://evil.com\\@127.0.0.1/", "evil.com", None, Some("127.0.0.1")),
    // F2 non-canonical IPv4 spellings: WHATWG parses them, backends keep text
    ("F2", "http://2130706433/", "127.0.0.1", Some("2130706433"), Some("2130706433")),
    ("F2", "http://0x7f.1/", "127.0.0.1", Some("0x7f.1"), Some("0x7f.1")),
    ("F2", "http://0177.0.0.1/", "127.0.0.1", Some("0177.0.0.1"), Some("0177.0.0.1")),
    ("F2", "http://127.1/", "127.0.0.1", Some("127.1"), Some("127.1")),
    ("F2", "http://0/", "0.0.0.0", Some("0"), Some("0")),
    ("F2", "http://127.0.0.1./", "127.0.0.1", Some("127.0.0.1."), Some("127.0.0.1.")),
    ("F2", "http://2852039166/", "169.254.169.254", Some("2852039166"), Some("2852039166")),
    ("F2", "http://0251.0376.0251.0376/", "169.254.169.254", Some("0251.0376.0251.0376"), Some("0251.0376.0251.0376")),
    // F3 IDNA mapping folds Unicode to ASCII names and IPv4 addresses
    ("F3", "http://ｌｏｃａｌｈｏｓｔ/", "localhost", Some("ｌｏｃａｌｈｏｓｔ"), Some("ｌｏｃａｌｈｏｓｔ")),
    ("F3", "http://ⓛⓞⓒⓐⓛⓗⓞⓢⓣ/", "localhost", Some("ⓛⓞⓒⓐⓛⓗⓞⓢⓣ"), Some("ⓛⓞⓒⓐⓛⓗⓞⓢⓣ")),
    ("F3", "http://①②⑦.⓪.⓪.①/", "127.0.0.1", Some("①②⑦.⓪.⓪.①"), Some("①②⑦.⓪.⓪.①")),
    ("F3", "http://127。0。0。1/", "127.0.0.1", Some("127。0。0。1"), Some("127。0。0。1")),
    ("F3", "http://⑯⑨.②⑤④.⑯⑨.②⑤④/", "169.254.169.254", Some("⑯⑨.②⑤④.⑯⑨.②⑤④"), Some("⑯⑨.②⑤④.⑯⑨.②⑤④")),
    ("F3", "http://０Ｘｃ０．０２５０．０１/", "192.168.0.1", Some("０Ｘｃ０．０２５０．０１"), Some("０ｘｃ０．０２５０．０１")),
    // F4 percent-encoded hosts: WHATWG decodes, Go rejects ASCII escapes, Python keeps text
    ("F4", "http://%6c%6f%63%61%6c%68%6f%73%74/", "localhost", None, Some("%6c%6f%63%61%6c%68%6f%73%74")),
    ("F4", "http://127%2e0%2e0%2e1/", "127.0.0.1", None, Some("127%2e0%2e0%2e1")),
    ("F4", "http://localhost%E3%80%82evil.com/", "localhost.evil.com", Some("localhost。evil.com"), Some("localhost%E3%80%82evil.com")),
    // F5 slash and scheme variants: WHATWG finds a host, backends see a path
    ("F5", "http:/127.0.0.1/", "127.0.0.1", Some(""), Some("")),
    ("F5", "http:///127.0.0.1/", "127.0.0.1", Some(""), Some("")),
    ("F5", "http:127.0.0.1", "127.0.0.1", Some(""), Some("")),
    ("F5", "http:\\\\127.0.0.1\\", "127.0.0.1", Some(""), Some("")),
    // F6 ignored code points vanish in WHATWG, stay in the backends
    ("F6", "http://exa\u{200b}mple.com/", "example.com", Some("exa\u{200b}mple.com"), Some("exa\u{200b}mple.com")),
    ("F6", "http://example.com\u{ad}/", "example.com", Some("example.com\u{ad}"), Some("example.com\u{ad}")),
    // F7 Python lowercases with str.lower(), WHATWG maps with UTS #46
    ("F7", "http://İ.com/", "xn--i-9bb.com", Some("İ.com"), Some("i\u{307}.com")),
    ("F7", "http://ΑΣ.com/", "xn--mxa0b.com", Some("ΑΣ.com"), Some("ασ.com")),
];

#[test]
fn findings_hold_in_models() {
    for &(id, input, w, g, p) in FINDINGS {
        let a = analyze(input);
        assert_eq!(a.whatwg_reading().map(|r| r.raw).as_deref(), Some(w), "{id} {input:?} whatwg");
        assert_eq!(a.reading(Backend::Go).map(|r| r.raw).as_deref(), g, "{id} {input:?} go");
        assert_eq!(a.reading(Backend::Python).map(|r| r.raw).as_deref(), p, "{id} {input:?} python");
        assert_eq!(a.verdict(), Verdict::Divergent, "{id} {input:?}");
        assert!(urlguard::check(input, urlguard::HTTP_SCHEMES).is_err(), "{id} {input:?} must be rejected by check");
    }
    println!("findings: {} reproducers hold in the models, all DIVERGENT, all rejected by check", FINDINGS.len());
}

#[test]
fn findings_hold_in_recorded_real_parsers() {
    let rows = rows("oracle-record.tsv");
    for &(id, input, w, g, p) in FINDINGS {
        let r = rows
            .iter()
            .find(|r| unesc(&r[0]).as_deref() == Some(input))
            .unwrap_or_else(|| panic!("{id} {input:?} missing from oracle-record.tsv (add it to research/urlguard/payloads.txt)"));
        // node 22 hostname: only compared where node implements the same rule
        assert_eq!(r[1], esc_rec(w), "{id} {input:?} node");
        assert_eq!(r[4], g.map(esc_rec).unwrap_or_else(|| "\\E".into()), "{id} {input:?} go");
        let py = match p {
            None => "\\E".to_string(),
            Some("") => "\\N".to_string(),
            Some(h) => esc_rec(h),
        };
        assert_eq!(r[6], py, "{id} {input:?} python");
    }
    println!("findings: {} reproducers hold in the recorded real parsers (node 22, go1.24.7, CPython 3.13.18)", FINDINGS.len());
}
