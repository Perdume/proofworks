//! CPython 3.13 `urllib.parse.urlsplit()` + `.hostname` / `.port`
//! (`Lib/urllib/parse.py` and `Lib/ipaddress.py` of 3.13.18).
//! Python strings are code point sequences, so this model works on `char`s.

use super::py_tables::*;
use alloc::string::String;
use alloc::vec::Vec;

/// The parts of a `SplitResult` this crate needs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PyUrl {
    /// `.scheme`
    pub scheme: String,
    /// `.netloc`
    pub netloc: String,
    /// `.path`
    pub path: String,
    /// `.query`
    pub query: String,
    /// `.fragment`
    pub fragment: String,
}

/// Why `urlsplit` raises `ValueError`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PyError {
    /// `Invalid IPv6 URL` (unbalanced or misplaced brackets)
    InvalidIpv6Url,
    /// bracketed host that is not IPv6 / IPvFuture, or is IPv4
    BracketedHost,
    /// `netloc ... contains invalid characters under NFKC normalization`
    NfkcNetloc,
    /// `.port`: `Port could not be cast to integer value` / `out of range`
    Port,
}

impl core::fmt::Display for PyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PyError::InvalidIpv6Url => "ValueError: Invalid IPv6 URL",
            PyError::BracketedHost => "ValueError: invalid bracketed host",
            PyError::NfkcNetloc => "ValueError: netloc contains invalid characters under NFKC normalization",
            PyError::Port => "ValueError: invalid port",
        })
    }
}

const SCHEME_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-.";

fn in_runs(t: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    let i = t.partition_point(|e| e.1 < c);
    matches!(t.get(i), Some(e) if e.0 <= c)
}

/// CPython `str.lower()` (unicodedata 15.1.0, with the Final_Sigma rule).
pub fn py_lower(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in cs.iter().enumerate() {
        if c == '\u{3A3}' {
            out.push(final_sigma(&cs, i));
            continue;
        }
        let u = c as u32;
        if let Ok(k) = PY_LOWER1.binary_search_by_key(&u, |e| e.0) {
            out.push(char::from_u32(PY_LOWER1[k].1).unwrap_or(c));
        } else if let Ok(k) = PY_LOWERN.binary_search_by_key(&u, |e| e.0) {
            out.push_str(PY_LOWERN[k].1);
        } else {
            out.push(c);
        }
    }
    out
}

fn final_sigma(cs: &[char], i: usize) -> char {
    let ci = |c: char| in_runs(&PY_CASE_IGNORABLE, c);
    let cased = |c: char| in_runs(&PY_CASED, c);
    let before = cs[..i].iter().rev().copied().find(|&c| !ci(c));
    let mut fin = before.is_some_and(cased);
    if fin && i + 1 < cs.len() {
        let after = cs[i + 1..].iter().copied().find(|&c| !ci(c));
        fin = after.is_none_or(|c| !cased(c));
    }
    if fin { '\u{3C2}' } else { '\u{3C3}' }
}

fn partition(s: &str, sep: char) -> (&str, bool, &str) {
    match s.find(sep) {
        Some(i) => (&s[..i], true, &s[i + sep.len_utf8()..]),
        None => (s, false, ""),
    }
}

fn rpartition_tail(s: &str, sep: char) -> &str {
    match s.rfind(sep) {
        Some(i) => &s[i + sep.len_utf8()..],
        None => s,
    }
}

