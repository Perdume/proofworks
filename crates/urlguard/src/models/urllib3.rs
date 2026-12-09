//! urllib3 2.8.0 `urllib3.util.parse_url()` (`src/urllib3/util/url.py`),
//! the URL parser behind `requests`, pip and most Python HTTP clients,
//! including the IDNA 2008 encoder it calls for non-ASCII labels
//! (`idna.encode(label.lower(), strict=True, std3_rules=True)`, idna 3.20).
//!
//! The regular expressions of url.py are turned into the scans below; each
//! scan notes why it accepts exactly what the regex (with Python's
//! backtracking) accepts.

use super::idna2008_tables::{IDNA08_START, IDNA08_VAL, JOINING, SCRIPTS};
use super::python::py_lower;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The `Url` namedtuple `parse_url` returns.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct U3Url {
    /// `.scheme` (lowercased)
    pub scheme: Option<String>,
    /// `.auth` (percent-encoded for http(s))
    pub auth: Option<String>,
    /// `.host` (normalized for http(s) and scheme-less URLs; IPv6 keeps its brackets)
    pub host: Option<String>,
    /// `.port`
    pub port: Option<u16>,
    /// `.path`
    pub path: Option<String>,
    /// `.query`
    pub query: Option<String>,
    /// `.fragment`
    pub fragment: Option<String>,
}

/// Why `parse_url` raises `LocationParseError`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum U3Error {
    /// `'…' is not a valid host or port` (`_HOST_PORT_RE` does not match)
    HostPort,
    /// port above 65535
    PortRange,
    /// `Host '…' contains invalid character` (C0 control, space or DEL)
    HostChar,
    /// bare `%`, or `%XX` that decodes to a control character
    HostPercent,
    /// `Name '…' is not a valid IDNA label` (idna 3.20 refused the label)
    Idna,
}

impl core::fmt::Display for U3Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            U3Error::HostPort => "LocationParseError: not a valid host or port",
            U3Error::PortRange => "LocationParseError: port out of range",
            U3Error::HostChar => "LocationParseError: host contains an invalid character",
            U3Error::HostPercent => "LocationParseError: invalid percent-encoding in host",
            U3Error::Idna => "LocationParseError: not a valid IDNA label",
        })
    }
}

fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'~')
}
fn sub_delim(b: u8) -> bool {
    matches!(b, b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=')
}
/// `_USERINFO_CHARS`
pub(crate) fn userinfo_char(b: u8) -> bool {
    unreserved(b) || sub_delim(b) || b == b':'
}
/// `_PATH_CHARS`
pub(crate) fn path_char(b: u8) -> bool {
    userinfo_char(b) || b == b'@' || b == b'/'
}
/// `_QUERY_CHARS` = `_FRAGMENT_CHARS`
pub(crate) fn query_char(b: u8) -> bool {
    path_char(b) || b == b'?'
}

fn hex2(b: &[u8], i: usize) -> Option<u8> {
    let h = |c: u8| (c as char).to_digit(16);
    Some((h(*b.get(i)?)? * 16 + h(*b.get(i + 1)?)?) as u8)
}

/// `_encode_invalid_chars(component, allowed_chars)`.
pub(crate) fn encode_invalid_chars(c: &str, allowed: fn(u8) -> bool) -> String {
    let b = c.as_bytes();
    if !c.contains('%') && c.is_ascii() && b.iter().all(|&x| allowed(x)) {
        return c.to_string();
    }
    // `_PERCENT_RE.subn(upper)`: count %XX and uppercase them.
    let mut up = Vec::with_capacity(b.len());
    let mut n = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && hex2(b, i + 1).is_some() {
            up.extend_from_slice(&[b'%', b[i + 1].to_ascii_uppercase(), b[i + 2].to_ascii_uppercase()]);
            n += 1;
            i += 3;
        } else {
            up.push(b[i]);
            i += 1;
        }
    }
    let is_pe = n == up.iter().filter(|&&x| x == b'%').count();
    let mut out = String::with_capacity(up.len());
    for &x in &up {
        if (is_pe && x == b'%') || (x < 128 && allowed(x)) {
            out.push(x as char);
        } else {
            out.push_str(&format!("%{x:02X}"));
        }
    }
    out
}

