//! The parts of a URL that CSP matching reads: scheme, host, port and path,
//! canonicalized the way Chromium's URL parser does before Blink matches them.
//!
//! This is not a general URL parser. It parses absolute URLs, resolves a
//! reference against an absolute base for the command line, and canonicalizes
//! what CSP compares:
//!
//! - the scheme is lowercased;
//! - for the special schemes (`http`, `https`, `ws`, `wss`, `ftp`, `file`)
//!   leading slashes and backslashes are skipped, user info is dropped, the host
//!   is lowercased, IPv4 hosts in any WHATWG form (`0x7f.1`) become dotted
//!   decimal, IPv6 hosts are compressed, a port equal to the scheme's default is
//!   dropped, backslashes in the path become `/` and dot segments (also `%2e`)
//!   are removed;
//! - every other scheme (`data:`, `blob:`, `javascript:`, custom schemes) has no
//!   host, as in Chromium, and the rest up to `?` or `#` is the path.
//!
//! Hosts with non-ASCII characters or percent signs need IDNA processing, which
//! this crate does not do: [`Url::parse`] refuses them with
//! [`UrlError::NeedsIdna`]. Pass the Punycode form (`xn--...`), which is also the
//! only form a CSP source expression can name.
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// A parsed absolute URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    scheme: String,
    host: Option<String>,
    port: Option<u16>,
    path: String,
    query: Option<String>,
}

/// Why a URL could not be parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// No `scheme:` at the start: a relative reference needs a base URL.
    Relative,
    /// A special URL (`http:` ...) without a host.
    EmptyHost,
    /// The host holds a character no host can hold.
    BadHost(char),
    /// The host holds non-ASCII characters or `%`: give its Punycode form.
    NeedsIdna,
    /// The host ends in a number but is not a valid IPv4 address.
    BadIpv4,
    /// The bracketed host is not a valid IPv6 address.
    BadIpv6,
    /// The port is not a number from 0 to 65535.
    BadPort,
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UrlError::Relative => f.write_str("not an absolute URL (no scheme); give a base URL"),
            UrlError::EmptyHost => f.write_str("the URL has no host"),
            UrlError::BadHost(c) => write!(f, "the host holds {c:?}, which no host can hold"),
            UrlError::NeedsIdna => {
                f.write_str("the host holds non-ASCII characters or '%'; give its Punycode (xn--) form")
            }
            UrlError::BadIpv4 => f.write_str("the host ends in a number but is not a valid IPv4 address"),
            UrlError::BadIpv6 => f.write_str("the bracketed host is not a valid IPv6 address"),
            UrlError::BadPort => f.write_str("the port is not a number from 0 to 65535"),
        }
    }
}

/// The default port of a scheme, as Chromium's URL library knows it.
pub fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

/// Whether Chromium parses `scheme` as a standard URL with a host.
pub fn is_special(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss" | "ftp" | "file")
}

fn is_scheme_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'+' || c == b'-' || c == b'.'
}

/// The scheme of an absolute URL string (before `:`), if it has one.
fn scheme_of(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < b.len() && is_scheme_char(b[i]) {
        i += 1;
    }
    (i < b.len() && b[i] == b':').then(|| &s[..i])
}

