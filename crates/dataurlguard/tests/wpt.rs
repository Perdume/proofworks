//! Gate 2: WHATWG conformance against the checked-in WPT corpora
//! (web-platform-tests master 9886f6a3, see tests/data/README.md).
//! Every case must match; a WPT failure case must fail here too.

mod common;
use common::json::{Json, quote};
use dataurlguard::url::{self, UrlError};
use dataurlguard::{MimeType, base64};

fn load(name: &str) -> Json {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Json::parse(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn wpt_data_urls() {
    let corpus = load("data-urls.json");
    let (mut ok, mut fail_cases, mut bad) = (0, 0, Vec::new());
    for case in corpus.arr() {
        let a = case.arr();
        let input = a[0].str().unwrap();
        let got = dataurlguard::parse(input);
        if a[1].is_null() {
            fail_cases += 1;
            if got.is_ok() {
                bad.push(format!("{} should fail, got {:?}", quote(input), got));
            } else {
                ok += 1;
            }
            continue;
        }
        let want_mime = a[1].str().unwrap();
        let want_body = a[2].bytes();
        match got {
            Ok(d) if d.mime_type.to_string() == want_mime && d.body == want_body => ok += 1,
            other => bad.push(format!("{} want {want_mime} {want_body:?}, got {other:?}", quote(input))),
        }
    }
    println!("wpt data-urls.json: {ok}/{} match ({fail_cases} failure cases)", corpus.arr().len());
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn wpt_forgiving_base64() {
    let corpus = load("base64.json");
    let mut bad = Vec::new();
    for case in corpus.arr() {
        let a = case.arr();
        let input: Vec<u8> = a[0].str().unwrap().chars().map(|c| if (c as u32) < 256 { c as u8 } else { 0xFF }).collect();
        let got = base64::forgiving_decode(&input);
        let want = if a[1].is_null() { None } else { Some(a[1].bytes()) };
        if got != want {
            bad.push(format!("{} want {want:?} got {got:?}", quote(a[0].str().unwrap())));
        }
    }
    println!("wpt base64.json: {}/{} match", corpus.arr().len() - bad.len(), corpus.arr().len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn mime_corpus(name: &str) -> (usize, Vec<String>) {
    let corpus = load(name);
    let mut n = 0;
    let mut bad = Vec::new();
    for case in corpus.arr() {
        let Json::Obj(_) = case else { continue };
        n += 1;
        let input = case.get("input").unwrap().str().unwrap();
        let want = case.get("output").unwrap().str();
        let got = MimeType::parse(input).map(|m| m.to_string());
        if got.as_deref() != want {
            bad.push(format!("{} want {want:?} got {got:?}", quote(input)));
        }
    }
    (n, bad)
}

#[test]
fn wpt_mime_types() {
    for name in ["mime-types.json", "generated-mime-types.json"] {
        let (n, bad) = mime_corpus(name);
        println!("wpt {name}: {}/{n} match", n - bad.len());
        assert!(bad.is_empty(), "{name}: {}", bad.join("\n"));
    }
}

/// Every urltestdata.json case whose input carries a non-special scheme (the
/// base URL is then irrelevant), compared on all URL getters.
#[test]
fn wpt_url_non_special() {
    let corpus = load("urltestdata.json");
    let (mut n, mut failures) = (0, 0);
    let mut bad = Vec::new();
    for case in corpus.arr() {
        let Json::Obj(_) = case else { continue };
        let input = case.get("input").unwrap().str().unwrap();
        let got = url::parse(input);
        if matches!(got, Err(UrlError::NoScheme | UrlError::SpecialScheme)) {
            continue;
        }
        n += 1;
        if case.get("failure") == Some(&Json::Bool(true)) {
            failures += 1;
            if got.is_ok() {
                bad.push(format!("{} should fail, got {:?}", quote(input), got));
            }
            continue;
        }
        let Ok(u) = got else {
            bad.push(format!("{} failed: {got:?}", quote(input)));
            continue;
        };
        let field = |k: &str| case.get(k).unwrap().str().unwrap().to_string();
        let host = u.host.clone().unwrap_or_default();
        let port = u.port.map(|p| p.to_string()).unwrap_or_default();
        let hostport = if port.is_empty() { host.clone() } else { format!("{host}:{port}") };
        let search = match &u.query {
            Some(q) if !q.is_empty() => format!("?{q}"),
            _ => String::new(),
        };
        let hash = match &u.fragment {
            Some(f) if !f.is_empty() => format!("#{f}"),
            _ => String::new(),
        };
        let got_fields = [
            ("href", u.serialize(false)),
            ("protocol", format!("{}:", u.scheme)),
            ("username", u.username.clone()),
            ("password", u.password.clone()),
            ("host", hostport),
            ("hostname", host),
            ("port", port),
            ("pathname", u.pathname()),
            ("search", search),
            ("hash", hash),
        ];
        for (k, v) in got_fields {
            if field(k) != v {
                bad.push(format!("{} {k}: want {} got {}", quote(input), quote(&field(k)), quote(&v)));
            }
        }
    }
    println!("wpt urltestdata.json non-special absolute: {}/{n} match ({failures} failure cases)", n - bad.len());
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.join("\n"));
}
