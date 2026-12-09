//! Every lint id fires on an example, and the models (identical to the real
//! parsers on the oracle corpus) confirm what its message claims.

use robotsguard::lint::{IDS, Severity, lint};
use robotsguard::python::Version;
use robotsguard::{Dialect, Options, check};

const OPTS: Options = Options { googlebot_size_limit: true };
const OLD: [Version; 3] = [Version::Py312, Version::Py3138, Version::Py3141];
const NEW: [Version; 2] = [Version::Py31315, Version::Py3145];

fn ids(body: &[u8]) -> Vec<&'static str> {
    lint(body).iter().map(|f| f.id).collect()
}

fn google(body: &[u8], agent: &str, url: &str) -> Option<bool> {
    check(body, agent, url, Dialect::Google, &OPTS).allowed
}

fn py(body: &[u8], v: Version, agent: &str, url: &str) -> Option<bool> {
    check(body, agent, url, Dialect::Python(v), &OPTS).allowed
}

fn all_py(body: &[u8], agent: &str, url: &str) -> Vec<Option<bool>> {
    Version::ALL.iter().map(|&v| py(body, v, agent, url)).collect()
}

#[test]
fn bom_first_line() {
    let b = b"\xEF\xBB\xBFUser-agent: *\nDisallow: /\n";
    assert!(ids(b).contains(&"bom-first-line"));
    assert_eq!(google(b, "Googlebot", "/x"), Some(false));
    assert!(all_py(b, "Googlebot", "/x").iter().all(|a| *a == Some(true)));
}

#[test]
fn not_utf8() {
    let b = b"User-agent: *\nDisallow: /\xFF\n";
    assert!(ids(b).contains(&"not-utf8"));
    assert_eq!(py(b, Version::Py312, "a", "/x"), None);
    assert!(py(b, Version::Py3138, "a", "/x").is_some());
}

#[test]
fn size_over_500kib() {
    let mut b = b"User-agent: *\n".to_vec();
    while b.len() < 520_000 {
        b.extend_from_slice(b"# padding padding padding padding padding padding\n");
    }
    b.extend_from_slice(b"Disallow: /late\n");
    assert!(ids(&b).contains(&"size-over-500kib"));
    assert_eq!(google(&b, "Googlebot", "/late"), Some(true));
    let all = Options { googlebot_size_limit: false };
    assert_eq!(check(&b, "Googlebot", "/late", Dialect::Google, &all).allowed, Some(false));
}

#[test]
fn line_too_long_and_nul() {
    let mut b = b"User-agent: *\nDisallow: /".to_vec();
    b.extend(std::iter::repeat_n(b'a', 17_000));
    b.extend_from_slice(b"\n");
    assert!(ids(&b).contains(&"line-too-long"));
    let b = b"User-agent: *\nDisallow: /a\x00b\n";
    assert!(ids(b).contains(&"nul-byte"));
    assert_eq!(google(b, "x", "/a"), Some(false)); // Google sees "Disallow: /a"
    assert!(NEW.iter().all(|&v| py(b, v, "x", "/a") == Some(true)));
}

#[test]
fn python_line_break_and_unicode_space() {
    let b = "User-agent: *\u{2028}Disallow: /\n".as_bytes();
    assert!(ids(b).contains(&"python-line-break"));
    assert_eq!(google(b, "x", "/a"), Some(true)); // one line, user-agent value "* Disallow: /"
    assert!(NEW.iter().all(|&v| py(b, v, "x", "/a") == Some(false)));
    let b = "User-agent: *\n\u{a0}Disallow: /\n".as_bytes();
    assert!(ids(b).contains(&"unicode-space"));
    assert_eq!(google(b, "x", "/a"), Some(true));
    assert!(all_py(b, "x", "/a").iter().all(|a| *a == Some(false)));
}

