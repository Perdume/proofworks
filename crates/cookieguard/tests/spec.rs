//! The examples of RFC 6265bis-22 §3.1 and §4.1.3, through the jar.
use cookieguard::jar::{GetContext, Jar, Origin, Rejected, SetContext};

const NOW: i64 = 1_600_000_000; // 2020-09-13, before the Expires of §3.1

fn https<'a>(host: &'a str, path: &'a str) -> Origin<'a> {
    Origin { host: host.as_bytes(), path: path.as_bytes(), secure: true }
}

fn set(jar: &mut Jar, o: &Origin<'_>, line: &str) -> Result<(), Rejected> {
    jar.set(line.as_bytes(), o, &SetContext::HTTP, NOW).map(|_| ())
}

fn sent(jar: &mut Jar, o: &Origin<'_>) -> String {
    String::from_utf8(jar.cookie_string(o, &GetContext::HTTP, NOW)).unwrap()
}

#[test]
fn section_3_1_examples() {
    let o = https("example.com", "/");
    let mut jar = Jar::new();
    set(&mut jar, &o, "SID=31d4d96e407aad42").unwrap();
    assert_eq!(sent(&mut jar, &o), "SID=31d4d96e407aad42");

    let mut jar = Jar::new();
    set(&mut jar, &o, "SID=31d4d96e407aad42; Path=/; Domain=example.com").unwrap();
    assert_eq!(sent(&mut jar, &https("www.example.com", "/")), "SID=31d4d96e407aad42");

    let mut jar = Jar::new();
    set(&mut jar, &o, "SID=31d4d96e407aad42; Path=/; Secure; HttpOnly").unwrap();
    set(&mut jar, &o, "lang=en-US; Path=/; Domain=example.com").unwrap();
    assert_eq!(sent(&mut jar, &o), "SID=31d4d96e407aad42; lang=en-US");
    // Only lang goes to a subdomain (SID is host-only).
    assert_eq!(sent(&mut jar, &https("www.example.com", "/")), "lang=en-US");

    set(&mut jar, &o, "lang=en-US; Expires=Wed, 09 Jun 2021 10:18:14 GMT").unwrap();
    assert_eq!(sent(&mut jar, &o), "SID=31d4d96e407aad42; lang=en-US; lang=en-US");

    // Removing the host-only lang cookie.
    set(&mut jar, &o, "lang=; Expires=Sun, 06 Nov 1994 08:49:37 GMT").unwrap();
    assert_eq!(sent(&mut jar, &o), "SID=31d4d96e407aad42; lang=en-US");
}

#[test]
fn section_4_1_3_prefix_examples() {
    let secure = https("site.example", "/");
    let insecure = Origin { host: b"site.example", path: b"/", secure: false };
    let cases: [(&Origin<'_>, &str, bool); 9] = [
        (&insecure, "__Secure-SID=12345; Domain=site.example", false),
        (&secure, "__Secure-SID=12345; Domain=site.example", false),
        (&secure, "__Secure-SID=12345; Secure; Domain=site.example", true),
        (&secure, "__Host-SID=12345", false),
        (&secure, "__Host-SID=12345; Secure", false),
        (&secure, "__Host-SID=12345; Domain=site.example", false),
        (&secure, "__Host-SID=12345; Domain=site.example; Path=/", false),
        (&secure, "__Host-SID=12345; Secure; Domain=site.example; Path=/", false),
        (&secure, "__Host-SID=12345; Secure; Path=/", true),
    ];
    for (o, line, ok) in cases {
        let mut jar = Jar::new();
        assert_eq!(set(&mut jar, o, line).is_ok(), ok, "{line}");
    }
    // §5.4: prefixes match case-insensitively; §5.7 step 22: no nameless
    // cookie may look prefixed.
    let mut jar = Jar::new();
    assert!(set(&mut jar, &secure, "__HOST-SID=1; Secure").is_err());
    assert!(set(&mut jar, &secure, "__host-sid=1; Secure; Path=/").is_ok());
    assert_eq!(set(&mut jar, &secure, "=__Host-SID=evil; Secure; Path=/"), Err(Rejected::NamelessPrefix));
    assert_eq!(set(&mut jar, &secure, "__Secure-SID=evil; Secure"), Ok(()));
}
