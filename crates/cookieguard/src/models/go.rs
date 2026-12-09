//! Go `net/http` (1.24): `readCookies` behind `Request.Cookies`
//! (src/net/http/cookie.go).

use super::Pair;
use crate::text::is_tchar;
use alloc::vec::Vec;

/// textproto.TrimString: ASCII space, tab, CR, LF.
fn trim(s: &[u8]) -> &[u8] {
    let sp = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
    let a = s.iter().position(|b| !sp(b)).unwrap_or(s.len());
    let e = s.iter().rposition(|b| !sp(b)).map_or(a, |i| i + 1);
    &s[a..e]
}

/// validCookieValueByte.
fn value_byte(b: u8) -> bool {
    (0x20..0x7f).contains(&b) && b != b'"' && b != b';' && b != b'\\'
}

pub(super) fn parse(header: &[u8]) -> Vec<Pair> {
    let mut out = Vec::new();
    let mut line = trim(header);
    while !line.is_empty() {
        let (part, rest) = match line.iter().position(|&b| b == b';') {
            Some(i) => (&line[..i], &line[i + 1..]),
            None => (line, &line[line.len()..]),
        };
        line = rest;
        let part = trim(part);
        if part.is_empty() {
            continue;
        }
        let (name, val) = match part.iter().position(|&b| b == b'=') {
            Some(i) => (&part[..i], &part[i + 1..]),
            None => (part, &part[part.len()..]),
        };
        let name = trim(name);
        // isCookieNameValid: non-empty, every rune a token rune (non-ASCII never is).
        if name.is_empty() || !name.iter().all(|&b| is_tchar(b)) {
            continue;
        }
        // parseCookieValue(val, true).
        let val =
            if val.len() > 1 && val[0] == b'"' && val[val.len() - 1] == b'"' { &val[1..val.len() - 1] } else { val };
        if !val.iter().all(|&b| value_byte(b)) {
            continue;
        }
        out.push((name.to_vec(), Some(val.to_vec())));
    }
    out
}
