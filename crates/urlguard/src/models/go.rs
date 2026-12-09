//! Go `net/url.Parse` + `(*URL).Hostname()` / `Port()`, Go 1.24.7
//! (`src/net/url/url.go`). Works on bytes like Go does.

use alloc::string::String;
use alloc::vec::Vec;

/// The parts of a Go `*url.URL` this crate needs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct GoUrl {
    /// `u.Scheme` (lowercased).
    pub scheme: String,
    /// `u.Host` after unescaping (may be any bytes).
    pub host: Vec<u8>,
    /// `u.User != nil`.
    pub has_user: bool,
    /// `u.Opaque != ""`.
    pub opaque: bool,
}

/// Why `url.Parse` returns an error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GoError {
    /// `net/url: invalid control character in URL`
    ControlCharacter,
    /// `missing protocol scheme`
    MissingScheme,
    /// `first path segment in URL cannot contain colon`
    ColonInFirstSegment,
    /// `invalid URL escape` (bad `%`, or `%` < 0x80 in host)
    Escape,
    /// `invalid character in host name`
    InvalidHostChar,
    /// `missing ']' in host`
    MissingBracket,
    /// `invalid port after host`
    InvalidPort,
    /// `net/url: invalid userinfo`
    InvalidUserinfo,
}

impl core::fmt::Display for GoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            GoError::ControlCharacter => "net/url: invalid control character in URL",
            GoError::MissingScheme => "missing protocol scheme",
            GoError::ColonInFirstSegment => "first path segment in URL cannot contain colon",
            GoError::Escape => "invalid URL escape",
            GoError::InvalidHostChar => "invalid character in host name",
            GoError::MissingBracket => "missing ']' in host",
            GoError::InvalidPort => "invalid port after host",
            GoError::InvalidUserinfo => "net/url: invalid userinfo",
        })
    }
}

impl GoUrl {
    /// `u.Hostname()`.
    pub fn hostname(&self) -> &[u8] {
        split_host_port(&self.host).0
    }
    /// `u.Port()`.
    pub fn port(&self) -> &[u8] {
        split_host_port(&self.host).1
    }
}

fn split_host_port(hp: &[u8]) -> (&[u8], &[u8]) {
    let mut host = hp;
    let mut port: &[u8] = b"";
    if let Some(c) = hp.iter().rposition(|&b| b == b':') {
        if valid_optional_port(&hp[c..]) {
            host = &hp[..c];
            port = &hp[c + 1..];
        }
    }
    if host.len() >= 2 && host[0] == b'[' && host[host.len() - 1] == b']' {
        host = &host[1..host.len() - 1];
    }
    (host, port)
}

fn valid_optional_port(p: &[u8]) -> bool {
    p.is_empty() || (p[0] == b':' && p[1..].iter().all(u8::is_ascii_digit))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Path,
    Host,
    Zone,
    UserPassword,
    Fragment,
}

fn should_escape_host(c: u8) -> bool {
    !(c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' | b':' | b'[' | b']' | b'<' | b'>' | b'"'
                | b'-' | b'_' | b'.' | b'~'
        ))
}

fn unhex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 0,
    }
}

fn unescape(s: &[u8], mode: Mode) -> Result<Vec<u8>, GoError> {
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'%' => {
                if i + 2 >= s.len() || !s[i + 1].is_ascii_hexdigit() || !s[i + 2].is_ascii_hexdigit() {
                    return Err(GoError::Escape);
                }
                if mode == Mode::Host && unhex(s[i + 1]) < 8 && &s[i..i + 3] != b"%25" {
                    return Err(GoError::Escape);
                }
                if mode == Mode::Zone {
                    let v = unhex(s[i + 1]) << 4 | unhex(s[i + 2]);
                    if &s[i..i + 3] != b"%25" && v != b' ' && should_escape_host(v) {
                        return Err(GoError::Escape);
                    }
                }
                i += 3;
            }
            c => {
                if (mode == Mode::Host || mode == Mode::Zone) && c < 0x80 && should_escape_host(c) {
                    return Err(GoError::InvalidHostChar);
                }
                i += 1;
            }
        }
    }
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            out.push(unhex(s[i + 1]) << 4 | unhex(s[i + 2]));
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn get_scheme(raw: &[u8]) -> Result<(&[u8], &[u8]), GoError> {
    for (i, &c) in raw.iter().enumerate() {
        if c.is_ascii_alphabetic() {
            continue;
        }
        if c.is_ascii_digit() || c == b'+' || c == b'-' || c == b'.' {
            if i == 0 {
                return Ok((b"", raw));
            }
            continue;
        }
        if c == b':' {
            if i == 0 {
                return Err(GoError::MissingScheme);
            }
            return Ok((&raw[..i], &raw[i + 1..]));
        }
        return Ok((b"", raw));
    }
    Ok((b"", raw))
}

