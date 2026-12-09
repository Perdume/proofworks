//! The RFC 5321 / 5322 / HTML judgments agree with an independent literal
//! reading of the ABNF (research/emailguard/spec: the rules extracted from the
//! RFC texts, matched with set semantics) on every corpus string; the digests
//! in tests/data/spec-record.tsv come from that reference.
#[path = "common/corpus.rs"]
mod corpus;
#[path = "common/digest.rs"]
mod digest;

use emailguard::{html, rfc5321, rfc5322};

const JUDGMENTS: [&str; 12] = [
    "rfc5322-addr-spec",
    "rfc5322-addr-spec-obs",
    "rfc5322-mailbox",
    "rfc5322-mailbox-obs",
    "rfc5322-addr-spec-utf8",
    "rfc5322-addr-spec-obs-utf8",
    "rfc5322-mailbox-utf8",
    "rfc5322-mailbox-obs-utf8",
    "rfc5321-mailbox",
    "rfc5321-mailbox-smtputf8",
    "rfc5321-mailbox-any-tag-no-limits",
    "html-valid-email",
];

fn flags(s: &str) -> [bool; 12] {
    let o = |obsolete, utf8| rfc5322::Options { obsolete, utf8 };
    let m = |smtputf8, unregistered_tags, no_limits| rfc5321::Options { smtputf8, unregistered_tags, no_limits };
    [
        rfc5322::parse_addr_spec(s, o(false, false)).is_ok(),
        rfc5322::parse_addr_spec(s, o(true, false)).is_ok(),
        rfc5322::parse_mailbox(s, o(false, false)).is_ok(),
        rfc5322::parse_mailbox(s, o(true, false)).is_ok(),
        rfc5322::parse_addr_spec(s, o(false, true)).is_ok(),
        rfc5322::parse_addr_spec(s, o(true, true)).is_ok(),
        rfc5322::parse_mailbox(s, o(false, true)).is_ok(),
        rfc5322::parse_mailbox(s, o(true, true)).is_ok(),
        rfc5321::parse_mailbox(s, m(false, false, false)).is_ok(),
        rfc5321::parse_mailbox(s, m(true, false, false)).is_ok(),
        rfc5321::parse_mailbox(s, m(false, true, true)).is_ok(),
        html::is_valid_email(s),
    ]
}

#[test]
fn judgments_match_the_abnf_reference() {
    let record = digest::load(include_str!("data/spec-record.tsv"));
    let inputs = corpus::standard();
    let all: Vec<[bool; 12]> = inputs.iter().map(|s| flags(s)).collect();
    let mut members = [0usize; 12];
    for (j, name) in JUDGMENTS.iter().enumerate() {
        let enc: Vec<&[u8]> = all.iter().map(|f| if f[j] { b"1".as_slice() } else { b"0".as_slice() }).collect();
        members[j] = all.iter().filter(|f| f[j]).count();
        let got = digest::blocks(enc.iter().map(|e| Some(*e)));
        let want = &record[*name];
        assert_eq!(got.len(), want.len(), "{name}: corpus size changed; re-record (make verify-full)");
        for (b, (g, w)) in got.iter().zip(want).enumerate() {
            assert_eq!(g, w, "{name}: block {b} differs from the ABNF reference");
        }
    }
    println!(
        "spec: 12 judgments == the literal ABNF reading on all {} corpus strings (members: 5322 {}/{} obs, 5321 {}, smtputf8 {}, html {})",
        inputs.len(),
        members[0],
        members[1],
        members[8],
        members[9],
        members[11]
    );
}

fn addr(s: &str, obsolete: bool) -> Result<rfc5322::AddrSpec, rfc5322::Error> {
    rfc5322::parse_addr_spec(s, rfc5322::Options { obsolete, utf8: false })
}

fn mailbox(s: &str, obsolete: bool) -> Result<rfc5322::Mailbox, rfc5322::Error> {
    rfc5322::parse_mailbox(s, rfc5322::Options { obsolete, utf8: false })
}