#[test]
fn typo_prefix_missing_colon() {
    for b in [&b"User-agent: *\nDissallow: /\n"[..], b"User-agent: *\nDisallowed: /\n", b"User-agent: *\nDisallow /\n"]
    {
        let found = ids(b);
        assert!(
            found.contains(&"typo-key") || found.contains(&"prefix-key") || found.contains(&"missing-colon"),
            "{found:?}"
        );
        assert_eq!(google(b, "x", "/a"), Some(false));
        assert!(all_py(b, "x", "/a").iter().all(|a| *a == Some(true)));
    }
    assert!(ids(b"Useragent: *\nDisallow: /\n").contains(&"typo-key"));
}

#[test]
fn unknown_key_and_delay_crash() {
    let b = b"User-agent: *\nCrawl-delay: 10\nNoindex: /x\n";
    let f = lint(b);
    assert_eq!(f.iter().filter(|f| f.id == "unknown-key").count(), 2);
    assert!(f.iter().all(|f| f.severity == Severity::Note));
    let b = "User-agent: *\nCrawl-delay: \u{b2}\nDisallow: /\n".as_bytes();
    assert!(ids(b).contains(&"delay-crash"));
    for v in Version::ALL {
        let r = py(b, v, "x", "/a");
        if v == Version::Py31315 { assert_eq!(r, Some(false)) } else { assert_eq!(r, None, "{v:?}") }
    }
    // int() refuses more than 4300 digits in every release
    for (digits, crashes) in [(4300, false), (4301, true)] {
        let b = alloc_body(b"User-agent: *\nCrawl-delay: ", digits, b"\nDisallow: /\n");
        assert_eq!(ids(&b).contains(&"delay-crash"), crashes, "{digits}");
        for v in Version::ALL {
            let r = py(&b, v, "x", "/a");
            assert_eq!(r, if crashes { None } else { Some(false) }, "{v:?} {digits}");
        }
        let b = alloc_body(b"User-agent: *\nRequest-rate: 1/", digits, b"\nDisallow: /\n");
        assert_eq!(ids(&b).contains(&"delay-crash"), crashes, "rate {digits}");
    }
}

fn alloc_body(head: &[u8], digits: usize, tail: &[u8]) -> Vec<u8> {
    let mut b = head.to_vec();
    b.extend(core::iter::repeat_n(b'1', digits));
    b.extend_from_slice(tail);
    b
}

#[test]
fn rule_before_agent() {
    let b = b"Disallow: /\nUser-agent: *\nAllow: /x\n";
    assert!(ids(b).contains(&"rule-before-agent"));
    assert_eq!(google(b, "x", "/a"), Some(true));
    assert!(all_py(b, "x", "/a").iter().all(|a| *a == Some(true)));
}

#[test]
fn blank_line_in_group() {
    for b in [&b"User-agent: *\n\nDisallow: /\n"[..], b"User-agent: *\nDisallow: /a\n\nDisallow: /b\n"] {
        assert!(ids(b).contains(&"blank-line-in-group"));
        let url = if b.len() > 30 { "/b" } else { "/x" };
        assert_eq!(google(b, "x", url), Some(false));
        assert!(OLD.iter().all(|&v| py(b, v, "x", url) == Some(true)));
        assert!(NEW.iter().all(|&v| py(b, v, "x", url) == Some(false)));
    }
}

#[test]
fn agent_values() {
    let b = b"User-agent: Googlebot/2.1\nDisallow: /\n";
    assert!(ids(b).contains(&"agent-not-token"));
    assert_eq!(google(b, "Googlebot", "/a"), Some(false));
    assert!(all_py(b, "Googlebot", "/a").iter().all(|a| *a == Some(true)));
    let b = b"User-agent: *bot\nDisallow: /\n";
    assert!(ids(b).contains(&"agent-not-token"));
    assert_eq!(google(b, "Googlebot", "/a"), Some(true));
    let b = b"User-agent:\nDisallow: /\n\nUser-agent: *\nAllow: /\n";
    assert!(ids(b).contains(&"empty-agent"));
    assert_eq!(google(b, "AnyBot", "/a"), Some(true));
    assert!(all_py(b, "AnyBot", "/a").iter().all(|a| *a == Some(false)));
    let b = b"User-agent: * foo\nDisallow: /\n";
    assert!(ids(b).contains(&"star-with-text"));
    assert_eq!(google(b, "AnyBot", "/a"), Some(false));
    assert!(all_py(b, "AnyBot", "/a").iter().all(|a| *a == Some(true)));
}