/// `urlsplit(url)`.
pub fn urlsplit(url: &str) -> Result<PyUrl, PyError> {
    let url = url.trim_start_matches(|c: char| c <= ' ');
    let url: String = url.chars().filter(|&c| !matches!(c, '\t' | '\r' | '\n')).collect();
    let mut rest: &str = &url;
    let mut scheme = String::new();
    if let Some(i) = rest.find(':') {
        let first = rest.chars().next().unwrap_or(' ');
        if i > 0 && first.is_ascii_alphabetic() && rest[..i].chars().all(|c| SCHEME_CHARS.contains(c)) {
            scheme = rest[..i].to_ascii_lowercase();
            rest = &rest[i + 1..];
        }
    }
    let mut netloc = String::new();
    if rest.starts_with("//") {
        let r = &rest[2..];
        let end = r.find(['/', '?', '#']).unwrap_or(r.len());
        netloc = String::from(&r[..end]);
        rest = &r[end..];
        let (lb, rb) = (netloc.contains('['), netloc.contains(']'));
        if lb != rb {
            return Err(PyError::InvalidIpv6Url);
        }
        if lb && rb {
            check_bracketed_netloc(&netloc)?;
        }
    }
    let (rest, _, fragment) = partition(rest, '#');
    let (path, _, query) = partition(rest, '?');
    check_netloc(&netloc)?;
    Ok(PyUrl { scheme, netloc, path: path.into(), query: query.into(), fragment: fragment.into() })
}

fn check_netloc(netloc: &str) -> Result<(), PyError> {
    if netloc.is_empty() || netloc.is_ascii() {
        return Ok(());
    }
    let hit = netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .any(|c| PY_NFKC_DELIM.binary_search(&(c as u32)).is_ok());
    if hit { Err(PyError::NfkcNetloc) } else { Ok(()) }
}

fn check_bracketed_netloc(netloc: &str) -> Result<(), PyError> {
    let hp = rpartition_tail(netloc, '@');
    let (before, open, bracketed) = partition(hp, '[');
    let hostname = if open {
        if !before.is_empty() {
            return Err(PyError::InvalidIpv6Url);
        }
        let (h, _, port) = partition(bracketed, ']');
        if !port.is_empty() && !port.starts_with(':') {
            return Err(PyError::InvalidIpv6Url);
        }
        h
    } else {
        partition(hp, ':').0
    };
    check_bracketed_host(hostname)
}

fn check_bracketed_host(h: &str) -> Result<(), PyError> {
    if h.starts_with(['v', 'V']) {
        // \A[vV][a-fA-F0-9]+\..+\Z  ('.' matches anything but '\n', which is gone)
        let b = &h[1..];
        let hex = b.bytes().take_while(u8::is_ascii_hexdigit).count();
        let ok = hex > 0 && b[hex..].starts_with('.') && b.len() > hex + 1;
        return if ok { Ok(()) } else { Err(PyError::BracketedHost) };
    }
    if ipv4(h).is_some() {
        return Err(PyError::BracketedHost); // "An IPv4 address cannot be in brackets"
    }
    if ipv6_address(h) { Ok(()) } else { Err(PyError::BracketedHost) }
}

/// `ipaddress.IPv4Address(s)` (strict dotted quad, no leading zeros).
pub fn ipv4(s: &str) -> Option<u32> {
    if s.contains('/') || s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut v: u32 = 0;
    for p in parts {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.len() > 3 {
            return None;
        }
        if p != "0" && p.starts_with('0') {
            return None;
        }
        let n: u32 = p.parse().ok()?;
        if n > 255 {
            return None;
        }
        v = v << 8 | n;
    }
    Some(v)
}

/// `ipaddress.IPv6Address(s)` accepts `s` (with optional `%scope`).
pub fn ipv6_address(s: &str) -> bool {
    if s.contains('/') {
        return false;
    }
    let (addr, sep, scope) = partition(s, '%');
    if sep && (scope.is_empty() || scope.contains('%')) {
        return false;
    }
    ipv6_int(addr).is_some()
}