/// `_remove_path_dot_segments(path)`.
pub(crate) fn remove_path_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        if seg == "." {
            continue;
        }
        if seg != ".." {
            out.push(seg);
        } else {
            out.pop();
        }
    }
    if path.starts_with('/') && out.first().is_none_or(|s| !s.is_empty()) {
        out.insert(0, "");
    }
    if path.ends_with("/.") || path.ends_with("/..") {
        out.push("");
    }
    out.join("/")
}

/// `_SCHEME_RE.search(url)`: `^(?:[a-zA-Z][a-zA-Z0-9+-]*:|/)`.
fn has_scheme_or_slash(url: &str) -> bool {
    let b = url.as_bytes();
    if b[0] == b'/' {
        return true;
    }
    if !b[0].is_ascii_alphabetic() {
        return false;
    }
    let n = 1 + b[1..].iter().take_while(|&&c| c.is_ascii_alphanumeric() || c == b'+' || c == b'-').count();
    b.get(n) == Some(&b':')
}

struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

/// `_URI_RE.match(url).groups()`. Every later group can absorb any
/// character (DOTALL), so the match never backtracks into an earlier one:
/// each optional group is taken greedily when its prefix is present.
fn uri_re(url: &str) -> Parts<'_> {
    let b = url.as_bytes();
    let mut rest = url;
    let mut scheme = None;
    if b[0].is_ascii_alphabetic() {
        let n = 1 + b[1..].iter().take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-')).count();
        if b.get(n) == Some(&b':') {
            scheme = Some(&url[..n]);
            rest = &url[n + 1..];
        }
    }
    let mut authority = None;
    if let Some(r) = rest.strip_prefix("//") {
        let end = r.find(['\\', '/', '?', '#']).unwrap_or(r.len());
        authority = Some(&r[..end]);
        rest = &r[end..];
    }
    let pe = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..pe];
    rest = &rest[pe..];
    let mut query = None;
    if let Some(r) = rest.strip_prefix('?') {
        let qe = r.find('#').unwrap_or(r.len());
        query = Some(&r[..qe]);
        rest = &r[qe..];
    }
    let fragment = rest.strip_prefix('#');
    Parts { scheme, authority, path, query, fragment }
}

