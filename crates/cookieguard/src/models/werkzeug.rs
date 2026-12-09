//! Werkzeug 3.1 `werkzeug.sansio.http.parse_cookie`, which Flask's
//! `request.cookies` calls with the Latin-1 header string:
//!
//! ```text
//! _cookie_re = [ \t]*([^ \t=";]+)(?:[ \t]*=[ \t]*("(?:[^\\"]|\\.)*"|[^ \t";]*))?[ \t]*(?:;|\Z)
//! ```
//!
//! A match that fails skips to after the next `;`. A quoted value is
//! UTF-8-encoded, backslash-unescaped (`\ooo` octal, `\c`), and decoded as
//! UTF-8 with replacement. The result is a `MultiDict`, listed here as
//! `items(multi=True)`: names in first-seen order, each with all its values.

use super::{Pair, push_char};
use alloc::string::String;
use alloc::vec::Vec;

fn sp(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// One match at `pos`: (key, value, end).
/// Key span, value span (if any), end of the match.
type Match = ((usize, usize), Option<(usize, usize)>, usize);

fn matches(s: &[u8], pos: usize) -> Option<Match> {
    let mut i = pos;
    while i < s.len() && sp(s[i]) {
        i += 1;
    }
    let ks = i;
    while i < s.len() && !matches!(s[i], b' ' | b'\t' | b'=' | b'"' | b';') {
        i += 1;
    }
    if i == ks {
        return None;
    }
    let ke = i;
    let tail = |mut t: usize| -> Option<usize> {
        while t < s.len() && sp(s[t]) {
            t += 1;
        }
        if t == s.len() {
            Some(t)
        } else if s[t] == b';' {
            Some(t + 1)
        } else {
            None
        }
    };
    // The optional value group.
    let mut q = ke;
    while q < s.len() && sp(s[q]) {
        q += 1;
    }
    if s.get(q) == Some(&b'=') {
        let mut v = q + 1;
        while v < s.len() && sp(s[v]) {
            v += 1;
        }
        // Quoted alternative.
        if s.get(v) == Some(&b'"') {
            let mut j = v + 1;
            let close = loop {
                match s.get(j) {
                    None => break None,
                    Some(b'"') => break Some(j + 1),
                    Some(b'\\') if s.get(j + 1).is_some_and(|&c| c != b'\n') => j += 2,
                    Some(b'\\') => break None,
                    Some(_) => j += 1,
                }
            };
            if let Some(e) = close {
                if let Some(end) = tail(e) {
                    return Some(((ks, ke), Some((v, e)), end));
                }
            }
        }
        // Token alternative (maximal; a shorter one never reaches the tail).
        let e = v + s[v..].iter().take_while(|&&b| !matches!(b, b' ' | b'\t' | b'"' | b';')).count();
        if let Some(end) = tail(e) {
            return Some(((ks, ke), Some((v, e)), end));
        }
        // Giving back the spaces after '=' leaves an empty token followed by
        // what failed above, so the group fails.
    }
    tail(ke).map(|end| ((ks, ke), None, end))
}

/// The quoted-value branch: `\ooo` and `\c` on the UTF-8 bytes, then
/// `decode(errors="replace")`.
fn unslash(inner: &[u8]) -> Vec<u8> {
    // Latin-1 code points as UTF-8.
    let mut enc = Vec::with_capacity(inner.len() * 2);
    for &b in inner {
        let mut buf = [0u8; 4];
        enc.extend_from_slice(char::from(b).encode_utf8(&mut buf).as_bytes());
    }
    let s = &enc;
    let mut bytes = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' {
            let oct = |j: usize, hi: u8| s.get(j).is_some_and(|&b| (b'0'..=hi).contains(&b));
            if oct(i + 1, b'3') && oct(i + 2, b'7') && oct(i + 3, b'7') {
                bytes.push((s[i + 1] - b'0') * 64 + (s[i + 2] - b'0') * 8 + (s[i + 3] - b'0'));
                i += 4;
                continue;
            }
            if let Some(&c) = s.get(i + 1).filter(|&&c| c != b'\n') {
                bytes.push(c);
                i += 2;
                continue;
            }
        }
        bytes.push(s[i]);
        i += 1;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::with_capacity(bytes.len());
    for c in text.chars() {
        push_char(&mut out, c);
    }
    out
}

pub(super) fn parse(s: &[u8]) -> Vec<Pair> {
    let mut items: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut pos = 0;
    if !s.is_empty() {
        loop {
            match matches(s, pos) {
                None => match s[pos.min(s.len())..].iter().position(|&b| b == b';') {
                    Some(i) => pos = pos + i + 1,
                    None => break,
                },
                Some(((ks, ke), val, end)) => {
                    pos = end;
                    let v = match val {
                        None => Vec::new(),
                        Some((a, b)) => {
                            let v = &s[a..b];
                            if v.len() >= 2 && v[0] == b'"' && v[v.len() - 1] == b'"' {
                                unslash(&v[1..v.len() - 1])
                            } else {
                                v.to_vec()
                            }
                        }
                    };
                    items.push((s[ks..ke].to_vec(), v));
                }
            }
        }
    }
    // MultiDict(items).items(multi=True): grouped by key, first-seen order.
    let mut out: Vec<Pair> = Vec::with_capacity(items.len());
    let mut done = alloc::vec![false; items.len()];
    for i in 0..items.len() {
        if done[i] {
            continue;
        }
        for j in i..items.len() {
            if !done[j] && items[j].0 == items[i].0 {
                done[j] = true;
                out.push((items[j].0.clone(), Some(items[j].1.clone())));
            }
        }
    }
    out
}
