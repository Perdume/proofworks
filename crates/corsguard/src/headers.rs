//! Header rules: building the request header list the way `new Headers()` and
//! `fetch()` do in Chromium, the CORS-safelisted request headers (Chromium's
//! list, which adds client hints to the Fetch standard's), and reading the
//! `Access-Control-*` response headers the way Chromium's network service does.
//!
//! Header names and values are byte strings. At the API boundary a `&str` is
//! read as Latin-1: every char must be U+0000..U+00FF (JavaScript's ByteString),
//! and `é` stands for the single byte 0xE9.

use alloc::string::String;
use alloc::vec::Vec;

/// Bytes of `s` read as Latin-1, or `None` if a char is above U+00FF.
pub fn latin1(s: &str) -> Option<Vec<u8>> {
    s.chars().map(|c| u8::try_from(c as u32).ok()).collect()
}

/// The inverse of [`latin1`].
pub fn from_latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// RFC 9110 `tchar`.
pub fn is_tchar(c: u8) -> bool {
    !(c >= 0x7f || c <= 0x20 || b"()<>@,;:\\\"/[]?={}".contains(&c))
}

pub fn is_token(b: &[u8]) -> bool {
    !b.is_empty() && b.iter().all(|&c| is_tchar(c))
}

fn trim_by(b: &[u8], ws: fn(u8) -> bool) -> &[u8] {
    let s = b.iter().position(|&c| !ws(c)).unwrap_or(b.len());
    let e = b.iter().rposition(|&c| !ws(c)).map_or(s, |i| i + 1);
    &b[s..e]
}

/// HTTP whitespace (tab, LF, CR, space): what `Headers` strips from values.
pub fn trim_http_ws(b: &[u8]) -> &[u8] {
    trim_by(b, |c| matches!(c, b'\t' | b'\n' | b'\r' | b' '))
}

/// Linear whitespace (space, tab): what Chromium's net stack strips.
pub fn trim_lws(b: &[u8]) -> &[u8] {
    trim_by(b, |c| c == b' ' || c == b'\t')
}

fn lower(b: &[u8]) -> Vec<u8> {
    b.to_ascii_lowercase()
}

/// Request header names JavaScript cannot set (Chromium's
/// `net::HttpUtil::IsSafeHeader`, which also forbids `User-Agent`).
const FORBIDDEN: [&str; 22] = [
    "accept-charset",
    "accept-encoding",
    "access-control-request-headers",
    "access-control-request-method",
    "connection",
    "content-length",
    "cookie",
    "cookie2",
    "date",
    "dnt",
    "expect",
    "host",
    "keep-alive",
    "origin",
    "referer",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "user-agent",
    "via",
];

/// Why `fetch()` silently drops a header the page set, or `None` if it keeps it.
pub fn forbidden_reason(name: &[u8], value: &[u8]) -> Option<&'static str> {
    let n = lower(name);
    if n.starts_with(b"proxy-") {
        return Some("names starting with Proxy- are forbidden request headers");
    }
    if n.starts_with(b"sec-") {
        return Some("names starting with Sec- are forbidden request headers");
    }
    if FORBIDDEN.iter().any(|f| f.as_bytes() == n.as_slice()) {
        return Some(if n == b"user-agent" {
            "forbidden request header in Chromium (the Fetch standard allows it)"
        } else {
            "forbidden request header"
        });
    }
    if matches!(n.as_slice(), b"x-http-method" | b"x-http-method-override" | b"x-method-override") {
        for m in value.split(|&c| c == b',') {
            let m = lower(trim_lws(m));
            if matches!(m.as_slice(), b"connect" | b"trace" | b"track") {
                return Some("method-override header naming a forbidden method");
            }
        }
    }
    None
}

/// A request header list: names compared case-insensitively, a repeated name
/// combined into one value joined by `, `, the first spelling of the name kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeaderList {
    pub entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl HeaderList {
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.entries.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.as_bytes())).map(|(_, v)| v.as_slice())
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn append(&mut self, name: &[u8], value: &[u8]) {
        if let Some((_, v)) = self.entries.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            v.extend_from_slice(b", ");
            v.extend_from_slice(value);
        } else {
            self.entries.push((name.to_vec(), value.to_vec()));
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.entries.retain(|(n, _)| !n.eq_ignore_ascii_case(name.as_bytes()));
    }
}

fn is_cors_unsafe_byte(c: u8) -> bool {
    (c < 0x20 && c != 0x09) || b"\"():<>?@[\\]{}".contains(&c) || c == 0x7f
}

