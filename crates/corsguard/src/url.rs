//! Just enough of the WHATWG URL parser to know a URL's origin: scheme, host
//! (domains lower-cased, IPv4 numbers and IPv6 addresses in canonical form),
//! port with the scheme default dropped, userinfo, and the path and query that
//! Chromium prints in its console messages. Non-ASCII hosts are refused rather
//! than guessed at: give the `xn--` form (see the `idnaguard` crate).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// A host as the URL standard serializes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Domain(String),
    Ipv4(u32),
    Ipv6([u16; 8]),
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Host::Domain(d) => f.write_str(d),
            Host::Ipv4(a) => write!(f, "{}.{}.{}.{}", a >> 24, (a >> 16) & 255, (a >> 8) & 255, a & 255),
            Host::Ipv6(p) => {
                f.write_str("[")?;
                // RFC 5952: compress the longest run of two or more zero pieces.
                let (mut best, mut best_len, mut i) = (usize::MAX, 1, 0);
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
                let mut i = 0;
                while i < 8 {
                    if i == best {
                        f.write_str(if i == 0 { "::" } else { ":" })?;
                        i += best_len;
                        continue;
                    }
                    write!(f, "{:x}", p[i])?;
                    if i < 7 {
                        f.write_str(":")?;
                    }
                    i += 1;
                }
                f.write_str("]")
            }
        }
    }
}

/// An origin: a scheme/host/port tuple, or the opaque origin of a sandboxed
/// document (serialized as `null`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Opaque,
    Tuple { scheme: String, host: Host, port: Option<u16> },
}

impl Origin {
    /// Parses a page origin: `null`, or a URL whose path is ignored
    /// (`https://app.example`, `https://app.example/some/page`).
    pub fn parse(s: &str) -> Result<Origin, UrlError> {
        if s.trim() == "null" {
            return Ok(Origin::Opaque);
        }
        Ok(Url::parse(s)?.origin())
    }

    /// The ASCII serialization (`https://app.example`, `http://127.0.0.1:8080`, `null`).
    pub fn serialize(&self) -> String {
        self.to_string()
    }

    /// Same origin in the HTML sense. An opaque origin is never the same as a
    /// URL's origin.
    pub fn same_origin(&self, other: &Origin) -> bool {
        match (self, other) {
            (Origin::Tuple { .. }, Origin::Tuple { .. }) => self == other,
            _ => false,
        }
    }

    pub fn is_opaque(&self) -> bool {
        matches!(self, Origin::Opaque)
    }

    pub fn host(&self) -> Option<&Host> {
        match self {
            Origin::Tuple { host, .. } => Some(host),
            Origin::Opaque => None,
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Origin::Opaque => f.write_str("null"),
            Origin::Tuple { scheme, host, port } => {
                write!(f, "{scheme}://{host}")?;
                if let Some(p) = port {
                    write!(f, ":{p}")?;
                }
                Ok(())
            }
        }
    }
}

/// Why a URL or origin could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// No `scheme:` prefix.
    NoScheme,
    /// Only `http` and `https` URLs are modeled (CORS needs an HTTP(S) URL).
    UnsupportedScheme(String),
    EmptyHost,
    InvalidHost(String),
    /// Non-ASCII host: give the punycode (`xn--`) form.
    NonAsciiHost(String),
    InvalidPort(String),
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UrlError::NoScheme => f.write_str("not an absolute URL (no scheme)"),
            UrlError::UnsupportedScheme(s) => write!(f, "scheme '{s}' is not modeled (http and https only)"),
            UrlError::EmptyHost => f.write_str("empty host"),
            UrlError::InvalidHost(h) => write!(f, "invalid host '{h}'"),
            UrlError::NonAsciiHost(h) => write!(f, "non-ASCII host '{h}': give the punycode (xn--) form"),
            UrlError::InvalidPort(p) => write!(f, "invalid port '{p}'"),
        }
    }
}

/// A parsed `http:` or `https:` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub username: String,
    pub password: String,
    pub host: Host,
    /// `None` when absent or equal to the scheme's default port.
    pub port: Option<u16>,
    /// Path and query, always starting with `/`; the fragment is dropped.
    pub path: String,
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