fn h16(s: &str) -> bool {
    (1..=4).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// `_IPV4_PAT`: `(?:[0-9]{1,3}\.){3}[0-9]{1,3}` (no range check).
fn ipv4_pat(s: &str) -> bool {
    let p: Vec<&str> = s.split('.').collect();
    p.len() == 4 && p.iter().all(|x| (1..=3).contains(&x.len()) && x.bytes().all(|c| c.is_ascii_digit()))
}

/// Units of a colon-separated run where only the last piece may be ls32's
/// IPv4 form (worth two units); `None` when a piece is malformed.
fn ipv6_units(s: &str, allow_v4: bool) -> Option<usize> {
    let p: Vec<&str> = s.split(':').collect();
    let mut n = 0;
    for (i, x) in p.iter().enumerate() {
        if h16(x) {
            n += 1;
        } else if allow_v4 && i + 1 == p.len() && ipv4_pat(x) {
            n += 2;
        } else {
            return None;
        }
    }
    Some(n)
}

/// `_IPV6_PAT` (RFC 3986 IPv6address). The nine alternatives amount to:
/// without `::`, exactly eight units; with one `::`, at most seven units
/// around it, where only the right side may end in an IPv4 ls32.
pub(crate) fn ipv6_pat(s: &str) -> bool {
    match s.find("::") {
        None => ipv6_units(s, true) == Some(8),
        Some(k) => {
            let (l, r) = (&s[..k], &s[k + 2..]);
            let lu = if l.is_empty() { Some(0) } else { ipv6_units(l, false) };
            let ru = if r.is_empty() { Some(0) } else { ipv6_units(r, true) };
            matches!((lu, ru), (Some(a), Some(b)) if a + b <= 7)
        }
    }
}

/// `(?:%25|%)(?:[unreserved]|%[hex]{2})+` — the `%25` alternative is
/// subsumed: `%` followed by the units `2`, `5`, … matches the same strings.
fn zone_pat(z: &str) -> bool {
    let b = z.as_bytes();
    if b.first() != Some(&b'%') || b.len() < 2 {
        return false;
    }
    let mut i = 1;
    while i < b.len() {
        if unreserved(b[i]) {
            i += 1;
        } else if b[i] == b'%' && hex2(b, i + 1).is_some() {
            i += 3;
        } else {
            return false;
        }
    }
    true
}

/// `_IPV6_ADDRZ_PAT` on the text between the brackets: the zone starts at
/// the first `%` (no IPv6 character is `%`).
fn ipv6z_inner(s: &str) -> bool {
    match s.find('%') {
        None => ipv6_pat(s),
        Some(k) => ipv6_pat(&s[..k]) && zone_pat(&s[k..]),
    }
}

/// `_HOST_PORT_RE.fullmatch(host_port)` → (host, port group).
/// `_REG_NAME_PAT` excludes `[`, `]`, `%` (unless `%XX`), `:`, `/`, `?`, `#`;
/// a host starting with `[` can only be the `_IPV6_ADDRZ_PAT` alternative,
/// any other host is the greedy reg-name (the IPv4 alternative is a subset
/// of it and backtracking cannot help: a shorter reg-name is never followed
/// by `:`). The port group is `:0*?(|0|[1-9][0-9]{0,4})`.
fn host_port_re(hp: &str) -> Option<(&str, Option<&str>)> {
    let b = hp.as_bytes();
    let hend = if b.first() == Some(&b'[') {
        let close = hp.find(']')?;
        if !ipv6z_inner(&hp[1..close]) {
            return None;
        }
        close + 1
    } else {
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'[' | b']' | b':' | b'/' | b'?' | b'#' => break,
                b'%' if hex2(b, i + 1).is_some() => i += 3,
                b'%' => break,
                _ => i += 1,
            }
        }
        i
    };
    let (host, rest) = hp.split_at(hend);
    if rest.is_empty() {
        return Some((host, None));
    }
    let d = rest.strip_prefix(':')?;
    if !d.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let t = d.trim_start_matches('0');
    let port = if d.is_empty() {
        ""
    } else if t.is_empty() {
        "0"
    } else if t.len() <= 5 {
        t
    } else {
        return None;
    };
    Some((host, Some(port)))
}

/// `_IPV4_RE`: one to four dot-separated parts, each `0[xX]hex+` or `[0-9]+`.
fn ipv4_re(h: &str) -> bool {
    let p: Vec<&str> = h.split('.').collect();
    p.len() <= 4
        && p.iter().all(|x| {
            let b = x.as_bytes();
            (b.len() > 2 && b[0] == b'0' && (b[1] | 0x20) == b'x' && b[2..].iter().all(u8::is_ascii_hexdigit))
                || (!b.is_empty() && b.iter().all(u8::is_ascii_digit))
        })
}