/// `net::ExtractMimeTypeFromMediaType(value, false)` on a lower-cased value.
fn mime_essence(v: &[u8]) -> Option<Vec<u8>> {
    let end = v.iter().position(|&c| c == b';').unwrap_or(v.len());
    let t = &v[..end];
    let parts: Vec<&[u8]> = t.split(|&c| c == b'/').collect();
    if parts.len() != 2 {
        return None;
    }
    let ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let top = &parts[0][parts[0].iter().position(|&c| !ws(c)).unwrap_or(parts[0].len())..];
    let sub = &parts[1][..parts[1].iter().rposition(|&c| !ws(c)).map_or(0, |i| i + 1)];
    if !is_token(top) || !is_token(sub) {
        return None;
    }
    let mut e = top.to_vec();
    e.push(b'/');
    e.extend_from_slice(sub);
    Some(e)
}

/// A `Content-Type` value whose essence is one of the three a form can send.
pub fn is_safelisted_content_type(value: &[u8]) -> bool {
    let v = lower(value);
    !v.iter().any(|&c| is_cors_unsafe_byte(c))
        && matches!(
            mime_essence(&v).as_deref(),
            Some(b"application/x-www-form-urlencoded" | b"multipart/form-data" | b"text/plain")
        )
}

/// Fetch's "simple range header value" as Chromium checks it: exactly
/// `bytes=`, a first position, `-`, an optional last position >= first, no
/// whitespace, nothing too large for an int64.
fn is_simple_range(v: &[u8]) -> bool {
    let Some(rest) = v.strip_prefix(b"bytes=") else { return false };
    let Some(dash) = rest.iter().position(|&c| c == b'-') else { return false };
    let (a, b) = (&rest[..dash], &rest[dash + 1..]);
    let num = |s: &[u8]| -> Option<Option<i64>> {
        if s.is_empty() {
            return Some(None);
        }
        if !s.iter().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let mut x: i64 = 0;
        for &c in s {
            x = match x.checked_mul(10).and_then(|x| x.checked_add((c - b'0') as i64)) {
                Some(x) => x,
                None => return Some(Some(i64::MAX)),
            };
        }
        Some(Some(x))
    };
    let (Some(first), Some(last)) = (num(a), num(b)) else { return false };
    match (first, last) {
        (None, _) => false,
        (Some(f), None) => f != i64::MAX,
        (Some(f), Some(l)) => f != i64::MAX && l != i64::MAX && l >= f,
    }
}

fn is_double_like(v: &[u8]) -> bool {
    if v.is_empty() || !v[0].is_ascii_digit() {
        return false;
    }
    let mut period = false;
    let mut after = false;
    for &c in v {
        if c.is_ascii_digit() {
            after |= period;
        } else if c == b'.' && !period {
            period = true;
        } else {
            return false;
        }
    }
    !period || after
}

/// The request header names Chromium treats as CORS-safelisted. The first
/// five are the Fetch standard's; the client hints are Chromium's own.
pub const SAFELISTED_NAMES: [&str; 13] = [
    "accept",
    "accept-language",
    "content-language",
    "content-type",
    "range",
    "device-memory",
    "dpr",
    "width",
    "viewport-width",
    "rtt",
    "downlink",
    "ect",
    "save-data",
];

/// Names the Fetch standard does not safelist but Chromium does (`sec-ch-*`
/// hints are in Chromium's list too, but pages cannot set `Sec-` headers).
pub fn chromium_only_safelisted(lower_name: &str) -> bool {
    SAFELISTED_NAMES[5..].contains(&lower_name)
}

/// `network::cors::IsCorsSafelistedHeader`.
pub fn is_safelisted(name: &[u8], value: &[u8]) -> bool {
    if value.len() > 128 {
        return false;
    }
    let n = lower(name);
    let lv = lower(value);
    match n.as_slice() {
        b"accept" => !value.iter().any(|&c| is_cors_unsafe_byte(c)),
        b"accept-language" | b"content-language" => {
            value.iter().all(|&c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'*' | b',' | b'-' | b'.' | b';' | b'='))
        }
        b"content-type" => is_safelisted_content_type(value),
        b"range" => is_simple_range(value),
        b"device-memory" | b"dpr" | b"downlink" => is_double_like(value),
        b"width" | b"viewport-width" | b"rtt" => !value.is_empty() && value.iter().all(|c| c.is_ascii_digit()),
        b"ect" => matches!(value, b"4g" | b"3g" | b"2g" | b"slow-2g"),
        b"save-data" => lv == b"on",
        _ => n.starts_with(b"sec-ch-") && SEC_CH.contains(&n.as_slice()),
    }
}

