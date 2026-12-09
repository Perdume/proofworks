//! The backend models against the recorded real parsers
//! (tests/data/oracle-record.tsv: go1.24.7 net/url, CPython 3.13.18
//! urllib.parse, urllib3 2.8.0, requests 2.34.2, node 22 WHATWG URL),
//! input by input.
mod common;
use common::{esc_bytes, esc_rec, rows, unesc};
use urlguard::models::{go, python, requests, urllib3};
use urlguard::Url;

const E: &str = "\\E";
const N: &str = "\\N";

fn go_reading(input: &str) -> (String, String) {
    match go::parse(input) {
        Ok(u) => (esc_bytes(u.hostname()), esc_bytes(u.port())),
        Err(_) => (E.into(), E.into()),
    }
}

fn py_reading(input: &str) -> (String, String) {
    match python::urlsplit(input) {
        Ok(u) => (
            u.hostname().map(|h| esc_rec(&h)).unwrap_or_else(|| N.into()),
            match u.port() {
                Ok(None) => N.into(),
                Ok(Some(p)) => p.to_string(),
                Err(_) => E.into(),
            },
        ),
        Err(_) => (E.into(), E.into()),
    }
}

fn whatwg_reading(input: &str) -> (String, String, String) {
    match Url::parse(input) {
        Ok(u) => (esc_rec(&u.hostname()), esc_rec(&u.port_str()), esc_rec(&u.href())),
        Err(_) => (E.into(), E.into(), E.into()),
    }
}

#[test]
fn go_and_python_models_match_recorded_parsers() {
    let rows = rows("oracle-record.tsv");
    let (mut gbad, mut pbad) = (Vec::new(), Vec::new());
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let g = go_reading(&input);
        if (g.0.as_str(), g.1.as_str()) != (r[4].as_str(), r[5].as_str()) {
            gbad.push(format!("{}: model {:?}, go {:?}", r[0], g, (&r[4], &r[5])));
        }
        let p = py_reading(&input);
        if (p.0.as_str(), p.1.as_str()) != (r[6].as_str(), r[7].as_str()) {
            pbad.push(format!("{}: model {:?}, python {:?}", r[0], p, (&r[6], &r[7])));
        }
    }
    for f in gbad.iter().take(15).chain(pbad.iter().take(15)) {
        println!("  {f}");
    }
    println!("go model: {}/{} inputs identical to go1.24.7 net/url", rows.len() - gbad.len(), rows.len());
    println!("python model: {}/{} inputs identical to CPython 3.13.18 urllib", rows.len() - pbad.len(), rows.len());
    assert!(gbad.is_empty() && pbad.is_empty());
}

fn u3_reading(input: &str) -> (String, String) {
    match urllib3::parse_url(input) {
        Ok(u) => (
            u.host.as_deref().map(esc_rec).unwrap_or_else(|| N.into()),
            u.port.map(|p| p.to_string()).unwrap_or_else(|| N.into()),
        ),
        Err(_) => (E.into(), E.into()),
    }
}

fn rq_reading(input: &str) -> (String, String) {
    match requests::destination(input) {
        Ok(d) => (esc_rec(&d.host), d.port.to_string()),
        Err(_) => (E.into(), E.into()),
    }
}

#[test]
fn urllib3_and_requests_models_match_recorded_clients() {
    let rows = rows("oracle-record.tsv");
    let (mut ubad, mut rbad) = (Vec::new(), Vec::new());
    let mut connects = 0;
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let u = u3_reading(&input);
        if (u.0.as_str(), u.1.as_str()) != (r[8].as_str(), r[9].as_str()) {
            ubad.push(format!("{}: model {:?}, urllib3 {:?}", r[0], u, (&r[8], &r[9])));
        }
        let q = rq_reading(&input);
        if (q.0.as_str(), q.1.as_str()) != (r[10].as_str(), r[11].as_str()) {
            rbad.push(format!("{}: model {:?}, requests {:?}", r[0], q, (&r[10], &r[11])));
        }
        connects += usize::from(r[10] != E);
    }
    for f in ubad.iter().take(15).chain(rbad.iter().take(15)) {
        println!("  {f}");
    }
    println!("urllib3 model: {}/{} inputs identical to urllib3 2.8.0 parse_url", rows.len() - ubad.len(), rows.len());
    println!(
        "requests model: {}/{} inputs identical to requests 2.34.2 (getaddrinfo host and port; {connects} connect)",
        rows.len() - rbad.len(),
        rows.len()
    );
    assert!(ubad.is_empty() && rbad.is_empty());
}

#[test]
fn urllib3_idna2008_model_matches_recorded_clients() {
    let rows = rows("pyclients-idna-record.tsv");
    let mut bad = Vec::new();
    let (mut xn, mut err) = (0, 0);
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let (u, q) = (u3_reading(&input), rq_reading(&input));
        if (u.0.as_str(), u.1.as_str(), q.0.as_str(), q.1.as_str()) != (r[1].as_str(), r[2].as_str(), r[3].as_str(), r[4].as_str()) {
            bad.push(format!("{}: model {:?} {:?}, real {:?}", r[0], u, q, &r[1..5]));
        }
        xn += usize::from(r[1].contains("xn--"));
        err += usize::from(r[1] == E);
    }
    for f in bad.iter().take(25) {
        println!("  {f}");
    }
    println!(
        "urllib3+idna model: {}/{} IDNA inputs identical to urllib3 2.8.0 + idna 3.20 and requests 2.34.2 ({xn} A-labels, {err} rejected)",
        rows.len() - bad.len(),
        rows.len()
    );
    assert!(bad.is_empty());
}