#[test]
fn patterns() {
    let b = b"User-agent: *\nDisallow: /a$b\n";
    assert!(ids(b).contains(&"dollar-inside"));
    assert_eq!(google(b, "x", "/a$b"), Some(false));
    assert!(NEW.iter().all(|&v| py(b, v, "x", "/a$b") == Some(true)));
    let b = b"User-agent: *\nDisallow: /*.pdf$\n";
    assert!(ids(b).contains(&"wildcard-old-python"));
    assert_eq!(google(b, "x", "/a/b.pdf"), Some(false));
    assert!(OLD.iter().all(|&v| py(b, v, "x", "/a/b.pdf") == Some(true)));
    assert!(NEW.iter().all(|&v| py(b, v, "x", "/a/b.pdf") == Some(false)));
    let b = b"User-agent: *\nDisallow: /private/\nAllow: /*.html\n";
    assert!(ids(b).contains(&"wildcard-ranking"));
    assert_eq!(google(b, "x", "/private/a.html"), Some(false));
    assert!(NEW.iter().all(|&v| py(b, v, "x", "/private/a.html") == Some(true)));
    let b = b"User-agent: *\nDisallow: /dir/\nAllow: /dir/index.html\n";
    assert!(ids(b).contains(&"index-htm"));
    assert_eq!(google(b, "x", "/dir/"), Some(true));
    assert!(all_py(b, "x", "/dir/").iter().all(|a| *a == Some(false)));
}

#[test]
fn group_repeated_and_sitemap() {
    let b = b"User-agent: a\nDisallow: /x\n\nUser-agent: a\nDisallow: /y\n";
    assert!(ids(b).contains(&"group-repeated"));
    assert_eq!(google(b, "a", "/y"), Some(false));
    assert!(OLD.iter().all(|&v| py(b, v, "a", "/y") == Some(true)));
    assert!(NEW.iter().all(|&v| py(b, v, "a", "/y") == Some(false)));
    let b = b"User-agent: *\nDisallow: /x\n\nUser-agent: *\nDisallow: /y\n";
    assert!(ids(b).contains(&"group-repeated"));
    assert!(ids(b"Sitemap: /sitemap.xml\n").contains(&"sitemap-not-absolute"));
}

#[test]
fn first_match_order() {
    // a longer Allow after a shorter Disallow, and the other way round
    for (b, url, google_allows) in [
        (&b"User-agent: *\nDisallow: /\nAllow: /public\n"[..], "/public/x", true),
        (b"User-agent: *\nAllow: /a\nDisallow: /a/b\n", "/a/b/c", false),
        (b"User-agent: *\nDisallow: /a\nAllow: /a\n", "/a", true),
        (b"User-agent: *\nDisallow:\nDisallow: /x\n", "/x", false),
        (b"User-agent: *\nAllow:\nDisallow: /x\n", "/x", false),
    ] {
        assert!(ids(b).contains(&"first-match-order"), "{b:?}");
        assert_eq!(google(b, "Googlebot", url), Some(google_allows), "{b:?}");
        assert!(OLD.iter().all(|&v| py(b, v, "Googlebot", url) == Some(!google_allows)), "{b:?}");
        assert!(NEW.iter().all(|&v| py(b, v, "Googlebot", url) == Some(google_allows)), "{b:?}");
    }
    // the same rules with the longer one first: every reader agrees, no finding
    for (b, url) in [
        (&b"User-agent: *\nAllow: /public\nDisallow: /\n"[..], "/public/x"),
        (b"User-agent: *\nDisallow: /a/b\nAllow: /a\n", "/a/b/c"),
        (b"User-agent: *\nAllow: /a\nDisallow: /a\n", "/a"),
    ] {
        assert!(!ids(b).contains(&"first-match-order"), "{b:?}");
        let g = google(b, "Googlebot", url);
        assert!(all_py(b, "Googlebot", url).iter().all(|a| *a == g), "{b:?}");
    }
}