const SEC_CH: [&[u8]; 19] = [
    b"sec-ch-ua",
    b"sec-ch-ua-arch",
    b"sec-ch-ua-platform",
    b"sec-ch-ua-model",
    b"sec-ch-ua-mobile",
    b"sec-ch-ua-full-version",
    b"sec-ch-ua-platform-version",
    b"sec-ch-prefers-color-scheme",
    b"sec-ch-ua-bitness",
    b"sec-ch-viewport-height",
    b"sec-ch-device-memory",
    b"sec-ch-dpr",
    b"sec-ch-width",
    b"sec-ch-viewport-width",
    b"sec-ch-ua-full-version-list",
    b"sec-ch-ua-wow64",
    b"sec-ch-prefers-reduced-motion",
    b"sec-ch-ua-form-factors",
    b"sec-ch-prefers-reduced-transparency",
];

/// Why one header makes the request need a preflight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsafeHeader {
    /// Lower-cased name.
    pub name: String,
    pub reason: UnsafeReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsafeReason {
    /// Not a CORS-safelisted name.
    Name,
    /// Safelisted name, value longer than 128 bytes.
    TooLong,
    /// Safelisted name, value not allowed for it.
    Value,
    /// Safelisted, but all safelisted values together exceed 1024 bytes.
    Budget,
}

/// `CorsUnsafeNotForbiddenRequestHeaderNames`: the names that need a preflight,
/// in header-list order, then (only if the safelisted values add up to more
/// than 1024 bytes) every safelisted name too.
pub fn unsafe_headers(list: &HeaderList) -> Vec<UnsafeHeader> {
    let mut out = Vec::new();
    let mut safe = Vec::new();
    let mut total = 0usize;
    for (n, v) in &list.entries {
        if forbidden_reason(n, v).is_some() {
            continue;
        }
        let name = from_latin1(&lower(n));
        if is_safelisted(n, v) {
            safe.push(name);
            total += v.len();
        } else {
            let known = SAFELISTED_NAMES.contains(&name.as_str());
            let reason = if !known {
                UnsafeReason::Name
            } else if v.len() > 128 {
                UnsafeReason::TooLong
            } else {
                UnsafeReason::Value
            };
            out.push(UnsafeHeader { name, reason });
        }
    }
    if total > 1024 {
        out.extend(safe.into_iter().map(|name| UnsafeHeader { name, reason: UnsafeReason::Budget }));
    }
    out
}

/// A response header block as received: header lines in order, names
/// case-insensitive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponseHeaders {
    pub lines: Vec<(Vec<u8>, Vec<u8>)>,
}

impl ResponseHeaders {
    /// `HttpResponseHeaders::GetNormalizedHeader`: every line with this name,
    /// values trimmed of spaces and tabs, joined by `, `.
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let mut out: Option<Vec<u8>> = None;
        for (n, v) in &self.lines {
            if n.eq_ignore_ascii_case(name.as_bytes()) {
                let v = trim_lws(v);
                match &mut out {
                    Some(o) => {
                        o.extend_from_slice(b", ");
                        o.extend_from_slice(v);
                    }
                    None => out = Some(v.to_vec()),
                }
            }
        }
        out
    }

    /// Distinct lower-cased names, sorted (the order `Headers` iterates in).
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.lines.iter().map(|(n, _)| from_latin1(&lower(n))).collect();
        v.sort();
        v.dedup();
        v
    }
}

/// `Access-Control-Allow-Methods` / `-Headers` parsed as Chromium does:
/// comma-separated, spaces and tabs trimmed, empty elements skipped, every
/// element a token. `Err` carries the first element that is not a token.
pub fn parse_allow_list(value: Option<&[u8]>, lowercase: bool) -> Result<Vec<Vec<u8>>, Vec<u8>> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let mut out: Vec<Vec<u8>> = Vec::new();
    for raw in split_quoted(value) {
        let e = trim_lws(raw);
        if e.is_empty() {
            continue;
        }
        if !is_token(e) {
            return Err(e.to_vec());
        }
        let e = if lowercase { lower(e) } else { e.to_vec() };
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

/// Splits at commas outside double quotes (base::StringTokenizer with `"` as
/// the quote character, backslash escapes inside quotes).
fn split_quoted(v: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let (mut start, mut i, mut in_quote) = (0, 0, false);
    while i < v.len() {
        let c = v[i];
        if in_quote {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_quote = false;
            }
        } else if c == b'"' {
            in_quote = true;
        } else if c == b',' {
            out.push(&v[start..i]);
            start = i + 1;
        }
        i += 1;
    }
    out.push(&v[start..v.len().max(start)]);
    out
}