#[test]
fn rfc5322_appendix_a() {
    // A.1.1, A.1.2, A.1.3, A.5 and A.6.3 mailboxes
    for s in [
        "John Doe <jdoe@machine.example>",
        "Mary Smith <mary@example.net>",
        "\"Joe Q. Public\" <john.q.public@example.com>",
        "Who? <one@y.test>",
        "<boss@nil.test>",
        "\"Giant; \\\"Big\\\" Box\" <sysservices@example.net>",
        "Pete <pete@silly.example>",
        "Pete(A nice \\) chap) <pete(his account)@silly.test(his host)>",
    ] {
        let m = mailbox(s, false).unwrap_or_else(|e| panic!("{s:?}: {e}"));
        assert!(!m.addr.obsolete, "{s:?}");
    }
    let m = mailbox("Pete(A nice \\) chap) <pete(his account)@silly.test(his host)>", false).unwrap();
    assert_eq!((m.addr.local.as_str(), m.addr.domain.to_string().as_str()), ("pete", "silly.test"));
    assert!(m.addr.cfws);
    let m = mailbox("\"Giant; \\\"Big\\\" Box\" <sysservices@example.net>", false).unwrap();
    assert_eq!(m.display_name.as_deref(), Some("Giant; \"Big\" Box"));
    // A.6.1 / A.6.2 / A.6.3: obsolete forms
    for s in [
        "Joe Q. Public <john.q.public@example.com>",
        "Mary Smith <@node.test:mary@example.net>",
        "John Doe <jdoe@machine(comment).  example>",
    ] {
        assert!(mailbox(s, false).is_err(), "{s:?} is obsolete");
        let m = mailbox(s, true).unwrap_or_else(|e| panic!("{s:?}: {e}"));
        assert!(m.addr.obsolete, "{s:?}");
    }
    // A.6.3 calls a whitespace-only line between "Mary Smith" and the angle
    // address obsolete, but the strict grammar already accepts it: the last
    // word's trailing CFWS and the angle-addr's leading CFWS hold one fold each.
    let m = mailbox("Mary Smith\r\n  \r\n          <mary@example.net>", false).unwrap();
    assert!(!m.addr.obsolete);
    let m = mailbox("Mary Smith <@node.test:mary@example.net>", true).unwrap();
    assert_eq!(m.route, ["node.test"]);
    let m = mailbox("John Doe <jdoe@machine(comment).  example>", true).unwrap();
    assert_eq!(m.addr.domain.to_string(), "machine.example");
}

#[test]
fn rfc5322_semantics() {
    let a = addr("\"a\\ b\"@example.com", false).unwrap();
    assert_eq!(a.local, "a b");
    assert!(a.quoted);
    let a = addr("a.\"b c\".d@x", true).unwrap();
    assert_eq!(a.local, "a.b c.d");
    assert!(a.obsolete);
    let a = addr("a@[ 1.2.3.4 ]", false).unwrap();
    assert_eq!(a.domain, rfc5322::Domain::Literal(" 1.2.3.4 ".into()));
    // erratum 1908: two folds in a row are obsolete FWS
    assert!(addr("a@b\r\n \r\n ", false).is_err());
    assert!(addr("a@b\r\n \r\n ", true).is_ok());
    // but two CFWS meet between display-name words, even in the strict grammar
    assert!(mailbox("a\r\n \r\n b <a@b>", false).is_ok());
    assert!(mailbox("a\r\n \r\n \r\n b <a@b>", false).is_err());
    assert!(mailbox("\r\n \r\n <a@b>", false).is_err());
    let e = addr("a..b@c", false).unwrap_err();
    assert_eq!(e.kind, rfc5322::ErrorKind::Dot);
    assert!(addr("a@b", false).is_ok());
    assert!(addr("é@b", false).is_err());
    assert!(rfc5322::parse_addr_spec("é@b", rfc5322::Options { obsolete: false, utf8: true }).is_ok());
}

#[test]
fn rfc5321_examples() {
    let ok = |s: &str| rfc5321::parse_mailbox(s, rfc5321::Options::default()).is_ok();
    for s in [
        "Postmaster@example.com",
        "\"Smith, John\"@example.com",
        "user@[192.0.2.1]",
        "user@[IPv6:2001:db8::1]",
        "user@[IPv6:2001:db8:1:2:3:4:192.0.2.1]",
        "user@[IPv6:::192.0.2.1]",
    ] {
        assert!(ok(s), "{s:?}");
    }
    for s in [
        "user@[IPv6:2001:db8::1:2:3:4:5:6]",
        "user@[192.0.2.256]",
        "user@example.com.",
        "user@-example.com",
        "(c)user@example.com",
        "user name@example.com",
        "\"a\\\u{1}\"@x",
    ] {
        assert!(!ok(s), "{s:?}");
    }
}
