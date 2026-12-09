//! requests 2.34.2 `Session().get(url)` (urllib3 2.8.0, CPython 3.13.18):
//! the `(host, port)` it passes to `socket.getaddrinfo`, i.e. where the
//! request really goes, or the exception that stops it first.
//!
//! The path from a URL to a socket goes through three parsers:
//!
//! 1. `PreparedRequest.prepare_url`: urllib3 `parse_url`, then the URL is
//!    rebuilt (`urlunparse`) and re-quoted (`requote_uri`);
//! 2. `HTTPAdapter`: CPython `urlparse(prepared).hostname` / `.port` pick
//!    the connection pool;
//! 3. `HTTPConnectionPool`: urllib3 `_normalize_host` again, brackets off,
//!    then `create_connection` checks the name with the `idna` codec.
//!
//! Each step is modelled with the crate's urllib3 and CPython models.

use super::python::{self, py_lower, PyError};
use super::urllib3::{self, U3Error};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Where requests connects.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Destination {
    /// `http` or `https`.
    pub scheme: String,
    /// The host string given to `getaddrinfo`.
    pub host: String,
    /// The port given to `getaddrinfo`.
    pub port: u16,
    /// The prepared URL (`PreparedRequest.url`).
    pub prepared: String,
    /// The prepared URL has userinfo.
    pub has_userinfo: bool,
}

/// The exception requests raises before any connection attempt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReqError {
    /// `InvalidSchema` / `MissingSchema`: not an http(s) URL.
    Schema,
    /// `InvalidURL` from urllib3 `parse_url` (the original URL).
    ParseUrl(U3Error),
    /// `InvalidURL`: no host, or a host starting with `*` or `.`.
    Host,
    /// `ValueError` from CPython `urlparse` of the prepared URL.
    Urlparse(PyError),
    /// `UnicodeEncodeError`: URL credentials outside Latin-1 (Basic auth).
    AuthLatin1,
    /// `LocationParseError` from urllib3 `_normalize_host` on the pool's host.
    Pool(U3Error),
    /// `LocationParseError`: "label empty or too long" (the `idna` codec check).
    Label,
}

impl core::fmt::Display for ReqError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ReqError::Schema => f.write_str("InvalidSchema/MissingSchema: not an http(s) URL"),
            ReqError::ParseUrl(e) => write!(f, "InvalidURL ({e})"),
            ReqError::Host => f.write_str("InvalidURL: no host or invalid label"),
            ReqError::Urlparse(e) => write!(f, "urlparse of the prepared URL: {e}"),
            ReqError::AuthLatin1 => f.write_str("UnicodeEncodeError: credentials are not Latin-1"),
            ReqError::Pool(e) => write!(f, "urllib3 connection pool: {e}"),
            ReqError::Label => f.write_str("LocationParseError: label empty or too long"),
        }
    }
}