fn upper_percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && hex2(b, i + 1).is_some() {
            out.push('%');
            out.push(b[i + 1].to_ascii_uppercase() as char);
            out.push(b[i + 2].to_ascii_uppercase() as char);
            i += 3;
        } else {
            let c = s[i..].chars().next().unwrap_or('\0');
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// `urllib3.util.url._normalize_host(host, scheme)`.
pub fn normalize_host(host: Option<&str>, scheme: Option<&str>) -> Result<Option<String>, U3Error> {
    let Some(h) = host else { return Ok(None) };
    if h.is_empty() {
        return Ok(Some(String::new()));
    }
    if h.chars().any(|c| c <= ' ' || c == '\x7f') {
        return Err(U3Error::HostChar);
    }
    if !matches!(scheme, None | Some("http") | Some("https")) {
        return Ok(Some(h.to_string()));
    }
    if h.starts_with('[') && h.ends_with(']') && h.len() >= 2 && ipv6z_inner(&h[1..h.len() - 1]) {
        let Some(start) = h.find('%') else { return Ok(Some(h.to_ascii_lowercase())) };
        // `_ZONE_ID_RE.search`: the zone runs from the first `%` to the `]`.
        let end = h.len() - 1;
        let raw = &h[start..end];
        let zone = if raw.starts_with("%25") && raw != "%25" { &raw[3..] } else { &raw[1..] };
        let zb = zone.as_bytes();
        let mut i = 0;
        while i < zb.len() {
            if zb[i] == b'%' {
                if let Some(v) = hex2(zb, i + 1) {
                    if v < 0x20 || v == 0x7f {
                        return Err(U3Error::HostPercent);
                    }
                    i += 3;
                    continue;
                }
            }
            i += 1;
        }
        let zone = encode_invalid_chars(&upper_percent(zone), unreserved);
        return Ok(Some(format!("{}%{}{}", h[..start].to_ascii_lowercase(), zone, &h[end..])));
    }
    if ipv4_re(h) {
        return Ok(Some(h.to_string()));
    }
    let mut owned = String::new();
    let h = if h.contains('%') {
        // `_HOST_PERCENT_RE.sub(_normalize_host_percent_encoding, host)`
        let b = h.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let v = hex2(b, i + 1).ok_or(U3Error::HostPercent)?;
                if v < 0x20 || v == 0x7f {
                    return Err(U3Error::HostPercent);
                }
                if unreserved(v) {
                    owned.push(v as char);
                } else {
                    owned.push('%');
                    owned.push(b[i + 1].to_ascii_uppercase() as char);
                    owned.push(b[i + 2].to_ascii_uppercase() as char);
                }
                i += 3;
            } else {
                let c = h[i..].chars().next().unwrap_or('\0');
                owned.push(c);
                i += c.len_utf8();
            }
        }
        owned.as_str()
    } else {
        h
    };
    let mut out = String::with_capacity(h.len());
    for (k, label) in h.split('.').enumerate() {
        if k > 0 {
            out.push('.');
        }
        if label.is_ascii() {
            out.push_str(&upper_percent(&label.to_ascii_lowercase()));
        } else {
            out.push_str(&idna_encode(&py_lower(label))?);
        }
    }
    Ok(Some(out))
}

/// `parse_url(url)`.
pub fn parse_url(url: &str) -> Result<U3Url, U3Error> {
    if url.is_empty() {
        return Ok(U3Url::default());
    }
    let owned;
    let url = if has_scheme_or_slash(url) {
        url
    } else {
        owned = format!("//{url}");
        owned.as_str()
    };
    let p = uri_re(url);
    let scheme = p.scheme.map(|s| s.to_ascii_lowercase());
    let normalize = matches!(scheme.as_deref(), None | Some("http") | Some("https"));
    let (mut auth, mut host, mut port) = (None, None, None);
    if let Some(a) = p.authority.filter(|a| !a.is_empty()) {
        let (au, hp) = match a.rfind('@') {
            Some(i) => (&a[..i], &a[i + 1..]),
            None => ("", a),
        };
        let (h, pt) = host_port_re(hp).ok_or(if hp.chars().any(|c| c <= ' ' || c == '\x7f') {
            U3Error::HostChar
        } else {
            U3Error::HostPort
        })?;
        if !au.is_empty() {
            auth = Some(if normalize { encode_invalid_chars(au, userinfo_char) } else { au.to_string() });
        }
        host = Some(h);
        port = pt.filter(|p| !p.is_empty());
    }
    let port = match port {
        None => None,
        Some(p) => Some(u16::try_from(p.parse::<u32>().unwrap_or(u32::MAX)).map_err(|_| U3Error::PortRange)?),
    };
    let host = normalize_host(host, scheme.as_deref())?;
    let mut path = p.path.to_string();
    if normalize && !path.is_empty() {
        path = encode_invalid_chars(&remove_path_dot_segments(&path), path_char);
    }
    let enc = |q: Option<&str>| match q {
        Some(q) if normalize && !q.is_empty() => Some(encode_invalid_chars(q, query_char)),
        q => q.map(str::to_string),
    };
    let (query, fragment) = (enc(p.query), enc(p.fragment));
    let path = if !path.is_empty() {
        Some(if path.starts_with('/') { path } else { format!("/{path}") })
    } else if query.is_some() || fragment.is_some() {
        Some(String::new())
    } else {
        None
    };
    Ok(U3Url { scheme, auth, host, port, path, query, fragment })
}