#[test]
fn agent_substring() {
    let b = b"User-agent: bot\nDisallow: /\n";
    assert!(ids(b).contains(&"agent-substring"));
    assert_eq!(google(b, "Googlebot", "/x"), Some(true));
    assert!(all_py(b, "Googlebot", "/x").iter().all(|a| *a == Some(false)));
    let b = b"User-agent: Googlebot\nDisallow: /a\n\nUser-agent: Googlebot-News\nDisallow: /b\n";
    assert!(ids(b).contains(&"agent-substring"));
    assert_eq!(google(b, "Googlebot-News", "/b"), Some(false));
    assert!(OLD.iter().all(|&v| py(b, v, "Googlebot-News", "/b") == Some(true)));
    assert!(NEW.iter().all(|&v| py(b, v, "Googlebot-News", "/b") == Some(false)));
    // longer name first: no finding, every reader agrees
    let b = b"User-agent: Googlebot-News\nDisallow: /b\n\nUser-agent: Googlebot\nDisallow: /a\n";
    assert!(!ids(b).contains(&"agent-substring"));
    assert!(all_py(b, "Googlebot-News", "/b").iter().all(|a| *a == Some(false)));
    // a family member (`Googlebot` for `Googlebot-Image`) is not flagged
    assert!(!ids(b"User-agent: Googlebot\nDisallow: /\n").contains(&"agent-substring"));
}

#[test]
fn percent_unreserved() {
    for (b, plain, escaped) in [
        (&b"User-agent: *\nDisallow: /%7Ea\n"[..], "/~a", "/%7Ea"),
        (b"User-agent: *\nDisallow: /%61b\n", "/ab", "/%61b"),
        (b"User-agent: *\nDisallow: /a%2Fb\n", "/a/b", "/a%2Fb"),
    ] {
        assert!(ids(b).contains(&"percent-unreserved"), "{b:?}");
        assert_eq!(google(b, "Googlebot", plain), Some(true));
        assert_eq!(google(b, "Googlebot", escaped), Some(false));
        assert!(all_py(b, "Googlebot", plain).iter().all(|a| *a == Some(false)), "{b:?}");
    }
    assert!(!ids(b"User-agent: *\nDisallow: /a%20b\n").contains(&"percent-unreserved"));
}

#[test]
fn python_read_error() {
    let b = b"User-agent: *\nAllow: /\nDisallow: //[x]/\nDisallow: /y\n";
    let f = lint(b);
    let e = f.iter().find(|f| f.id == "python-read-error").expect("python-read-error");
    assert_eq!(e.line, 3);
    assert!(e.message.contains("python3.12"));
    assert_eq!(py(b, Version::Py312, "a", "/y"), None);
    assert_eq!(google(b, "a", "/y"), Some(false));
    // Crawl-delay crashes have their own id and are not reported twice
    let b = "User-agent: *\nCrawl-delay: \u{b2}\n".as_bytes();
    assert!(!ids(b).contains(&"python-read-error"));
}

#[test]
fn every_id_is_listed_and_tested() {
    let src = include_str!("lint.rs");
    for (id, _) in IDS {
        assert!(src.contains(&format!("\"{id}\"")), "lint id {id} has no example in tests/lint.rs");
    }
    let lib = include_str!("../src/lint.rs");
    for (id, _) in IDS {
        assert!(lib.matches(&format!("\"{id}\"")).count() >= 2, "lint id {id} is listed but never emitted");
    }
}

#[test]
fn clean_file_has_no_warnings() {
    let b = b"User-agent: *\nAllow: /private/public/\nDisallow: /private/\n\nUser-agent: GPTBot\nDisallow: /\n\nSitemap: https://example.com/sitemap.xml\n";
    assert!(lint(b).is_empty(), "{:?}", lint(b));
}