/// `IPv6Address._ip_int_from_string`.
pub fn ipv6_int(s: &str) -> Option<u128> {
    if s.is_empty() || s.chars().count() > 45 {
        return None;
    }
    // split(':', maxsplit=9)
    let mut parts: Vec<String> = Vec::new();
    let mut rest = s;
    while parts.len() < 9 {
        match rest.find(':') {
            Some(i) => {
                parts.push(String::from(&rest[..i]));
                rest = &rest[i + 1..];
            }
            None => break,
        }
    }
    parts.push(String::from(rest));
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|p| p.contains('.')) {
        let v4 = ipv4(&parts.pop()?)?;
        parts.push(alloc::format!("{:x}", (v4 >> 16) & 0xFFFF));
        parts.push(alloc::format!("{:x}", v4 & 0xFFFF));
    }
    if parts.len() > 9 {
        return None;
    }
    let n = parts.len();
    let mut skip: Option<usize> = None;
    for (i, p) in parts.iter().enumerate().take(n - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return None;
            }
            skip = Some(i);
        }
    }
    let (hi, lo, skipped);
    if let Some(si) = skip {
        let mut h = si;
        let mut l = n - si - 1;
        if parts[0].is_empty() {
            h -= 1;
            if h != 0 {
                return None;
            }
        }
        if parts[n - 1].is_empty() {
            l -= 1;
            if l != 0 {
                return None;
            }
        }
        let sk = 8i32 - (h + l) as i32;
        if sk < 1 {
            return None;
        }
        (hi, lo, skipped) = (h, l, sk as u32);
    } else {
        if n != 8 || parts[0].is_empty() || parts[n - 1].is_empty() {
            return None;
        }
        (hi, lo, skipped) = (n, 0, 0);
    }
    let hextet = |p: &str| -> Option<u128> {
        if !p.bytes().all(|b| b.is_ascii_hexdigit()) || p.len() > 4 || p.is_empty() {
            return None;
        }
        u128::from_str_radix(p, 16).ok()
    };
    let mut ip: u128 = 0;
    for p in parts.iter().take(hi) {
        ip = ip << 16 | hextet(p)?;
    }
    ip = ip.checked_shl(16 * skipped).unwrap_or(0);
    for p in &parts[n - lo..] {
        ip = ip << 16 | hextet(p)?;
    }
    Some(ip)
}

impl PyUrl {
    fn hostinfo(&self) -> (&str, Option<&str>) {
        let hostinfo = rpartition_tail(&self.netloc, '@');
        let (_, open, bracketed) = partition(hostinfo, '[');
        let (hostname, port) = if open {
            let (h, _, p) = partition(bracketed, ']');
            (h, partition(p, ':').2)
        } else {
            let (h, _, p) = partition(hostinfo, ':');
            (h, p)
        };
        (hostname, if port.is_empty() { None } else { Some(port) })
    }

    /// `.hostname` (`None` when empty).
    pub fn hostname(&self) -> Option<String> {
        let (h, _) = self.hostinfo();
        if h.is_empty() {
            return None;
        }
        let (name, pct, zone) = partition(h, '%');
        let mut out = py_lower(name);
        if pct {
            out.push('%');
            out.push_str(zone);
        }
        Some(out)
    }

    /// `.port` (`Err` when it raises `ValueError`).
    pub fn port(&self) -> Result<Option<u16>, PyError> {
        match self.hostinfo().1 {
            None => Ok(None),
            Some(p) => {
                if !p.bytes().all(|b| b.is_ascii_digit()) || p.chars().any(|c| !c.is_ascii()) {
                    return Err(PyError::Port);
                }
                let v = p.trim_start_matches('0');
                if v.len() > 5 {
                    return Err(PyError::Port);
                }
                let n: u32 = if v.is_empty() { 0 } else { v.parse().map_err(|_| PyError::Port)? };
                if n > 65535 { Err(PyError::Port) } else { Ok(Some(n as u16)) }
            }
        }
    }

    /// `(.username, .password)`.
    pub fn userinfo(&self) -> (Option<&str>, Option<&str>) {
        match self.netloc.rfind('@') {
            None => (None, None),
            Some(i) => {
                let (u, p, w) = partition(&self.netloc[..i], ':');
                (Some(u), if p { Some(w) } else { None })
            }
        }
    }

    /// `.username is not None` (userinfo present).
    pub fn has_user(&self) -> bool {
        self.netloc.contains('@')
    }
}