fn find(s: &[u8], needle: &[u8]) -> Option<usize> {
    s.windows(needle.len()).position(|w| w == needle)
}

fn parse_host(host: &[u8]) -> Result<Vec<u8>, GoError> {
    if host.first() == Some(&b'[') {
        let i = host.iter().rposition(|&b| b == b']').ok_or(GoError::MissingBracket)?;
        if !valid_optional_port(&host[i + 1..]) {
            return Err(GoError::InvalidPort);
        }
        if let Some(zone) = find(&host[..i], b"%25") {
            let mut h = unescape(&host[..zone], Mode::Host)?;
            h.extend(unescape(&host[zone..i], Mode::Zone)?);
            h.extend(unescape(&host[i..], Mode::Host)?);
            return Ok(h);
        }
    } else if let Some(i) = host.iter().rposition(|&b| b == b':') {
        if !valid_optional_port(&host[i..]) {
            return Err(GoError::InvalidPort);
        }
    }
    unescape(host, Mode::Host)
}

fn valid_userinfo(s: &[u8]) -> bool {
    // Go ranges over runes; any non-ASCII rune is invalid, so bytes suffice.
    s.iter().all(|&c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                b'-' | b'.' | b'_' | b':' | b'~' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'='
                    | b'%' | b'@'
            )
    })
}

fn parse_authority(auth: &[u8]) -> Result<(bool, Vec<u8>), GoError> {
    let at = auth.iter().rposition(|&b| b == b'@');
    let host = parse_host(match at {
        Some(i) => &auth[i + 1..],
        None => auth,
    })?;
    let Some(i) = at else { return Ok((false, host)) };
    let userinfo = &auth[..i];
    if !valid_userinfo(userinfo) {
        return Err(GoError::InvalidUserinfo);
    }
    match userinfo.iter().position(|&b| b == b':') {
        None => {
            unescape(userinfo, Mode::UserPassword)?;
        }
        Some(c) => {
            unescape(&userinfo[..c], Mode::UserPassword)?;
            unescape(&userinfo[c + 1..], Mode::UserPassword)?;
        }
    }
    Ok((true, host))
}

/// `url.Parse(raw)`.
pub fn parse(raw: &str) -> Result<GoUrl, GoError> {
    let raw = raw.as_bytes();
    let (u, frag) = match raw.iter().position(|&b| b == b'#') {
        Some(i) => (&raw[..i], &raw[i + 1..]),
        None => (raw, &b""[..]),
    };
    let url = parse_inner(u)?;
    if !frag.is_empty() {
        unescape(frag, Mode::Fragment)?;
    }
    Ok(url)
}

fn parse_inner(raw: &[u8]) -> Result<GoUrl, GoError> {
    if raw.iter().any(|&b| b < b' ' || b == 0x7f) {
        return Err(GoError::ControlCharacter);
    }
    let mut url = GoUrl { scheme: String::new(), host: Vec::new(), has_user: false, opaque: false };
    if raw == b"*" {
        return Ok(url);
    }
    let (scheme, mut rest) = get_scheme(raw)?;
    url.scheme = String::from_utf8_lossy(scheme).to_ascii_lowercase();
    if rest.last() == Some(&b'?') && rest.iter().filter(|&&b| b == b'?').count() == 1 {
        rest = &rest[..rest.len() - 1];
    } else if let Some(q) = rest.iter().position(|&b| b == b'?') {
        rest = &rest[..q];
    }
    if rest.first() != Some(&b'/') {
        if !url.scheme.is_empty() {
            url.opaque = !rest.is_empty();
            return Ok(url);
        }
        let seg_end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
        if rest[..seg_end].contains(&b':') {
            return Err(GoError::ColonInFirstSegment);
        }
    }
    if (!url.scheme.is_empty() || !rest.starts_with(b"///")) && rest.starts_with(b"//") {
        let mut authority = &rest[2..];
        rest = b"";
        if let Some(i) = authority.iter().position(|&b| b == b'/') {
            rest = &authority[i..];
            authority = &authority[..i];
        }
        let (has_user, host) = parse_authority(authority)?;
        url.has_user = has_user;
        url.host = host;
    }
    unescape(rest, Mode::Path)?;
    Ok(url)
}