impl U3Url {
    /// `.host` without the brackets of an IPv6 literal (what is resolved).
    pub fn host_unbracketed(&self) -> Option<&str> {
        let h = self.host.as_deref()?;
        Some(h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(h))
    }
}

// ------------------------------------------------------------------ idna 3.20

fn info(c: u32) -> u8 {
    let i = IDNA08_START.partition_point(|&s| s <= c) - 1;
    IDNA08_VAL[i]
}
fn class(c: u32) -> u8 {
    info(c) & 3
}
fn bidi(c: u32) -> u8 {
    info(c) >> 2 & 15
}
fn range3(t: &[(u32, u32, u8)], c: u32) -> Option<u8> {
    let i = t.partition_point(|e| e.1 < c);
    t.get(i).filter(|e| e.0 <= c).map(|e| e.2)
}

// bidi indices (BIDI_NAMES)
const L: u8 = 1;
const R: u8 = 2;
const AL: u8 = 3;
const EN: u8 = 4;
const ES: u8 = 5;
const ET: u8 = 6;
const AN: u8 = 7;
const CS: u8 = 8;
const NSM: u8 = 9;
const BN: u8 = 10;
const ON: u8 = 11;

/// `idna.encode(s, strict=True)` for one urllib3 label, `s` already
/// lowercased by `str.lower()`.
fn idna_encode(s: &str) -> Result<String, U3Error> {
    let n = s.chars().count();
    if n > 1024 || n > 254 {
        return Err(U3Error::Idna);
    }
    let mut labels: Vec<&str> = s.split('.').collect();
    if labels == [""] {
        return Err(U3Error::Idna);
    }
    let trailing = labels.last() == Some(&"");
    if trailing {
        labels.pop();
    }
    let mut out = String::new();
    for (k, l) in labels.iter().enumerate() {
        if k > 0 {
            out.push('.');
        }
        let a = alabel(l)?;
        if a.is_empty() {
            return Err(U3Error::Idna);
        }
        out.push_str(&a);
    }
    if trailing {
        out.push('.');
    }
    if out.len() > 253 + trailing as usize {
        return Err(U3Error::Idna);
    }
    Ok(out)
}

/// `idna.alabel(label)`.
fn alabel(label: &str) -> Result<String, U3Error> {
    if label.chars().count() > 1024 {
        return Err(U3Error::Idna);
    }
    if label.is_ascii() {
        ulabel_ascii(label)?;
        return if label.len() <= 63 { Ok(label.to_string()) } else { Err(U3Error::Idna) };
    }
    let cs: Vec<u32> = label.chars().map(u32::from).collect();
    check_label(&cs)?;
    let chars: Vec<char> = label.chars().collect();
    let mut out = String::from("xn--");
    crate::punycode::encode(&chars, &mut out).ok_or(U3Error::Idna)?;
    if out.len() > 63 { Err(U3Error::Idna) } else { Ok(out) }
}

/// `idna.ulabel(label_bytes)` for an ASCII label (only its errors matter).
fn ulabel_ascii(label: &str) -> Result<(), U3Error> {
    let lb = label.to_ascii_lowercase();
    let Some(rest) = lb.strip_prefix("xn--") else {
        let cs: Vec<u32> = lb.chars().map(u32::from).collect();
        return check_label(&cs);
    };
    if rest.is_empty() || rest.ends_with('-') {
        return Err(U3Error::Idna);
    }
    let decoded = py_punycode_decode(rest.as_bytes()).ok_or(U3Error::Idna)?;
    // `_punycode(label) != label_bytes`: a surrogate would be encoded by
    // CPython too, but check_label refuses it next, so stop here.
    let chars: Vec<char> = decoded.iter().map(|&c| char::from_u32(c)).collect::<Option<_>>().ok_or(U3Error::Idna)?;
    let mut again = String::new();
    crate::punycode::encode(&chars, &mut again).ok_or(U3Error::Idna)?;
    if again != rest {
        return Err(U3Error::Idna);
    }
    check_label(&decoded)
}