/// Blink's `Access-Control-Expose-Headers` parser: tokens separated by commas
/// with optional spaces/tabs; any other character anywhere empties the whole
/// list. Names are lower-cased.
pub fn parse_expose_list(value: Option<&[u8]>) -> Result<Vec<String>, ()> {
    let Some(v) = value else { return Ok(Vec::new()) };
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let sp = |c: u8| c == b' ' || c == b'\t';
    loop {
        while i < v.len() && sp(v[i]) {
            i += 1;
        }
        if i < v.len() && v[i] == b',' {
            while i < v.len() && v[i] == b',' {
                i += 1;
            }
            continue;
        }
        if i == v.len() {
            return Ok(out);
        }
        let s = i;
        while i < v.len() && v[i] <= 0x7f && is_tchar(v[i]) {
            i += 1;
        }
        if i == s {
            return Err(());
        }
        let name = from_latin1(&lower(&v[s..i]));
        if !out.contains(&name) {
            out.push(name);
        }
        while i < v.len() && sp(v[i]) {
            i += 1;
        }
        if i == v.len() {
            return Ok(out);
        }
        if v[i] != b',' {
            return Err(());
        }
        i += 1;
    }
}

/// CORS-safelisted response header names (readable without Expose-Headers).
pub const SAFELISTED_RESPONSE: [&str; 7] =
    ["cache-control", "content-language", "content-length", "content-type", "expires", "last-modified", "pragma"];

/// How long Chromium caches a preflight result, from `Access-Control-Max-Age`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaxAge {
    /// Seconds the result stays in the preflight cache.
    pub seconds: u64,
    pub source: MaxAgeSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaxAgeSource {
    /// No header: Chromium's default of 5 seconds.
    Default,
    /// Not an integer (`base::StringToInt64` fails): the 5-second default.
    Unparsable,
    /// Negative: not cached.
    Negative,
    /// At or above Chromium's cap of 2 hours (7200 s): capped.
    Capped,
    /// Used as given.
    Given,
}

/// `ParseAccessControlMaxAge`.
pub fn parse_max_age(value: Option<&[u8]>) -> MaxAge {
    let Some(v) = value else { return MaxAge { seconds: 5, source: MaxAgeSource::Default } };
    let parsed = string_to_i64(v);
    match parsed {
        None => MaxAge { seconds: 5, source: MaxAgeSource::Unparsable },
        Some(s) if s < 0 => MaxAge { seconds: 0, source: MaxAgeSource::Negative },
        Some(s) if s >= 7200 => MaxAge { seconds: 7200, source: MaxAgeSource::Capped },
        Some(s) => MaxAge { seconds: s as u64, source: MaxAgeSource::Given },
    }
}

/// `base::StringToInt64`: optional `-` or `+` then digits only, no whitespace,
/// in range.
fn string_to_i64(v: &[u8]) -> Option<i64> {
    let (neg, d) = match v.first() {
        Some(b'-') => (true, &v[1..]),
        Some(b'+') => (false, &v[1..]),
        _ => (false, v),
    };
    if d.is_empty() || !d.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut x: i64 = 0;
    for &c in d {
        let digit = (c - b'0') as i64;
        x = x.checked_mul(10)?;
        x = if neg { x.checked_sub(digit)? } else { x.checked_add(digit)? };
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn safelist() {
        assert!(is_safelisted(b"Content-Type", b"text/plain;charset=UTF-8"));
        assert!(is_safelisted(b"content-type", b"Multipart/Form-Data; boundary=x"));
        assert!(!is_safelisted(b"content-type", b"application/json"));
        assert!(!is_safelisted(b"content-type", b"text /plain"));
        assert!(!is_safelisted(b"accept", b"a@b"));
        assert!(is_safelisted(b"range", b"bytes=0-"));
        assert!(!is_safelisted(b"range", b"bytes=-5"));
        assert!(!is_safelisted(b"range", b"bytes=5-4"));
        assert!(is_safelisted(b"dpr", b"1.5"));
        assert!(!is_safelisted(b"dpr", b"1."));
        assert!(!is_safelisted(b"intervention", b"x"));
        assert!(!is_safelisted(b"accept", &[b'a'; 129]));
    }

    #[test]
    fn lists() {
        assert_eq!(parse_allow_list(Some(b" PUT ,, GET,"), false), Ok(vec![b"PUT".to_vec(), b"GET".to_vec()]));
        assert_eq!(parse_allow_list(Some(b"PU T"), false), Err(b"PU T".to_vec()));
        assert_eq!(parse_expose_list(Some(b",a, B ,")), Ok(vec!["a".into(), "b".into()]));
        assert_eq!(parse_expose_list(Some(b"a b")), Err(()));
        assert_eq!(parse_max_age(Some(b"+5")).seconds, 5);
        assert_eq!(parse_max_age(Some(b"-1")).seconds, 0);
        assert_eq!(parse_max_age(Some(b"86400")).seconds, 7200);
        assert_eq!(parse_max_age(Some(b" 5")).source, MaxAgeSource::Unparsable);
    }
}