/// CPython `str.isspace()`.
fn py_isspace(c: char) -> bool {
    matches!(c, '\t'..='\r' | '\x1c'..='\x20' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')
}

/// `requests.utils.unquote_unreserved` (`None` = `InvalidURL`). The
/// prepared URL is ASCII, so `str.isalnum` is the ASCII test.
fn unquote_unreserved(uri: &str) -> Option<String> {
    let mut parts = uri.split('%');
    let mut out = String::from(parts.next().unwrap_or(""));
    for p in parts {
        let h = p.get(..2).filter(|h| h.len() == 2 && h.bytes().all(|b| b.is_ascii_alphanumeric()));
        match h {
            Some(h) => {
                let c = u8::from_str_radix(h, 16).ok()? as char;
                if unreserved(c) {
                    out.push(c);
                    out.push_str(&p[2..]);
                } else {
                    out.push('%');
                    out.push_str(p);
                }
            }
            None => {
                out.push('%');
                out.push_str(p);
            }
        }
    }
    Some(out)
}

/// `urllib.parse.quote(s, safe)`.
fn quote(s: &str, safe: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'~') || (b < 128 && safe.contains(b as char)) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `requests.utils.requote_uri`: any `%` not followed by two hex digits
/// where two alphanumerics follow (`%zz`) anywhere in the URL switches to
/// the fallback, which encodes every `%`, also inside the host.
pub fn requote_uri(uri: &str) -> String {
    match unquote_unreserved(uri) {
        Some(u) => quote(&u, "!#$%&'()*+,/:;=?@[]~"),
        None => quote(uri, "!#$&'()*+,/:;=?@[]~"),
    }
}

/// `urllib.parse.unquote(s)` (UTF-8, errors="replace").
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let h = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(x), Some(y)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((x * 16 + y) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `requests.Session().get(url)` up to `socket.getaddrinfo(host, port)`.
pub fn destination(url: &str) -> Result<Destination, ReqError> {
    // PreparedRequest.prepare_url
    let url = url.trim_start_matches(py_isspace);
    if url.contains(':') && !py_lower(url).starts_with("http") {
        return Err(ReqError::Schema); // not prepared; no adapter for it
    }
    let u = urllib3::parse_url(url).map_err(ReqError::ParseUrl)?;
    let scheme = u.scheme.clone().ok_or(ReqError::Schema)?;
    let host = u.host.clone().filter(|h| !h.is_empty()).ok_or(ReqError::Host)?;
    if scheme != "http" && scheme != "https" {
        // urllib3 leaves the host raw, requests may IDNA-encode it, but no
        // adapter is mounted for the scheme: InvalidSchema either way.
        return Err(ReqError::Schema);
    }
    if host.starts_with(['*', '.']) {
        return Err(ReqError::Host);
    }
    let mut netloc = u.auth.as_deref().map(|a| format!("{a}@")).unwrap_or_default();
    netloc.push_str(&host);
    if let Some(p) = u.port.filter(|&p| p != 0) {
        netloc.push_str(&format!(":{p}"));
    }
    let path = u.path.as_deref().filter(|p| !p.is_empty()).unwrap_or("/");
    let mut full = format!("{scheme}://{netloc}{path}");
    if let Some(q) = u.query.as_deref().filter(|q| !q.is_empty()) {
        full.push('?');
        full.push_str(q);
    }
    if let Some(f) = u.fragment.as_deref().filter(|f| !f.is_empty()) {
        full.push('#');
        full.push_str(f);
    }
    let prepared = requote_uri(&full);

    // prepare_auth: credentials from the URL become a Basic header (Latin-1).
    let p = python::urlsplit(&prepared).map_err(ReqError::Urlparse)?;
    if let (Some(user), Some(pass)) = p.userinfo() {
        let (user, pass) = (unquote(user), unquote(pass));
        if (!user.is_empty() || !pass.is_empty()) && user.chars().chain(pass.chars()).any(|c| c as u32 > 0xFF) {
            return Err(ReqError::AuthLatin1);
        }
    }

    // HTTPAdapter: the pool comes from urlparse(prepared).
    let port = match p.port().map_err(ReqError::Urlparse)? {
        Some(n) => n,
        None if p.scheme == "https" => 443,
        None => 80,
    };
    let hostname = p.hostname().filter(|h| !h.is_empty()).ok_or(ReqError::Host)?;
    let pool_host = urllib3::normalize_host(Some(&hostname), Some(&p.scheme)).map_err(ReqError::Pool)?.unwrap_or_default();
    let pool_host = match pool_host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(h) => h.to_string(),
        None => pool_host,
    };
    // urlopen(path_url): the target starts with "/", so urllib3 only
    // percent-encodes it (`_encode_target`) and never parses it as a URL.

    // create_connection: brackets stripped, then `host.encode("idna")`.
    let dns = if pool_host.starts_with('[') { pool_host.trim_matches(['[', ']']).to_string() } else { pool_host };
    let labels: Vec<&str> = dns.split('.').collect();
    if !dns.is_empty() && (labels[..labels.len() - 1].iter().any(|l| l.is_empty()) || labels.iter().any(|l| l.len() >= 64)) {
        return Err(ReqError::Label);
    }
    let has_userinfo = p.userinfo().0.is_some();
    Ok(Destination { scheme: p.scheme.clone(), host: dns, port, prepared, has_userinfo })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dest(u: &str) -> Option<(String, u16)> {
        destination(u).ok().map(|d| (d.host, d.port))
    }

    #[test]
    fn plain() {
        assert_eq!(dest("https://Example.COM/x"), Some(("example.com".into(), 443)));
        assert_eq!(dest("http://[::1]:8080/"), Some(("::1".into(), 8080)));
        assert_eq!(dest("  http://a/"), Some(("a".into(), 80)));
    }

    #[test]
    fn port_zero_becomes_the_default() {
        assert_eq!(dest("http://a:0/"), Some(("a".into(), 80)));
    }

    #[test]
    fn requote_fallback_reaches_the_host() {
        assert_eq!(requote_uri("http://a/%zz"), "http://a/%25zz");
        assert_eq!(requote_uri("http://a/%41%2F"), "http://a/A%2F");
    }

    #[test]
    fn rejects() {
        assert!(destination("ftp://a/").is_err());
        assert!(destination("a.com/x").is_err());
        assert!(destination("http://.a/").is_err());
        assert!(destination("http://a..b/").is_err());
        assert!(destination("http://\u{20ac}:\u{20ac}@a/").is_err());
    }
}