/// CPython `encodings.punycode.punycode_decode(text, "strict")`: no fixed
/// width integers, only `char > 0x10FFFF` fails. Saturating u128 keeps that
/// exact: once a value saturates, the code point it feeds is far beyond
/// 0x10FFFF (labels here are at most 1024 characters).
fn py_punycode_decode(text: &[u8]) -> Option<Vec<u32>> {
    let (mut out, ext): (Vec<u32>, Vec<u8>) = match text.iter().rposition(|&c| c == b'-') {
        None => (Vec::new(), text.to_ascii_uppercase()),
        Some(p) => (text[..p].iter().map(|&c| c as u32).collect(), text[p + 1..].to_ascii_uppercase()),
    };
    let (mut ch, mut pos, mut bias, mut extpos): (u128, i128, u128, usize) = (0x80, -1, 72, 0);
    while extpos < ext.len() {
        let first = extpos == 0;
        let (mut result, mut w, mut j): (u128, u128, u128) = (0, 1, 0);
        let delta = loop {
            let c = *ext.get(extpos)?;
            extpos += 1;
            let digit = match c {
                b'A'..=b'Z' => (c - b'A') as u128,
                b'0'..=b'9' => (c - 22) as u128,
                _ => return None,
            };
            let t = (36 * (j + 1)).saturating_sub(bias).clamp(1, 26);
            result = result.saturating_add(digit.saturating_mul(w));
            if digit < t {
                break result;
            }
            w = w.saturating_mul(36 - t);
            j += 1;
        };
        let len = out.len() as i128 + 1;
        let p = pos.saturating_add(i128::try_from(delta).unwrap_or(i128::MAX)).saturating_add(1);
        ch = ch.saturating_add((p / len) as u128);
        if ch > 0x10FFFF {
            return None;
        }
        pos = p % len;
        out.insert(pos as usize, ch as u32);
        // adapt(delta, first, len(base))
        let mut d = if first { delta / 700 } else { delta / 2 };
        d += d / out.len() as u128;
        let mut k = 0;
        while d > 455 {
            d /= 35;
            k += 36;
        }
        bias = k + 36 * d / (d + 38);
    }
    Some(out)
}

/// `idna.check_label(label)`.
fn check_label(l: &[u32]) -> Result<(), U3Error> {
    let e = Err(U3Error::Idna);
    let n = l.len();
    if n == 0 || n > 254 {
        return e;
    }
    // check_nfc. CPython normalizes with Unicode 15.1, this crate with 18.0;
    // they agree on every string of code points assigned in 15.1
    // (normalization stability), and any other code point fails check_bidi
    // below ("unknown directionality"), so the verdict is the same.
    let chars: Option<Vec<char>> = l.iter().map(|&c| char::from_u32(c)).collect();
    let Some(chars) = chars else { return e };
    if crate::unicode::nfc(&chars) != chars {
        return e;
    }
    // check_hyphen_ok
    if (n >= 4 && l[2] == '-' as u32 && l[3] == '-' as u32) || l[0] == '-' as u32 || l[n - 1] == '-' as u32 {
        return e;
    }
    // check_initial_combiner (category M; only stored for allowed code
    // points, and any other code point fails the class test anyway)
    if info(l[0]) & 0x40 != 0 {
        return e;
    }
    for pos in 0..n {
        let ok = match class(l[pos]) {
            1 => true,
            2 => contextj(l, pos),
            3 => contexto(l, pos),
            _ => false,
        };
        if !ok {
            return e;
        }
    }
    if check_bidi(l) { Ok(()) } else { e }
}

fn virama(c: u32) -> bool {
    info(c) & 0x80 != 0
}

fn contextj(l: &[u32], pos: usize) -> bool {
    let jt = |c: u32| range3(&JOINING, c);
    match l[pos] {
        0x200C => {
            if pos > 0 && virama(l[pos - 1]) {
                return true;
            }
            let before = l[..pos].iter().rev().map(|&c| jt(c)).find(|&t| t != Some(b'T'));
            if !matches!(before, Some(Some(b'L' | b'D'))) {
                return false;
            }
            let after = l[pos + 1..].iter().map(|&c| jt(c)).find(|&t| t != Some(b'T'));
            matches!(after, Some(Some(b'R' | b'D')))
        }
        0x200D => pos > 0 && virama(l[pos - 1]),
        _ => false,
    }
}