/// The numeric hosts requests connects to: `key_of_resolved` (glibc
/// inet_aton / inet_pton rules) against the address the real
/// `getaddrinfo(host, AI_NUMERICHOST)` returned (column rq.addr).
#[test]
fn resolver_numeric_hosts_match_getaddrinfo() {
    let mut n = (0, 0);
    for (file, host, addr) in [("oracle-record.tsv", 10, 12), ("pyclients-idna-record.tsv", 3, 5)] {
        for r in rows(file) {
            if r[host] == E {
                continue;
            }
            let h = unesc(&r[host]).unwrap();
            let got = urlguard::key_of_resolved(&h);
            let numeric = matches!(got, urlguard::HostKey::Ipv4(_) | urlguard::HostKey::Ipv6(_));
            if r[addr] == N {
                assert!(!numeric || h.contains('%'), "{h:?}: model reads {got}, getaddrinfo says not numeric");
            } else {
                assert_eq!(got, urlguard::key_of_text(r[addr].as_bytes()), "{h:?} vs getaddrinfo {}", r[addr]);
                n.1 += 1;
            }
            n.0 += 1;
        }
    }
    println!("resolver model: {} requests destinations, {} numeric, all as glibc getaddrinfo reads them", n.0, n.1);
}

/// Node 22 implements an older URL Standard. Every difference must be one
/// of these four documented spec changes or Node bugs; anything else fails.
fn explain(input: &str, ours: &(String, String, String), node: (&str, &str, &str)) -> Option<&'static str> {
    let u = Url::parse(input).ok()?;
    let href = &ours.2;
    // A. URL Standard 2026 "domain parser": an ASCII domain is only
    //    lowercased; Node runs UTS #46 on xn-- labels and fails.
    if node.0 == E && matches!(u.host(), Some(urlguard::Host::Domain(d)) if d.split('.').any(|l| l.starts_with("xn--"))) {
        return Some("A ascii-xn--");
    }
    if (ours.0.as_str(), ours.1.as_str()) != (node.0, node.1) {
        return None;
    }
    // B. opaque-path rule: a space before ? or # becomes %20.
    if u.has_opaque_path() && (href.replace("%20?", " ?").replace("%20#", " #") == node.2) {
        return Some("B opaque-path-space");
    }
    // C. U+005E (^) joined the path percent-encode set.
    if href.contains("%5E") && input.contains('^') && href.replace("%5E", "^") == node.2 {
        return Some("C caret-in-path");
    }
    // D. Node bug: non-special "/.." must leave path [""] ("/usr/.." -> "/").
    let p = u.pathname();
    let tail_len = p.len() + u.search().len() + u.hash().len() + usize::from(u.query() == Some("")) + usize::from(u.fragment() == Some(""));
    let path_end = href.len() - (tail_len - p.len());
    if !urlguard::is_special_scheme(u.scheme()) && p.ends_with('/') {
        let cut = format!("{}{}", &href[..path_end - 1], &href[path_end..]);
        if cut == node.2 {
            return Some("D non-special-dotdot");
        }
    }
    // E. Node bug: shortening a file: path keeps a first segment that only
    //    *starts* with a drive letter ("file:///u:x/.." -> "file:///u:x/",
    //    the standard gives "file:///": "u:x" is not a drive letter).
    if u.scheme() == "file" {
        if let Some(rest) = node.2.strip_prefix("file:///") {
            let seg = rest.split('/').next().unwrap_or("");
            let b = seg.as_bytes();
            if b.len() > 2 && b[0].is_ascii_alphabetic() && (b[1] == b':' || b[1] == b'|') {
                return Some("E file-drive-prefix");
            }
        }
    }
    None
}

#[test]
fn whatwg_vs_node() {
    let rows = rows("oracle-record.tsv");
    let mut unexplained = Vec::new();
    let mut classes: std::collections::BTreeMap<&str, usize> = Default::default();
    let mut same = 0;
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let w = whatwg_reading(&input);
        if (w.0.as_str(), w.1.as_str(), w.2.as_str()) == (r[1].as_str(), r[2].as_str(), r[3].as_str()) {
            same += 1;
            continue;
        }
        match explain(&input, &w, (&r[1], &r[2], &r[3])) {
            Some(c) => *classes.entry(c).or_default() += 1,
            None => unexplained.push(format!("{}: urlguard {:?}, node {:?}", r[0], w, (&r[1], &r[2], &r[3]))),
        }
    }
    for f in &unexplained {
        println!("  {f}");
    }
    println!("whatwg vs node 22: {same}/{} identical; differences by documented class: {classes:?}; unexplained: {}", rows.len(), unexplained.len());
    assert!(unexplained.is_empty());
}
