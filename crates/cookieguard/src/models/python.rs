//! Python: `http.cookies.SimpleCookie.load` (3.13, Lib/http/cookies.py) and
//! Django's `parse_cookie` (6.1, django/http/cookie.py). Both get the header
//! as a Latin-1 string from WSGI or ASGI, so one byte is one code point.

use super::{Output, Pair};
use alloc::vec::Vec;

/// `\s` with re.ASCII.
fn is_s(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

/// `\w` with re.ASCII.
fn is_w(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// _LegalKeyChars: `\w\d!#%&'~_`><@,:/\$\*\+\-\.\^\|\)\(\?\}\{\=`
fn is_key_char(b: u8) -> bool {
    is_w(b) || b"!#%&'~_`><@,:/$*+-.^|)(?}{=".contains(&b)
}

/// _LegalValueChars: _LegalKeyChars plus `[` and `]`.
fn is_value_char(b: u8) -> bool {
    is_key_char(b) || b == b'[' || b == b']'
}

/// _LegalChars, for `_is_legal_key`.
fn is_legal_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~:".contains(&b)
}

/// `str.isspace()` for code points up to U+00FF.
fn is_py_space(b: u8) -> bool {
    matches!(b, 0x09..=0x0D | 0x1C..=0x1F | 0x20 | 0x85 | 0xA0)
}

fn py_strip(s: &[u8]) -> &[u8] {
    let a = s.iter().position(|&b| !is_py_space(b)).unwrap_or(s.len());
    let e = s.iter().rposition(|&b| !is_py_space(b)).map_or(a, |i| i + 1);
    &s[a..e]
}

/// `http.cookies._unquote`: strip one pair of double quotes, then replace
/// `\ooo` (octal, first digit 0-3) and `\c` (any code point but newline).
pub(super) fn unquote(s: &[u8]) -> Vec<u8> {
    if s.len() < 2 || s[0] != b'"' || s[s.len() - 1] != b'"' {
        return s.to_vec();
    }
    let s = &s[1..s.len() - 1];
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' {
            let oct = |j: usize, hi: u8| s.get(j).is_some_and(|&b| (b'0'..=hi).contains(&b));
            if oct(i + 1, b'3') && oct(i + 2, b'7') && oct(i + 3, b'7') {
                out.push((s[i + 1] - b'0') * 64 + (s[i + 2] - b'0') * 8 + (s[i + 3] - b'0'));
                i += 4;
                continue;
            }
            if let Some(&c) = s.get(i + 1).filter(|&&c| c != b'\n') {
                out.push(c);
                i += 2;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// Django `parse_cookie`.
pub(super) fn django(header: &[u8]) -> Vec<Pair> {
    let mut out: Vec<Pair> = Vec::new();
    for chunk in header.split(|&b| b == b';') {
        let (k, v) = match chunk.iter().position(|&b| b == b'=') {
            Some(i) => (&chunk[..i], &chunk[i + 1..]),
            None => (&chunk[..0], chunk),
        };
        let (k, v) = (py_strip(k), py_strip(v));
        if k.is_empty() && v.is_empty() {
            continue;
        }
        let v = unquote(v);
        match out.iter_mut().find(|(n, _)| n == k) {
            Some(p) => p.1 = Some(v),
            None => out.push((k.to_vec(), Some(v))),
        }
    }
    out
}

/// One match of `_CookiePattern` at `i`: (key range, value range, end).
type Match = ((usize, usize), Option<(usize, usize)>, usize);

struct Pat<'a> {
    s: &'a [u8],
}

impl Pat<'_> {
    fn skip_s(&self, mut i: usize) -> usize {
        while i < self.s.len() && is_s(self.s[i]) {
            i += 1;
        }
        i
    }

    /// `\s*(\s+|;|$)` at `t`: where the match ends.
    fn tail(&self, t: usize) -> Option<usize> {
        let r = self.skip_s(t);
        if r < self.s.len() && self.s[r] == b';' {
            Some(r + 1)
        } else if r == self.s.len() || r > t {
            Some(r)
        } else {
            None
        }
    }

    /// Ends of `(\w{3,6}day|\w{3}),\s[\w\d\s-]{9,11}\s[\d:]{8}\sGMT` at `q`, in
    /// the order the regex engine tries them.
    fn dates(&self, q: usize) -> Vec<usize> {
        let s = self.s;
        let mut ends = Vec::new();
        let run = s[q..].iter().take_while(|&&b| is_w(b)).count();
        let mut firsts = Vec::new();
        for m in (3..=6).rev() {
            if m <= run && s.get(q + m..q + m + 3) == Some(b"day") {
                firsts.push(q + m + 3);
            }
        }
        if run >= 3 {
            firsts.push(q + 3);
        }
        for e1 in firsts {
            if s.get(e1) != Some(&b',') || !s.get(e1 + 1).is_some_and(|&b| is_s(b)) {
                continue;
            }
            let st = e1 + 2;
            let class = |b: u8| is_w(b) || is_s(b) || b == b'-';
            let avail = s[st.min(s.len())..].iter().take_while(|&&b| class(b)).count();
            for l in (9..=11).rev() {
                if l > avail {
                    continue;
                }
                let x = st + l;
                if !s.get(x).is_some_and(|&b| is_s(b)) {
                    continue;
                }
                let t = x + 1;
                if t + 8 > s.len() || !s[t..t + 8].iter().all(|&b| b.is_ascii_digit() || b == b':') {
                    continue;
                }
                let g = t + 8;
                if s.get(g).is_some_and(|&b| is_s(b)) && s.get(g + 1..g + 4) == Some(b"GMT") {
                    ends.push(g + 4);
                }
            }
        }
        ends
    }

    /// The optional `\s*=\s*(?P<val>...)` group at `q`, followed by the tail.
    fn group(&self, q: usize) -> Option<((usize, usize), usize)> {
        let s = self.s;
        let q1 = self.skip_s(q);
        if s.get(q1) != Some(&b'=') {
            return None;
        }
        let q2max = self.skip_s(q1 + 1);
        let mut q2 = q2max;
        loop {
            // Quoted string.
            if s.get(q2) == Some(&b'"') {
                let mut j = q2 + 1;
                let close = loop {
                    match s.get(j) {
                        None => break None,
                        Some(b'"') => break Some(j + 1),
                        Some(b'\\') => {
                            if s.get(j + 1).is_some_and(|&b| b != b'\n') {
                                j += 2;
                            } else {
                                break None;
                            }
                        }
                        Some(_) => j += 1,
                    }
                };
                if let Some(e) = close {
                    if let Some(end) = self.tail(e) {
                        return Some(((q2, e), end));
                    }
                }
            }
            // The Expires date special case.
            for e in self.dates(q2) {
                if let Some(end) = self.tail(e) {
                    return Some(((q2, e), end));
                }
            }
            // [_LegalValueChars]*
            let e = q2 + s[q2..].iter().take_while(|&&b| is_value_char(b)).count();
            if let Some(end) = self.tail(e) {
                return Some(((q2, e), end));
            }
            if q2 == q1 + 1 {
                return None;
            }
            q2 -= 1;
        }
    }

    fn matches(&self, i: usize) -> Option<Match> {
        let s = self.s;
        let p = self.skip_s(i);
        let mut k = p;
        while k < s.len() && is_key_char(s[k]) {
            k += 1;
            if let Some((val, end)) = self.group(k) {
                return Some(((p, k), Some(val), end));
            }
            if let Some(end) = self.tail(k) {
                return Some(((p, k), None, end));
            }
        }
        None
    }
}

/// Morsel._reserved
fn reserved(key: &[u8]) -> bool {
    const R: [&[u8]; 9] =
        [b"expires", b"path", b"comment", b"domain", b"max-age", b"secure", b"httponly", b"version", b"samesite"];
    R.iter().any(|r| key.eq_ignore_ascii_case(r))
}

fn has_ctl(s: &[u8]) -> bool {
    s.iter().any(|&b| b < 0x20 || b == 0x7F)
}

/// `SimpleCookie().load(header)`.
pub(super) fn simple_cookie(header: &[u8]) -> Output {
    enum Item {
        Attr(Vec<u8>, Option<Vec<u8>>),
        Kv(Vec<u8>, Vec<u8>, Vec<u8>),
    }
    let pat = Pat { s: header };
    let mut i = 0;
    let mut items = Vec::new();
    let mut morsel_seen = false;
    while i < header.len() {
        let Some(((ks, ke), val, end)) = pat.matches(i) else { break };
        i = end;
        let key = &header[ks..ke];
        let value = val.map(|(a, b)| &header[a..b]);
        if key[0] == b'$' {
            if !morsel_seen {
                continue;
            }
            items.push(Item::Attr(key[1..].to_vec(), value.map(<[u8]>::to_vec)));
        } else if reserved(key) {
            if !morsel_seen {
                return Output::Ok(Vec::new());
            }
            match value {
                None if key.eq_ignore_ascii_case(b"secure") || key.eq_ignore_ascii_case(b"httponly") => {
                    items.push(Item::Attr(key.to_vec(), Some(b"True".to_vec())))
                }
                None => return Output::Ok(Vec::new()),
                Some(v) => items.push(Item::Attr(key.to_vec(), Some(unquote(v)))),
            }
        } else if let Some(v) = value {
            items.push(Item::Kv(key.to_vec(), unquote(v), v.to_vec()));
            morsel_seen = true;
        } else {
            return Output::Ok(Vec::new());
        }
    }
    let mut out: Vec<Pair> = Vec::new();
    for it in items {
        match it {
            Item::Attr(k, v) => {
                // Morsel.__setitem__
                if !reserved(&k) {
                    return Output::Err("CookieError");
                }
                // _has_control_character(K, V) on str(V); str(None) is "None".
                if has_ctl(&k) || v.as_deref().is_some_and(has_ctl) {
                    return Output::Err("CookieError");
                }
            }
            Item::Kv(k, real, coded) => {
                // Morsel.set
                if !k.iter().all(|&b| is_legal_char(b)) {
                    return Output::Err("CookieError");
                }
                if has_ctl(&k) || has_ctl(&real) || has_ctl(&coded) {
                    return Output::Err("CookieError");
                }
                match out.iter_mut().find(|(n, _)| *n == k) {
                    Some(p) => p.1 = Some(real),
                    None => out.push((k, Some(real))),
                }
            }
        }
    }
    Output::Ok(out)
}