fn contexto(l: &[u32], pos: usize) -> bool {
    let sc = |c: u32| range3(&SCRIPTS, c);
    let n = l.len();
    match l[pos] {
        0xB7 => 0 < pos && pos < n - 1 && l[pos - 1] == 0x6C && l[pos + 1] == 0x6C,
        0x375 => pos < n - 1 && n > 1 && sc(l[pos + 1]) == Some(0),
        0x5F3 | 0x5F4 => pos > 0 && sc(l[pos - 1]) == Some(2),
        0x30FB => l.iter().any(|&c| c != 0x30FB && matches!(sc(c), Some(1 | 3 | 4))),
        0x660..=0x669 => !l.iter().any(|c| (0x6F0..=0x6F9).contains(c)),
        0x6F0..=0x6F9 => !l.iter().any(|c| (0x660..=0x669).contains(c)),
        _ => false,
    }
}

/// `idna.check_bidi(label)` (RFC 5893).
fn check_bidi(l: &[u32]) -> bool {
    let d: Vec<u8> = l.iter().map(|&c| bidi(c)).collect();
    if d.contains(&0) {
        return false; // "Unknown directionality"
    }
    if !d.iter().any(|x| matches!(*x, R | AL | AN)) {
        return true;
    }
    let rtl = match d[0] {
        R | AL => true,
        L => false,
        _ => return false,
    };
    let mut valid_ending = false;
    let mut number = 0u8;
    for &x in &d {
        if rtl {
            if !matches!(x, R | AL | AN | EN | ES | CS | ET | ON | BN | NSM) {
                return false;
            }
            if matches!(x, R | AL | EN | AN) {
                valid_ending = true;
            } else if x != NSM {
                valid_ending = false;
            }
            if matches!(x, AN | EN) {
                if number == 0 {
                    number = x;
                } else if number != x {
                    return false;
                }
            }
        } else {
            if !matches!(x, L | EN | ES | CS | ET | ON | BN | NSM) {
                return false;
            }
            if matches!(x, L | EN) {
                valid_ending = true;
            } else if x != NSM {
                valid_ending = false;
            }
        }
    }
    valid_ending
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(u: &str) -> Option<String> {
        parse_url(u).ok()?.host
    }

    #[test]
    fn documented_examples() {
        assert_eq!(host("http://google.com/mail/").as_deref(), Some("google.com"));
        let u = parse_url("google.com:80").unwrap();
        assert_eq!((u.scheme, u.host.as_deref(), u.port), (None, Some("google.com"), Some(80)));
        let u = parse_url("/foo?bar").unwrap();
        assert_eq!((u.host, u.path.as_deref(), u.query.as_deref()), (None, Some("/foo"), Some("bar")));
    }

    #[test]
    fn backslash_ends_the_authority() {
        assert_eq!(host("http://evil.com\\@127.0.0.1/").as_deref(), Some("evil.com"));
    }

    #[test]
    fn hosts() {
        assert_eq!(host("http://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(host("http://[FE80::1%25Eth0]/").as_deref(), Some("[fe80::1%Eth0]"));
        assert_eq!(host("http://0X7F.1/").as_deref(), Some("0X7F.1"));
        assert_eq!(host("http://%31%32%37.0.0.1/").as_deref(), Some("127.0.0.1"));
        assert_eq!(host("http://Bücher.example/").as_deref(), Some("xn--bcher-kva.example"));
        assert_eq!(host("http://\u{212A}.example/").as_deref(), Some("k.example"));
        assert!(parse_url("http://a:65536/").is_err());
        assert_eq!(parse_url("http://a:0000080/").unwrap().port, Some(80));
        assert!(parse_url("http://a:123456/").is_err());
        assert!(parse_url("http://a b/").is_err());
        assert!(parse_url("http://faß\u{200D}.de/").is_err());
    }

    #[test]
    fn python_punycode_decoder() {
        let d = |s: &str| py_punycode_decode(s.as_bytes()).map(|v| v.iter().map(|&c| char::from_u32(c).unwrap()).collect::<String>());
        assert_eq!(d("bcher-kva").as_deref(), Some("bücher"));
        assert_eq!(d("BCHER-KVA").as_deref(), Some("BüCHER"));
        assert_eq!(d("k"), None);
        assert_eq!(d("99999999999999999999999"), None);
    }
}