impl Url {
    /// Parse an absolute URL.
    pub fn parse(input: &str) -> Result<Url, UrlError> {
        let cleaned = clean(input);
        let s = cleaned.as_str();
        let bytes = s.as_bytes();
        if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
            return Err(UrlError::Relative);
        }
        let mut i = 1;
        while i < bytes.len() && is_scheme_char(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            return Err(UrlError::Relative);
        }
        let scheme = s[..i].to_ascii_lowercase();
        let rest = &s[i + 1..];
        if is_special(&scheme) {
            parse_special(scheme, rest)
        } else {
            let (path, query) = split_query(rest, false);
            Ok(Url { scheme, host: None, port: None, path: encode(path, C0), query })
        }
    }

    /// Resolve `input` against `base` (a reference like `/js/app.js`,
    /// `//cdn.example/x.js`, `../a.css` or `?v=2`), or parse it when it is
    /// absolute.
    pub fn join(base: &Url, input: &str) -> Result<Url, UrlError> {
        let cleaned = clean(input);
        let mut r = cleaned.as_str();
        if let Some(scheme) = scheme_of(r) {
            // `http:x` against an http: base is relative (WHATWG "special
            // relative or authority state"); any other scheme is absolute.
            if !(base.is_special() && base.scheme != "file" && scheme.eq_ignore_ascii_case(&base.scheme)) {
                return Url::parse(r);
            }
            r = &r[scheme.len() + 1..];
        }
        if !base.is_special() {
            return Err(UrlError::Relative);
        }
        let origin = base.authority_prefix();
        let slash = |c: char| c == '/' || c == '\\';
        let joined = if r.starts_with("//") || r.starts_with("\\\\") || r.starts_with("/\\") || r.starts_with("\\/") {
            alloc::format!("{}:{}", base.scheme, r)
        } else if r.starts_with(slash) {
            alloc::format!("{origin}{r}")
        } else if r.starts_with('?') {
            alloc::format!("{origin}{}{r}", base.path)
        } else if r.starts_with('#') || r.is_empty() {
            alloc::format!(
                "{origin}{}{}",
                base.path,
                base.query.as_ref().map(|q| alloc::format!("?{q}")).unwrap_or_default()
            )
        } else {
            let dir = match base.path.rfind('/') {
                Some(k) => &base.path[..=k],
                None => "/",
            };
            alloc::format!("{origin}{dir}{r}")
        };
        Url::parse(&joined)
    }

    fn authority_prefix(&self) -> String {
        let mut s = String::new();
        s.push_str(&self.scheme);
        s.push_str("://");
        if let Some(h) = &self.host {
            s.push_str(h);
        }
        if let Some(p) = self.port {
            s.push(':');
            s.push_str(&p.to_string());
        }
        s
    }

    /// The lowercase scheme, without `:`.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// The canonical host of a special URL; `None` for other schemes (Chromium
    /// gives them no host). `file:` URLs may have an empty host.
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The port when the URL names one that is not the scheme's default.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// The port, or the scheme's default port.
    pub fn effective_port(&self) -> Option<u16> {
        self.port.or_else(|| default_port(&self.scheme))
    }

    /// The path: `/`-rooted and without dot segments for special URLs, the
    /// rest of the URL up to `?` or `#` for others.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The query without `?`, when there is one.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// Whether the scheme is one Chromium parses with a host.
    pub fn is_special(&self) -> bool {
        is_special(&self.scheme)
    }

    /// The origin, serialized (`https://example.com:8443`), or `null` for
    /// schemes without one.
    pub fn origin(&self) -> String {
        match (&self.host, self.scheme.as_str()) {
            (Some(_), "http" | "https" | "ws" | "wss" | "ftp") => self.authority_prefix(),
            _ => "null".to_string(),
        }
    }
}

impl fmt::Display for Url {
    /// The URL without user info and fragment.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_special() {
            f.write_str(&self.authority_prefix())?;
        } else {
            write!(f, "{}:", self.scheme)?;
        }
        f.write_str(&self.path)?;
        if let Some(q) = &self.query {
            write!(f, "?{q}")?;
        }
        Ok(())
    }
}

/// Strip leading and trailing C0 controls and spaces, and remove tabs and
/// newlines, as the WHATWG URL parser does first.
fn clean(input: &str) -> String {
    let t = input.trim_matches(|c: char| c <= ' ');
    t.chars().filter(|&c| c != '\t' && c != '\n' && c != '\r').collect()
}

fn split_query(rest: &str, special: bool) -> (&str, Option<String>) {
    let end = rest.find('#').unwrap_or(rest.len());
    let rest = &rest[..end];
    match rest.find('?') {
        Some(q) => (&rest[..q], Some(encode(&rest[q + 1..], if special { SPECIAL_QUERY } else { QUERY }))),
        None => (rest, None),
    }
}

/// WHATWG percent-encode sets, beyond C0 controls and non-ASCII.
const QUERY: &str = " \"#<>";
const SPECIAL_QUERY: &str = " \"#<>'";
const PATH: &str = " \"#<>?^`{}";
const C0: &str = "";

