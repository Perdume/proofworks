//! cspguard's small URL parser against urlguard's WHATWG URL parser (979/979
//! WPT `urltestdata`), on the URLs of the oracle corpus and on 60,000
//! generated special-scheme URLs and relative references.
//!
//! cspguard only needs what CSP matching reads: scheme, host, port, path and
//! query of http(s)/ws(s)/ftp URLs. Where cspguard accepts a URL, every one
//! of those must equal the WHATWG reading; where WHATWG rejects one, cspguard
//! must reject it too. Hosts that need IDNA processing are out of scope
//! (cspguard reports `NeedsIdna`; `urlguard` does that part).
use cspguard::Url;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[(self.next() as usize) % xs.len()]
    }
}

const SCHEMES: &[&str] =
    &["http://", "https://", "HTTP://", "ws://", "wss://", "ftp://", "http:", "https:/", "http:\\\\", "wss:///"];
const USERINFO: &[&str] = &["", "", "", "u@", "u:p@", "@", "a@b@", "%40@"];
const HOSTS: &[&str] = &[
    "a.test",
    "A.Test",
    "a.test.",
    "sub.a.test",
    "127.0.0.1",
    "0x7f.1",
    "2130706433",
    "0177.0.0.1",
    "127.1",
    "1.2.3",
    "[::1]",
    "[0:0:0:0:0:0:0:1]",
    "[::ffff:127.0.0.1]",
    "[1:2::3]",
    "[::]",
    "localhost",
    "LOCALHOST",
    "xn--ls8h.test",
    "a%41.test",
    "",
    "a b",
    "a<b",
    "1.2.3.4.5",
    "256.0.0.1",
    "0x100000000",
    "[1::2::3]",
    "a..test",
    "-a.test",
];
const PORTS: &[&str] = &["", "", "", ":80", ":443", ":8000", ":0080", ":", ":65535", ":65536", ":x", ":21", ":0"];
const PATHS: &[&str] = &[
    "",
    "/",
    "/r/x.js",
    "/r/../x",
    "/r/./x",
    "/r/%2e%2E/x",
    "/r/%2e/x",
    "\\r\\x",
    "/r//x",
    "/%7e/x",
    "/a%2fb",
    "/r/é",
    "/r/ x",
    "/r/\"x\"",
    "/r/<x>",
    "/r/x;y",
    "/..",
    "/./",
    "/a/b/../../..",
    "/r/%zz",
];
const QUERIES: &[&str] = &["", "", "?q", "?a=b&c", "?", "?é", "?a b", "?#"];
const FRAGS: &[&str] = &["", "", "#f", "#", "#a#b"];
const RELATIVE: &[&str] = &[
    "x.js",
    "./x",
    "../x",
    "/abs",
    "//other.test/p",
    "?q",
    "#f",
    "",
    "..",
    "a/../../b",
    "\\x",
    "//[::1]:81/",
    "http:x",
    "https:x",
    "HTTP://B.TEST",
    "data:,x",
    "%2e%2e/x",
];

fn check(
    input: &str,
    ours: Result<Url, cspguard::url::UrlError>,
    theirs: Result<urlguard::Url, urlguard::ParseError>,
) -> Result<(), String> {
    match (ours, theirs) {
        (Err(cspguard::url::UrlError::NeedsIdna), _) => Ok(()),
        (Err(_), Err(_)) => Ok(()),
        (Ok(o), Err(e)) => Err(format!("{input:?}: cspguard accepts ({o}), WHATWG rejects ({e:?})")),
        (Err(e), Ok(t)) => {
            // cspguard rejects only what WHATWG rejects, apart from IDNA.
            if t.scheme() == "file" || !urlguard::is_special_scheme(t.scheme()) {
                return Ok(());
            }
            Err(format!("{input:?}: cspguard rejects ({e}), WHATWG reads {}", t.href()))
        }
        (Ok(o), Ok(t)) => {
            if !matches!(t.scheme(), "http" | "https" | "ws" | "wss" | "ftp") {
                return Ok(());
            }
            let got = (
                o.scheme().to_string(),
                o.host().unwrap_or("").to_string(),
                o.port(),
                o.path().to_string(),
                o.query().map(str::to_string),
            );
            let want = (t.scheme().to_string(), t.hostname(), t.port(), t.pathname(), t.query().map(str::to_string));
            if got != want {
                return Err(format!("{input:?}:\n    cspguard {got:?}\n    WHATWG   {want:?}"));
            }
            Ok(())
        }
    }
}

#[test]
fn urls_match_whatwg() {
    let mut inputs: Vec<String> = Vec::new();
    // Every URL of the oracle corpus.
    let corpus = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/cases.jsonl")).unwrap();
    for line in corpus.lines() {
        for key in ["\"page\": \"", "\"url\": \"", "\"redirect\": \"", "\"parent\": \""] {
            if let Some(i) = line.find(key) {
                let rest = &line[i + key.len()..];
                inputs.push(rest[..rest.find('"').unwrap()].to_string());
            }
        }
    }
    let mut r = Lcg(0x5eed_c59a_0d00_0001);
    for _ in 0..40_000 {
        inputs.push(format!(
            "{}{}{}{}{}{}{}",
            r.pick(SCHEMES),
            r.pick(USERINFO),
            r.pick(HOSTS),
            r.pick(PORTS),
            r.pick(PATHS),
            r.pick(QUERIES),
            r.pick(FRAGS)
        ));
    }
    let mut bad = Vec::new();
    for s in &inputs {
        if let Err(e) = check(s, Url::parse(s), urlguard::Url::parse(s)) {
            bad.push(e);
        }
    }
    // Relative references against generated bases.
    let mut joins = 0;
    for _ in 0..20_000 {
        let base = format!(
            "{}{}{}{}",
            r.pick(&["http://", "https://", "wss://"]),
            r.pick(&HOSTS[..6]),
            r.pick(PORTS),
            r.pick(PATHS)
        );
        let rel = format!("{}{}", r.pick(RELATIVE), r.pick(QUERIES));
        let (Ok(b), Ok(tb)) = (Url::parse(&base), urlguard::Url::parse(&base)) else { continue };
        joins += 1;
        if let Err(e) = check(&format!("{base} + {rel}"), Url::join(&b, &rel), tb.join(&rel)) {
            bad.push(e);
        }
    }
    if !bad.is_empty() {
        for b in bad.iter().take(std::env::var("URL_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(20)) {
            eprintln!("{b}");
        }
        panic!("{} URLs read differently from WHATWG", bad.len());
    }
    println!("url: {} URLs and {joins} relative references read as the WHATWG parser reads them", inputs.len());
}