/// `scheme:` prefix, lower-cased, if `s` starts with one.
fn split_scheme(s: &str) -> Option<(String, &str)> {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'-' | b'.')) {
        i += 1;
    }
    if i < b.len() && b[i] == b':' { Some((s[..i].to_ascii_lowercase(), &s[i + 1..])) } else { None }
}

/// Removes leading/trailing C0 controls and spaces and every tab and newline,
/// as the URL parser does before it starts.
fn clean(s: &str) -> String {
    s.trim_matches(|c: char| c <= ' ').chars().filter(|&c| c != '\t' && c != '\n' && c != '\r').collect()
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(x), Some(y)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((x * 16 + y) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn parse_ipv4_number(s: &str) -> Option<u64> {
    let (digits, radix) = if s.len() >= 2 && (s.starts_with("0x") || s.starts_with("0X")) {
        (&s[2..], 16)
    } else if s.len() >= 2 && s.starts_with('0') {
        (&s[1..], 8)
    } else {
        (s, 10)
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

/// WHATWG "ends in a number" + IPv4 parser. `Ok(None)` = not an IPv4 address.
fn parse_ipv4(host: &str) -> Result<Option<u32>, ()> {
    let mut parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    let last = parts.last().copied().unwrap_or("");
    let ends_in_number = (!last.is_empty() && last.bytes().all(|c| c.is_ascii_digit()))
        || ((last.starts_with("0x") || last.starts_with("0X")) && last[2..].bytes().all(|c| c.is_ascii_hexdigit()));
    if !ends_in_number {
        return Ok(None);
    }
    if parts.len() > 4 {
        return Err(());
    }
    let mut nums = Vec::new();
    for p in &parts {
        if p.is_empty() {
            return Err(());
        }
        nums.push(parse_ipv4_number(p).ok_or(())?);
    }
    let n = nums.len();
    for x in &nums[..n - 1] {
        if *x > 255 {
            return Err(());
        }
    }
    if nums[n - 1] >= 256u64.pow((5 - n) as u32) {
        return Err(());
    }
    let mut v = nums[n - 1];
    for (i, x) in nums[..n - 1].iter().enumerate() {
        v += x * 256u64.pow((3 - i) as u32);
    }
    Ok(Some(v as u32))
}

fn parse_ipv6(s: &str) -> Option<[u16; 8]> {
    let b = s.as_bytes();
    let mut a = [0u16; 8];
    let (mut piece, mut compress, mut i) = (0usize, None, 0usize);
    if b.first() == Some(&b':') {
        if b.get(1) != Some(&b':') {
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
        let (mut value, mut len) = (0u32, 0);
        while len < 4 && i < b.len() && b[i].is_ascii_hexdigit() {
            value = value * 16 + (b[i] as char).to_digit(16)?;
            i += 1;
            len += 1;
        }
        if i < b.len() && b[i] == b'.' {
            if len == 0 || piece > 6 {
                return None;
            }
            i -= len;
            let mut seen = 0;
            while i < b.len() {
                if seen > 0 {
                    if b[i] == b'.' && seen < 4 {
                        i += 1;
                    } else {
                        return None;
                    }
                }
                if i >= b.len() || !b[i].is_ascii_digit() {
                    return None;
                }
                let mut v: Option<u32> = None;
                while i < b.len() && b[i].is_ascii_digit() {
                    let d = (b[i] - b'0') as u32;
                    v = match v {
                        None => Some(d),
                        Some(0) => return None,
                        Some(x) => Some(x * 10 + d),
                    };
                    if v? > 255 {
                        return None;
                    }
                    i += 1;
                }
                a[piece] = a[piece] * 256 + v? as u16;
                seen += 1;
                if seen == 2 || seen == 4 {
                    piece += 1;
                }
            }
            if seen != 4 {
                return None;
            }
            break;
        } else if i < b.len() && b[i] == b':' {
            i += 1;
            if i >= b.len() {
                return None;
            }
        } else if i < b.len() {
            return None;
        }
        a[piece] = value as u16;
        piece += 1;
    }
    if let Some(c) = compress {
        let mut swaps = piece - c;
        piece = 7;
        while piece != 0 && swaps > 0 {
            a.swap(piece, c + swaps - 1);
            piece -= 1;
            swaps -= 1;
        }
    } else if piece != 8 {
        return None;
    }
    Some(a)
}

fn parse_host(raw: &str) -> Result<Host, UrlError> {
    if raw.is_empty() {
        return Err(UrlError::EmptyHost);
    }
    if let Some(inner) = raw.strip_prefix('[') {
        let inner = inner.strip_suffix(']').ok_or_else(|| UrlError::InvalidHost(raw.to_string()))?;
        return parse_ipv6(inner).map(Host::Ipv6).ok_or_else(|| UrlError::InvalidHost(raw.to_string()));
    }
    let bytes = percent_decode(raw);
    let decoded = String::from_utf8(bytes).map_err(|_| UrlError::InvalidHost(raw.to_string()))?;
    if !decoded.is_ascii() {
        return Err(UrlError::NonAsciiHost(decoded));
    }
    let lower = decoded.to_ascii_lowercase();
    if lower.is_empty() {
        return Err(UrlError::EmptyHost);
    }
    // Forbidden domain code points (C0 controls, space, # % / : < > ? @ [ \ ] ^ | and DEL).
    if lower.bytes().any(|c| c <= 0x20 || c == 0x7f || b"#%/:<>?@[\\]^|".contains(&c)) {
        return Err(UrlError::InvalidHost(raw.to_string()));
    }
    match parse_ipv4(&lower) {
        Ok(Some(v)) => Ok(Host::Ipv4(v)),
        Ok(None) => Ok(Host::Domain(lower)),
        Err(()) => Err(UrlError::InvalidHost(raw.to_string())),
    }
}

impl Url {
    /// Parses an absolute `http:` / `https:` URL.
    pub fn parse(input: &str) -> Result<Url, UrlError> {
        let s = clean(input);
        let (scheme, rest) = split_scheme(&s).ok_or(UrlError::NoScheme)?;
        if scheme != "http" && scheme != "https" {
            return Err(UrlError::UnsupportedScheme(scheme));
        }
        let rest = rest.trim_start_matches(['/', '\\']);
        let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        let (userinfo, hostport) = match authority.rfind('@') {
            Some(i) => (Some(&authority[..i]), &authority[i + 1..]),
            None => (None, authority),
        };
        let (username, password) = match userinfo {
            Some(u) => match u.find(':') {
                Some(i) => (u[..i].to_string(), u[i + 1..].to_string()),
                None => (u.to_string(), String::new()),
            },
            None => (String::new(), String::new()),
        };
        let (host_str, port_str) = if hostport.starts_with('[') {
            match hostport.find(']') {
                Some(i) => {
                    let after = &hostport[i + 1..];
                    match after.strip_prefix(':') {
                        Some(p) => (&hostport[..=i], Some(p)),
                        None if after.is_empty() => (&hostport[..=i], None),
                        None => return Err(UrlError::InvalidHost(hostport.to_string())),
                    }
                }
                None => return Err(UrlError::InvalidHost(hostport.to_string())),
            }
        } else {
            match hostport.rfind(':') {
                Some(i) => (&hostport[..i], Some(&hostport[i + 1..])),
                None => (hostport, None),
            }
        };
        let host = parse_host(host_str)?;
        let port = match port_str {
            None | Some("") => None,
            Some(p) => {
                if !p.bytes().all(|c| c.is_ascii_digit()) {
                    return Err(UrlError::InvalidPort(p.to_string()));
                }
                let v: u32 = p.trim_start_matches('0').parse().unwrap_or(if p.len() > 5 { u32::MAX } else { 0 });
                if v > 65535 {
                    return Err(UrlError::InvalidPort(p.to_string()));
                }
                Some(v as u16)
            }
        };
        let port = if port == default_port(&scheme) { None } else { port };
        let mut path = tail.split('#').next().unwrap_or("").to_string();
        let qpos = path.find('?').unwrap_or(path.len());
        let (p, q) = path.split_at(qpos);
        let p = p.replace('\\', "/");
        path = format!("{}{}", if p.is_empty() { "/" } else { &p }, q);
        Ok(Url { scheme, username, password, host, port, path: remove_dot_segments(&path) })
    }

    pub fn origin(&self) -> Origin {
        Origin::Tuple { scheme: self.scheme.clone(), host: self.host.clone(), port: self.port }
    }

    /// The URL includes credentials (a username or a password).
    pub fn has_credentials(&self) -> bool {
        !self.username.is_empty() || !self.password.is_empty()
    }

    /// Resolves a `Location` header value against this URL.
    pub fn resolve(&self, location: &str) -> Result<Url, UrlError> {
        let loc = clean(location);
        if let Some((scheme, _)) = split_scheme(&loc) {
            if scheme == "http" || scheme == "https" || scheme != self.scheme {
                return Url::parse(&loc);
            }
            // "http:foo" relative to an http: URL: same scheme, relative path.
            let rest = &loc[scheme.len() + 1..];
            if rest.starts_with('/') || rest.starts_with('\\') {
                return Url::parse(&format!("{}://{}", self.scheme, rest.trim_start_matches(['/', '\\'])));
            }
            return self.resolve(rest);
        }
        if loc.starts_with("//") || loc.starts_with("\\\\") || loc.starts_with("/\\") || loc.starts_with("\\/") {
            return Url::parse(&format!("{}:{}", self.scheme, loc));
        }
        let mut u = self.clone();
        let base_path = self.path.split('?').next().unwrap_or("/");
        let loc = loc.split('#').next().unwrap_or("");
        if loc.is_empty() {
            return Ok(u);
        }
        u.path = if loc.starts_with('/') || loc.starts_with('\\') {
            remove_dot_segments(&loc.replace('\\', "/"))
        } else if loc.starts_with('?') {
            format!("{base_path}{loc}")
        } else {
            let dir = &base_path[..base_path.rfind('/').map_or(0, |i| i + 1)];
            remove_dot_segments(&format!("{dir}{}", loc.replace('\\', "/")))
        };
        Ok(u)
    }

    /// The URL as Chromium prints it in console messages.
    pub fn serialize(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://", self.scheme)?;
        if self.has_credentials() {
            f.write_str(&self.username)?;
            if !self.password.is_empty() {
                write!(f, ":{}", self.password)?;
            }
            f.write_str("@")?;
        }
        write!(f, "{}", self.host)?;
        if let Some(p) = self.port {
            write!(f, ":{p}")?;
        }
        f.write_str(&self.path)
    }
}

fn remove_dot_segments(path: &str) -> String {
    let (p, q) = match path.find('?') {
        Some(i) => (&path[..i], &path[i..]),
        None => (path, ""),
    };
    if !p.split('/').any(|s| s == "." || s == ".." || s.eq_ignore_ascii_case("%2e") || s.eq_ignore_ascii_case("%2e%2e")) {
        return path.to_string();
    }
    let mut out: Vec<&str> = Vec::new();
    let segs: Vec<&str> = p.split('/').skip(1).collect();
    let n = segs.len();
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == n;
        let lower = s.to_ascii_lowercase();
        if lower == ".." || lower == ".%2e" || lower == "%2e." || lower == "%2e%2e" {
            out.pop();
            if last {
                out.push("");
            }
        } else if lower == "." || lower == "%2e" {
            if last {
                out.push("");
            }
        } else {
            out.push(s);
        }
    }
    let mut r = String::new();
    for s in out {
        r.push('/');
        r.push_str(s);
    }
    if r.is_empty() {
        r.push('/');
    }
    r.push_str(q);
    r
}

/// Chromium's IP address spaces (Local Network Access).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AddressSpace {
    Loopback,
    Local,
    Public,
}

impl AddressSpace {
    pub fn name(self) -> &'static str {
        match self {
            AddressSpace::Loopback => "loopback",
            AddressSpace::Local => "local",
            AddressSpace::Public => "public",
        }
    }

    pub fn parse(s: &str) -> Option<AddressSpace> {
        match s {
            "loopback" => Some(AddressSpace::Loopback),
            "local" | "private" => Some(AddressSpace::Local),
            "public" => Some(AddressSpace::Public),
            _ => None,
        }
    }

    /// Chromium's table (`ip_address_space_util.cc`) for IP literals;
    /// `localhost` names are loopback, `.local` names local, other names unknown.
    pub fn of_host(host: &Host) -> Option<AddressSpace> {
        use AddressSpace::*;
        match host {
            Host::Ipv4(a) => {
                let m = |net: u32, bits: u32| (a >> (32 - bits)) == (net >> (32 - bits));
                Some(if *a == 0 || m(0x7f00_0000, 8) {
                    Loopback
                } else if m(0x0a00_0000, 8)
                    || m(0xac10_0000, 12)
                    || m(0xc0a8_0000, 16)
                    || m(0xa9fe_0000, 16)
                    || m(0x0000_0000, 8)
                    || m(0x6440_0000, 10)
                {
                    Local
                } else {
                    Public
                })
            }
            Host::Ipv6(p) => {
                if p[..7].iter().all(|&x| x == 0) && (p[7] == 1 || p[7] == 0) {
                    return Some(Loopback);
                }
                if p[..5].iter().all(|&x| x == 0) && p[5] == 0xffff {
                    return AddressSpace::of_host(&Host::Ipv4(((p[6] as u32) << 16) | p[7] as u32));
                }
                Some(
                    if (p[0] & 0xfe00) == 0xfc00
                        || (p[0] & 0xffc0) == 0xfe80
                        || (p[0] & 0xffc0) == 0xfec0
                        || (p[0] == 0x2001 && p[1] == 0x0db8)
                        || (p[0] & 0xfff0) == 0x3ff0
                    {
                        Local
                    } else {
                        Public
                    },
                )
            }
            Host::Domain(d) => {
                if d == "localhost" || d.ends_with(".localhost") {
                    Some(Loopback)
                } else if d == "local" || d.ends_with(".local") {
                    Some(Local)
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        let o = |s: &str| Origin::parse(s).unwrap().serialize();
        assert_eq!(o("HTTPS://App.Example:443/x?y#z"), "https://app.example");
        assert_eq!(o("http://127.0.0.1:80"), "http://127.0.0.1");
        assert_eq!(o("http://0x7f.1:8080"), "http://127.0.0.1:8080");
        assert_eq!(o("http://[0:0::1]:81/"), "http://[::1]:81");
        assert_eq!(o("http://[2001:db8:0:0:1:0:0:1]"), "http://[2001:db8::1:0:0:1]");
        assert_eq!(o("http://[::ffff:127.0.0.1]"), "http://[::ffff:7f00:1]");
        assert_eq!(o("null"), "null");
        assert!(Origin::parse("ftp://x").is_err());
        assert!(Origin::parse("http://exämple.com").is_err());
        assert!(Origin::parse("http://1.2.3.4.5").is_err());
        assert!(Origin::parse("http://a:99999").is_err());
    }

    #[test]
    fn resolve() {
        let base = Url::parse("http://a.test:8080/c/x/0?q").unwrap();
        let r = |s: &str| base.resolve(s).unwrap().serialize();
        assert_eq!(r("1"), "http://a.test:8080/c/x/1");
        assert_eq!(r("/z"), "http://a.test:8080/z");
        assert_eq!(r("//b.test/z"), "http://b.test/z");
        assert_eq!(r("https://u:p@c.test/"), "https://u:p@c.test/");
        assert_eq!(r("../y"), "http://a.test:8080/c/y");
        assert!(base.resolve("http://u@b.test/").unwrap().has_credentials());
    }

    #[test]
    fn spaces() {
        let s = |u: &str| AddressSpace::of_host(&Url::parse(u).unwrap().host);
        assert_eq!(s("http://127.0.0.1"), Some(AddressSpace::Loopback));
        assert_eq!(s("http://192.168.1.1"), Some(AddressSpace::Local));
        assert_eq!(s("http://8.8.8.8"), Some(AddressSpace::Public));
        assert_eq!(s("http://[::1]"), Some(AddressSpace::Loopback));
        assert_eq!(s("http://[fd00::1]"), Some(AddressSpace::Local));
        assert_eq!(s("http://printer.local"), Some(AddressSpace::Local));
        assert_eq!(s("http://example.com"), None);
    }
}