/// UTF-8 percent-encode the code points of `s` in the set (C0 controls,
/// DEL and non-ASCII are always in it).
fn encode(s: &str, set: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !(' '..='~').contains(&c) || set.contains(c) {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&alloc::format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_special(scheme: String, rest: &str) -> Result<Url, UrlError> {
    let is_sep = |c: char| c == '/' || c == '\\';
    let after_slashes = rest.trim_start_matches(is_sep);
    if scheme == "file" {
        let b = rest.as_bytes();
        let two = b.len() >= 2 && matches!(b[0], b'/' | b'\\') && matches!(b[1], b'/' | b'\\');
        let (host, tail) = if two {
            let after = &rest[2..];
            let end = after.find(['/', '\\', '?', '#']).unwrap_or(after.len());
            let h = &after[..end];
            if h.is_empty() || h.eq_ignore_ascii_case("localhost") {
                (String::new(), &after[end..])
            } else {
                (parse_host(h)?, &after[end..])
            }
        } else {
            (String::new(), rest)
        };
        let (path, query) = split_query(tail, true);
        return Ok(Url { scheme, host: Some(host), port: None, path: normalize_path(path), query });
    }
    let end = after_slashes.find(['/', '\\', '?', '#']).unwrap_or(after_slashes.len());
    let authority = &after_slashes[..end];
    let tail = &after_slashes[end..];
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    let (host_text, port_text) = if hostport.starts_with('[') {
        match hostport.find(']') {
            Some(close) => {
                let after = &hostport[close + 1..];
                if after.is_empty() {
                    (&hostport[..=close], None)
                } else if let Some(p) = after.strip_prefix(':') {
                    (&hostport[..=close], Some(p))
                } else {
                    return Err(UrlError::BadIpv6);
                }
            }
            None => return Err(UrlError::BadIpv6),
        }
    } else {
        match hostport.rfind(':') {
            Some(c) => (&hostport[..c], Some(&hostport[c + 1..])),
            None => (hostport, None),
        }
    };
    if host_text.is_empty() {
        return Err(UrlError::EmptyHost);
    }
    let host = parse_host(host_text)?;
    let port = match port_text {
        None | Some("") => None,
        Some(p) => {
            if !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(UrlError::BadPort);
            }
            let digits = p.trim_start_matches('0');
            if digits.len() > 5 {
                return Err(UrlError::BadPort);
            }
            let v: u32 = if digits.is_empty() { 0 } else { digits.parse().map_err(|_| UrlError::BadPort)? };
            if v > 65535 {
                return Err(UrlError::BadPort);
            }
            let v = v as u16;
            if default_port(&scheme) == Some(v) { None } else { Some(v) }
        }
    };
    let (path, query) = split_query(tail, true);
    Ok(Url { scheme, host: Some(host), port, path: normalize_path(path), query })
}

/// Canonicalize the host of a special URL.
fn parse_host(h: &str) -> Result<String, UrlError> {
    if let Some(inner) = h.strip_prefix('[') {
        let inner = inner.strip_suffix(']').ok_or(UrlError::BadIpv6)?;
        let pieces = parse_ipv6(inner).ok_or(UrlError::BadIpv6)?;
        return Ok(alloc::format!("[{}]", serialize_ipv6(&pieces)));
    }
    for c in h.chars() {
        if !c.is_ascii() || c == '%' {
            return Err(UrlError::NeedsIdna);
        }
        if c <= ' '
            || c == '\u{7f}'
            || matches!(c, '#' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|')
        {
            return Err(UrlError::BadHost(c));
        }
    }
    let lower = h.to_ascii_lowercase();
    if ends_in_number(&lower) {
        let v = parse_ipv4(&lower).ok_or(UrlError::BadIpv4)?;
        return Ok(alloc::format!("{}.{}.{}.{}", v >> 24, (v >> 16) & 255, (v >> 8) & 255, v & 255));
    }
    Ok(lower)
}

fn ends_in_number(h: &str) -> bool {
    let mut parts: Vec<&str> = h.split('.').collect();
    if parts.last() == Some(&"") {
        if parts.len() == 1 {
            return false;
        }
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    ipv4_number(last).is_some()
}

fn ipv4_number(p: &str) -> Option<u64> {
    if p.is_empty() {
        return None;
    }
    let (digits, radix) = if let Some(x) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
        (x, 16)
    } else if p.len() > 1 && p.starts_with('0') {
        (&p[1..], 8)
    } else {
        (p, 10)
    };
    if digits.is_empty() {
        return Some(0);
    }
    let mut v: u64 = 0;
    for c in digits.chars() {
        let d = c.to_digit(radix)? as u64;
        v = v.saturating_mul(radix as u64).saturating_add(d);
    }
    Some(v)
}

fn parse_ipv4(h: &str) -> Option<u32> {
    let mut parts: Vec<&str> = h.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for p in &parts {
        nums.push(ipv4_number(p)?);
    }
    let n = nums.len();
    for &x in &nums[..n - 1] {
        if x > 255 {
            return None;
        }
    }
    let last = nums[n - 1];
    if last >= 256u64.pow((5 - n) as u32) {
        return None;
    }
    let mut v: u64 = last;
    for (i, &x) in nums[..n - 1].iter().enumerate() {
        v += x << (8 * (3 - i));
    }
    Some(v as u32)
}

fn parse_ipv6(s: &str) -> Option<[u16; 8]> {
    // WHATWG URL "IPv6 parser".
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied();
    let mut address = [0u16; 8];
    let mut piece = 0usize;
    let mut compress: Option<usize> = None;
    let mut i = 0usize;
    if at(0) == Some(b':') {
        if at(1) != Some(b':') {
            return None;
        }
        i = 2;
        piece = 1;
        compress = Some(1);
    }
    while i < b.len() {
        if piece == 8 {
            return None;
        }
        if b[i] == b':' {
            if compress.is_some() {
                return None;
            }
            i += 1;
            piece += 1;
            compress = Some(piece);
            continue;
        }
        let mut value: u32 = 0;
        let mut length = 0;
        while length < 4 && i < b.len() && b[i].is_ascii_hexdigit() {
            value = value * 16 + (b[i] as char).to_digit(16)?;
            i += 1;
            length += 1;
        }
        if at(i) == Some(b'.') {
            if length == 0 {
                return None;
            }
            i -= length;
            if piece > 6 {
                return None;
            }
            let mut seen = 0;
            while i < b.len() {
                let mut v4: Option<u32> = None;
                if seen > 0 {
                    if b[i] == b'.' && seen < 4 {
                        i += 1;
                    } else {
                        return None;
                    }
                }
                if !at(i).is_some_and(|c| c.is_ascii_digit()) {
                    return None;
                }
                while let Some(c) = at(i).filter(|c| c.is_ascii_digit()) {
                    let d = (c - b'0') as u32;
                    v4 = match v4 {
                        None => Some(d),
                        Some(0) => return None,
                        Some(x) => Some(x * 10 + d),
                    };
                    if v4? > 255 {
                        return None;
                    }
                    i += 1;
                }
                address[piece] = address[piece].wrapping_mul(0x100) + v4? as u16;
                seen += 1;
                if seen == 2 || seen == 4 {
                    piece += 1;
                }
            }
            if seen != 4 {
                return None;
            }
            break;
        } else if at(i) == Some(b':') {
            i += 1;
            if i == b.len() {
                return None;
            }
        } else if i < b.len() {
            return None;
        }
        address[piece] = value as u16;
        piece += 1;
    }
    if let Some(c) = compress {
        let mut swaps = piece - c;
        piece = 7;
        while piece != 0 && swaps > 0 {
            address.swap(piece, c + swaps - 1);
            piece -= 1;
            swaps -= 1;
        }
    } else if piece != 8 {
        return None;
    }
    Some(address)
}

fn serialize_ipv6(p: &[u16; 8]) -> String {
    // Longest run of two or more zero pieces, first one on a tie.
    let (mut best, mut best_len) = (usize::MAX, 1usize);
    let mut i = 0;
    while i < 8 {
        if p[i] == 0 {
            let start = i;
            while i < 8 && p[i] == 0 {
                i += 1;
            }
            if i - start > best_len {
                best = start;
                best_len = i - start;
            }
        } else {
            i += 1;
        }
    }
    let mut out = String::new();
    let mut i = 0;
    let mut ignore0 = false;
    while i < 8 {
        if ignore0 && p[i] == 0 {
            i += 1;
            continue;
        }
        ignore0 = false;
        if i == best {
            out.push_str(if i == 0 { "::" } else { ":" });
            ignore0 = true;
            i += 1;
            continue;
        }
        out.push_str(&alloc::format!("{:x}", p[i]));
        if i != 7 {
            out.push(':');
        }
        i += 1;
    }
    out
}

fn is_single_dot(s: &str) -> bool {
    s == "." || s.eq_ignore_ascii_case("%2e")
}

fn is_double_dot(s: &str) -> bool {
    matches!(s.to_ascii_lowercase().as_str(), ".." | ".%2e" | "%2e." | "%2e%2e")
}

/// Turn backslashes into slashes, root the path and remove dot segments.
fn normalize_path(path: &str) -> String {
    let p: String = path.chars().map(|c| if c == '\\' { '/' } else { c }).collect();
    let p = if p.starts_with('/') { p } else { alloc::format!("/{p}") };
    let segs: Vec<&str> = p[1..].split('/').collect();
    let mut out: Vec<&str> = Vec::new();
    let last = segs.len() - 1;
    for (i, s) in segs.iter().enumerate() {
        if is_double_dot(s) {
            out.pop();
            if i == last {
                out.push("");
            }
        } else if is_single_dot(s) {
            if i == last {
                out.push("");
            }
        } else {
            out.push(s);
        }
    }
    let mut r = String::with_capacity(p.len());
    for s in &out {
        r.push('/');
        r.push_str(&encode(s, PATH));
    }
    if r.is_empty() {
        r.push('/');
    }
    r
}

/// Percent-decode `s` as Chromium does before comparing CSP paths
/// (`DecodeURLEscapeSequences(kUtf8OrIsomorphic)`): the bytes are read as
/// UTF-8 when they are valid UTF-8, else each byte becomes the code point of
/// the same value.
pub fn decode_path(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = (b[i + 1] as char).to_digit(16);
            let l = b.get(i + 2).and_then(|&c| (c as char).to_digit(16));
            if let (Some(h), Some(l)) = (h, l) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&c| c as char).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn canonical_parts() {
        let u = p("HTTPS://User:pw@Example.COM:443/a/./b/../c?q#f");
        assert_eq!(
            (u.scheme(), u.host(), u.port(), u.path(), u.query()),
            ("https", Some("example.com"), None, "/a/c", Some("q"))
        );
        assert_eq!(p("http://example.com").path(), "/");
        assert_eq!(p("http:\\\\example.com\\a\\b").path(), "/a/b");
        assert_eq!(p("http:example.com/x").host(), Some("example.com"));
        assert_eq!(p("http://a.test:0080/").port(), None);
        assert_eq!(p("http://a.test:8080/").port(), Some(8080));
        assert_eq!(p("ws://a.test:443/").port(), Some(443));
        assert_eq!(p("http://0x7f.1/").host(), Some("127.0.0.1"));
        assert_eq!(p("http://127.1./").host(), Some("127.0.0.1"));
        assert_eq!(p("http://[0:0::1]/").host(), Some("[::1]"));
        assert_eq!(p("http://[1:0:0:2::3:0]/").host(), Some("[1::2:0:0:3:0]"));
        assert_eq!(p("http://[::ffff:192.168.0.1]/").host(), Some("[::ffff:c0a8:1]"));
        assert_eq!(p("http://a.test/%2e%2E/x/.%2e/y").path(), "/y");
        assert_eq!(p("data:text/plain,hi?x#y").path(), "text/plain,hi");
        assert_eq!(p("blob:https://a.test/uuid").host(), None);
        assert_eq!(p("file:///etc/hosts").path(), "/etc/hosts");
        assert_eq!(Url::parse("http://a.test:99999/"), Err(UrlError::BadPort));
        assert_eq!(Url::parse("http://xn--ls8h.la/").unwrap().host(), Some("xn--ls8h.la"));
        assert_eq!(Url::parse("http://é.test/"), Err(UrlError::NeedsIdna));
        assert_eq!(Url::parse("http://1.2.3.256/"), Err(UrlError::BadIpv4));
        assert_eq!(Url::parse("/x"), Err(UrlError::Relative));
    }

    #[test]
    fn join() {
        let b = p("https://a.test:8443/dir/page.html?x");
        assert_eq!(Url::join(&b, "/js/a.js").unwrap().to_string(), "https://a.test:8443/js/a.js");
        assert_eq!(Url::join(&b, "b.js").unwrap().to_string(), "https://a.test:8443/dir/b.js");
        assert_eq!(Url::join(&b, "../c.js").unwrap().to_string(), "https://a.test:8443/c.js");
        assert_eq!(Url::join(&b, "//cdn.test/x.js").unwrap().to_string(), "https://cdn.test/x.js");
        assert_eq!(Url::join(&b, "?v=2").unwrap().to_string(), "https://a.test:8443/dir/page.html?v=2");
        assert_eq!(Url::join(&b, "data:,x").unwrap().scheme(), "data");
    }

    #[test]
    fn decoding() {
        assert_eq!(decode_path("/a%2Fb/%C3%A9/%zz%4"), "/a/b/é/%zz%4");
        assert_eq!(decode_path("/%E9"), "/\u{e9}");
        assert_eq!(decode_path("/%41%2541"), "/A%41");
    }
}
