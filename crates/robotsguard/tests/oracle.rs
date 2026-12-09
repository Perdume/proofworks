//! The models against the recorded oracles: google/robotstxt and five CPython
//! interpreters on every case of tests/data/oracle.txt
//! (research/robotsguard/gen_cases.py + oracle/run.py + record.py).
//!
//! Set ROBOTSGUARD_ORACLE to a run.py output file to check another record
//! (hex fields and full Google parse events instead of record.py's
//! percent-encoding and digest).

use robotsguard::python::{self, Version};
use robotsguard::{Dialect, Options, google};

const PY: [Version; 5] = [Version::Py312, Version::Py3138, Version::Py31315, Version::Py3141, Version::Py3145];

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// record.py's encoding: %XX for every byte outside 0x21..0x7E and for '%'.
fn unpct(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// FNV-1a 64 of the Google event string (record.py digests it the same way).
fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn py_file(p: &python::Parsed) -> String {
    match p.error {
        Some(python::PyError::UnicodeDecodeError) => "E UnicodeDecodeError".into(),
        Some(_) => "E ValueError".into(),
        None if p.sitemaps.is_empty() => "ok -".into(),
        None => {
            format!("ok {}", p.sitemaps.iter().map(|m| hex(&python::pystr::to_bytes(m))).collect::<Vec<_>>().join(","))
        }
    }
}

fn py_query(p: &python::Parsed, agent: &str, url: &str) -> String {
    let v = python::check_parsed(p, agent, url);
    match (&v.allowed, &v.reason) {
        (None, python::Reason::Error(python::PyError::UrlValueError)) => "E ValueError".into(),
        (None, _) => "E read".into(),
        (Some(a), _) => {
            let d = v.crawl_delay.as_ref().map_or("-".to_string(), |d| String::from_utf8(d.clone()).unwrap());
            let r = v.request_rate.as_ref().map_or("-".to_string(), |(a, b)| {
                format!("{}/{}", String::from_utf8(a.clone()).unwrap(), String::from_utf8(b.clone()).unwrap())
            });
            format!("{} {d} {r}", if *a { "A" } else { "D" })
        }
    }
}

#[test]
fn oracle() {
    let path = std::env::var("ROBOTSGUARD_ORACLE")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/oracle.txt").to_string());
    let text = std::fs::read_to_string(&path).unwrap();
    let mut body: Vec<u8> = Vec::new();
    let mut lines: Vec<google::Line> = Vec::new();
    let mut parsed: Vec<python::Parsed> = Vec::new();
    let mut fails = [0usize; 6];
    let mut shown = 0;
    let (mut files, mut queries) = (0usize, 0usize);
    let mut differ = 0usize;
    let mut raw_format = false; // run.py output (hex, full events) vs record.py
    let decode = |s: &str, raw: bool| if raw { unhex(s) } else { unpct(s) };
    for (n, rec) in text.lines().enumerate() {
        let cols: Vec<&str> = rec.split('\t').collect();
        assert_eq!(cols.len(), 7, "line {}: {} columns", n + 1, cols.len());
        let mut got: Vec<String> = Vec::with_capacity(6);
        if let Some(h) = cols[0].strip_prefix("F ") {
            files += 1;
            raw_format = !(cols[1].len() == 16 && !cols[1].contains(':'));
            body = decode(h, raw_format);
            lines = google::parse(&body);
            parsed = PY.iter().map(|&v| python::parse(&body, v)).collect();
            let ev = google::events(&lines);
            let ev = ev.strip_prefix(' ').unwrap_or(&ev).to_string();
            got.push(if raw_format { ev } else { fnv(&ev) });
            got.extend(parsed.iter().map(py_file));
        } else {
            queries += 1;
            let mut it = cols[0][2..].split(' ');
            let agent = String::from_utf8(decode(it.next().unwrap(), raw_format)).unwrap();
            let url = String::from_utf8(decode(it.next().unwrap_or(""), raw_format)).unwrap();
            let v = google::check_lines(&lines, &[agent.as_bytes()], url.as_bytes());
            got.push(format!("{} {} {}", v.allowed as u8, v.matching_line, v.ever_seen_specific_agent as u8));
            got.extend(parsed.iter().map(|p| py_query(p, &agent, &url)));
            let first = cols[1].starts_with('1');
            if cols[2..].iter().any(|c| c.starts_with('E') || c.starts_with('A') != first) {
                differ += 1;
            }
            // The public API agrees with the per-model calls.
            let all = robotsguard::check_all(&body, &agent, &url, &Options { googlebot_size_limit: false });
            assert_eq!(all[0].allowed, Some(v.allowed));
            for a in &all[1..] {
                let Dialect::Python(ver) = a.dialect else { unreachable!() };
                let k = PY.iter().position(|&x| x == ver).unwrap();
                assert_eq!(a.allowed, python::check_parsed(&parsed[k], &agent, &url).allowed);
            }
        }
        for k in 0..6 {
            if got[k] != cols[k + 1] {
                fails[k] += 1;
                if shown < 12 {
                    shown += 1;
                    let who = if k == 0 { "google".to_string() } else { format!("{:?}", PY[k - 1]) };
                    eprintln!(
                        "line {} {who}: model {:?} oracle {:?}\n  body {:?}\n  case {}",
                        n + 1,
                        got[k],
                        cols[k + 1],
                        String::from_utf8_lossy(&body),
                        if rec.starts_with('Q') {
                            let mut it = cols[0][2..].split(' ');
                            format!(
                                "agent {:?} url {:?}",
                                String::from_utf8_lossy(&decode(it.next().unwrap(), raw_format)),
                                String::from_utf8_lossy(&decode(it.next().unwrap_or(""), raw_format))
                            )
                        } else {
                            "parse".to_string()
                        }
                    );
                }
            }
        }
    }
    println!(
        "oracle: {files} files, {queries} queries: google + 5 CPython models identical to the oracles \
         ({differ} queries where the readers disagree)"
    );
    assert_eq!(fails, [0; 6], "mismatches per oracle (google, 3.12, 3.13.8, 3.13.15, 3.14.1, 3.14.5)");
}
