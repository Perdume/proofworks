//! Shared test helpers: the IdnaTestV2.txt parser.
#![allow(dead_code)]

use idnaguard::uts46::{Error, Errors};

pub struct Case {
    pub line: usize,
    pub source: String,
    pub to_unicode: String,
    pub to_unicode_status: Errors,
    pub to_ascii_n: String,
    pub to_ascii_n_status: Errors,
    pub to_ascii_t: String,
    pub to_ascii_t_status: Errors,
}

/// Unescapes `\uXXXX` and `\x{X..}`. `None` for lone surrogates (Rust strings
/// cannot hold them; the file says such lines may be skipped).
pub fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' && i + 1 < b.len() && b[i + 1] == 'u' {
            let hex: String = b[i + 2..i + 6].iter().collect();
            let v = u32::from_str_radix(&hex, 16).unwrap();
            out.push(char::from_u32(v)?);
            i += 6;
        } else if b[i] == '\\' && i + 1 < b.len() && b[i + 1] == 'x' && b.get(i + 2) == Some(&'{') {
            let end = b[i..].iter().position(|&c| c == '}').unwrap() + i;
            let hex: String = b[i + 3..end].iter().collect();
            out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap())?);
            i = end + 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

fn field(s: &str) -> Option<Option<String>> {
    let s = s.trim();
    if s.is_empty() {
        return Some(None);
    }
    if s == "\"\"" {
        return Some(Some(String::new()));
    }
    unescape(s).map(Some)
}

fn status(s: &str) -> Option<Errors> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let inner = s.trim_start_matches('[').trim_end_matches(']');
    let mut e = Errors::NONE;
    for code in inner.split(',') {
        let code = code.trim();
        if code.is_empty() {
            continue;
        }
        e.insert(Error::from_code(code).unwrap_or_else(|| panic!("unknown status {code}")));
    }
    Some(e)
}

/// Parses IdnaTestV2.txt. Returns the cases and the number of skipped lines.
pub fn parse(text: &str) -> (Vec<Case>, usize) {
    let mut cases = Vec::new();
    let mut skipped = 0;
    for (n, raw) in text.lines().enumerate() {
        let line = match raw.find('#') {
            Some(i) => &raw[..i],
            None => raw,
        };
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(';').collect();
        assert!(cols.len() >= 7, "line {}: {raw}", n + 1);
        let parsed = (|| {
            let source = field(cols[0])?.unwrap_or_default();
            let to_unicode = field(cols[1])?.unwrap_or_else(|| source.clone());
            let tus = status(cols[2]).unwrap_or(Errors::NONE);
            let to_ascii_n = field(cols[3])?.unwrap_or_else(|| to_unicode.clone());
            let tans = status(cols[4]).unwrap_or(tus);
            let to_ascii_t = field(cols[5])?.unwrap_or_else(|| to_ascii_n.clone());
            let tats = status(cols[6]).unwrap_or(tans);
            Some(Case {
                line: n + 1,
                source,
                to_unicode,
                to_unicode_status: tus,
                to_ascii_n,
                to_ascii_n_status: tans,
                to_ascii_t,
                to_ascii_t_status: tats,
            })
        })();
        match parsed {
            Some(c) => cases.push(c),
            None => skipped += 1,
        }
    }
    (cases, skipped)
}

/// Removes the status codes that a disabled flag turns off (IdnaTestV2.txt header).
pub fn without(mut e: Errors, codes: &[Error]) -> Errors {
    for &c in codes {
        e.remove(c);
    }
    e
}

/// Unescapes `\u{X}` (the test-data TSV escaping).
pub fn unescape_braces(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\\u{") {
        out.push_str(&rest[..i]);
        let end = rest[i..].find('}').unwrap() + i;
        out.push(char::from_u32(u32::from_str_radix(&rest[i + 3..end], 16).unwrap()).unwrap());
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}
