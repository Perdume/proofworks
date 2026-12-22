//! Go 1.24 `net/url`: `url.Parse(base)`, `url.Parse(ref)`,
//! `base.ResolveReference(ref).String()` (`src/net/url/url.go` of go1.24.13),
//! the way Go HTTP clients follow a redirect and Go programs resolve links.
//!
//! `ResolveReference` is RFC 3986 §5.2 on the *escaped* path, but around it
//! `net/url` decodes and re-encodes: the path is unescaped and escaped again
//! (a space becomes `%20`, `%41` becomes `A`, non-ASCII is percent-encoded),
//! the scheme is lower-cased, an empty reference keeps the base's fragment,
//! a scheme followed by a rootless path (`mailto:x`) is an opaque URL, and
//! `Parse` rejects control characters, a bad `%` escape, a colon in the first
//! segment of a relative path, an invalid host character or port, brackets
//! around anything but an IPv6 address, and userinfo outside its character
//! set. [`resolve_reference`] reproduces all of it on bytes, as Go strings are
//! bytes.
//!
//! The bracket check came with a patch release: go1.24.7 still read
//! `//[v1.x]/` and `//[1.2.3.4]/` as hosts. From then on the 1.24 line also
//! drops what stands before the bracket (`http://a[::1]/` has the host
//! `[::1]`), which newer Go lines refuse.

use alloc::string::String;
use alloc::vec::Vec;

/// Why `url.Parse` returns an error.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GoErrorKind {
    /// `net/url: invalid control character in URL` (a byte below 0x20 or
    /// 0x7F before the `#`).
    ControlCharacter,
    /// `missing protocol scheme` (the text starts with `:`).
    MissingScheme,
    /// `first path segment in URL cannot contain colon`
    ColonInFirstSegment,
    /// `invalid URL escape "%.."`
    Escape,
    /// `invalid character "." in host name`
    InvalidHostChar,
    /// `missing ']' in host`
    MissingBracket,
    /// `invalid host: ParseAddr("..."): ...` (brackets around something that
    /// is no IP address, an IPvFuture such as `[v1.x]` included).
    InvalidHost,
    /// `invalid IP-literal` (an IPv4 address in brackets).
    InvalidIpLiteral,
    /// `invalid port ":.." after host`
    InvalidPort,
    /// `net/url: invalid userinfo`
    InvalidUserinfo,
}

impl GoErrorKind {
    /// A short stable name, e.g. `invalid_escape`.
    pub fn name(self) -> &'static str {
        match self {
            GoErrorKind::ControlCharacter => "control_character",
            GoErrorKind::MissingScheme => "missing_scheme",
            GoErrorKind::ColonInFirstSegment => "colon_in_first_segment",
            GoErrorKind::Escape => "invalid_escape",
            GoErrorKind::InvalidHostChar => "invalid_host_character",
            GoErrorKind::MissingBracket => "missing_bracket",
            GoErrorKind::InvalidHost => "invalid_host",
            GoErrorKind::InvalidIpLiteral => "invalid_ip_literal",
            GoErrorKind::InvalidPort => "invalid_port",
            GoErrorKind::InvalidUserinfo => "invalid_userinfo",
        }
    }

    /// Go's error text (without the quoted offending part).
    pub fn message(self) -> &'static str {
        match self {
            GoErrorKind::ControlCharacter => "net/url: invalid control character in URL",
            GoErrorKind::MissingScheme => "missing protocol scheme",
            GoErrorKind::ColonInFirstSegment => "first path segment in URL cannot contain colon",
            GoErrorKind::Escape => "invalid URL escape",
            GoErrorKind::InvalidHostChar => "invalid character in host name",
            GoErrorKind::MissingBracket => "missing ']' in host",
            GoErrorKind::InvalidHost => "invalid host: the brackets do not hold an IPv6 address",
            GoErrorKind::InvalidIpLiteral => "invalid IP-literal",
            GoErrorKind::InvalidPort => "invalid port after host",
            GoErrorKind::InvalidUserinfo => "net/url: invalid userinfo",
        }
    }
}

/// An error from `url.Parse`, and which argument it came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GoError {
    /// True when `url.Parse(base)` failed; false for the reference.
    pub in_base: bool,
    /// What `Parse` objected to.
    pub kind: GoErrorKind,
}

impl core::fmt::Display for GoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let arg = if self.in_base { "base" } else { "reference" };
        write!(f, "url.Parse ({arg}): {}", self.kind.message())
    }
}

/// `url.Userinfo`.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Userinfo {
    /// Decoded user name.
    pub username: Vec<u8>,
    /// Decoded password.
    pub password: Vec<u8>,
    /// Whether a `:` was present.
    pub password_set: bool,
}

/// `url.URL`, field for field (Go strings as bytes).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct GoUrl {
    /// `Scheme` (lower-cased).
    pub scheme: Vec<u8>,
    /// `Opaque`: encoded opaque data (`mailto:x` has `x`).
    pub opaque: Vec<u8>,
    /// `User`
    pub user: Option<Userinfo>,
    /// `Host` (decoded).
    pub host: Vec<u8>,
    /// `Path` (decoded).
    pub path: Vec<u8>,
    /// `RawPath`: the encoded path when it differs from the default encoding.
    pub raw_path: Vec<u8>,
    /// `OmitHost`: `scheme:/path` with no `//`.
    pub omit_host: bool,
    /// `ForceQuery`: a lone trailing `?`.
    pub force_query: bool,
    /// `RawQuery` (encoded, as written).
    pub raw_query: Vec<u8>,
    /// `Fragment` (decoded).
    pub fragment: Vec<u8>,
    /// `RawFragment`: the encoded fragment when it differs from the default.
    pub raw_fragment: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Path,
    Host,
    Zone,
    UserPassword,
    Fragment,
}

fn should_escape(c: u8, mode: Mode) -> bool {
    if c.is_ascii_alphanumeric() {
        return false;
    }
    if matches!(mode, Mode::Host | Mode::Zone)
        && matches!(
            c,
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' | b':' | b'[' | b']' | b'<' | b'>' | b'"'
        )
    {
        return false;
    }
    match c {
        b'-' | b'_' | b'.' | b'~' => return false,
        b'$' | b'&' | b'+' | b',' | b'/' | b':' | b';' | b'=' | b'?' | b'@' => match mode {
            Mode::Path => return c == b'?',
            Mode::UserPassword => return matches!(c, b'@' | b'/' | b'?' | b':'),
            Mode::Fragment => return false,
            Mode::Host | Mode::Zone => {}
        },
        _ => {}
    }
    if mode == Mode::Fragment && matches!(c, b'!' | b'(' | b')' | b'*') {
        return false;
    }
    true
}

fn unhex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 0,
    }
}

fn unescape(s: &[u8], mode: Mode) -> Result<Vec<u8>, GoErrorKind> {
    let mut i = 0;
    let mut n = 0;
    while i < s.len() {
        match s[i] {
            b'%' => {
                n += 1;
                if i + 2 >= s.len() || !s[i + 1].is_ascii_hexdigit() || !s[i + 2].is_ascii_hexdigit() {
                    return Err(GoErrorKind::Escape);
                }
                if mode == Mode::Host && unhex(s[i + 1]) < 8 && &s[i..i + 3] != b"%25" {
                    return Err(GoErrorKind::Escape);
                }
                if mode == Mode::Zone {
                    let v = unhex(s[i + 1]) << 4 | unhex(s[i + 2]);
                    if &s[i..i + 3] != b"%25" && v != b' ' && should_escape(v, Mode::Host) {
                        return Err(GoErrorKind::Escape);
                    }
                }
                i += 3;
            }
            c => {
                if matches!(mode, Mode::Host | Mode::Zone) && c < 0x80 && should_escape(c, mode) {
                    return Err(GoErrorKind::InvalidHostChar);
                }
                i += 1;
            }
        }
    }
    if n == 0 {
        return Ok(s.to_vec());
    }
    let mut t = Vec::with_capacity(s.len() - 2 * n);
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' {
            t.push(unhex(s[i + 1]) << 4 | unhex(s[i + 2]));
            i += 3;
        } else {
            t.push(s[i]);
            i += 1;
        }
    }
    Ok(t)
}

fn escape(s: &[u8], mode: Mode) -> Vec<u8> {
    const UPPERHEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut t = Vec::with_capacity(s.len());
    for &c in s {
        if should_escape(c, mode) {
            t.push(b'%');
            t.push(UPPERHEX[(c >> 4) as usize]);
            t.push(UPPERHEX[(c & 15) as usize]);
        } else {
            t.push(c);
        }
    }
    t
}

fn valid_encoded(s: &[u8], mode: Mode) -> bool {
    s.iter().all(|&c| {
        matches!(
            c,
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' | b':' | b'@' | b'[' | b']' | b'%'
        ) || !should_escape(c, mode)
    })
}

fn find(s: &[u8], c: u8) -> Option<usize> {
    s.iter().position(|&b| b == c)
}

fn rfind(s: &[u8], c: u8) -> Option<usize> {
    s.iter().rposition(|&b| b == c)
}

fn find_sub(s: &[u8], sub: &[u8]) -> Option<usize> {
    s.windows(sub.len()).position(|w| w == sub)
}

fn get_scheme(raw: &[u8]) -> Result<(&[u8], &[u8]), GoErrorKind> {
    for (i, &c) in raw.iter().enumerate() {
        match c {
            b'a'..=b'z' | b'A'..=b'Z' => {}
            b'0'..=b'9' | b'+' | b'-' | b'.' => {
                if i == 0 {
                    return Ok((&[], raw));
                }
            }
            b':' => {
                if i == 0 {
                    return Err(GoErrorKind::MissingScheme);
                }
                return Ok((&raw[..i], &raw[i + 1..]));
            }
            _ => return Ok((&[], raw)),
        }
    }
    Ok((&[], raw))
}

fn valid_optional_port(port: &[u8]) -> bool {
    match port.split_first() {
        None => true,
        Some((b':', digits)) => digits.iter().all(u8::is_ascii_digit),
        Some(_) => false,
    }
}

fn valid_userinfo(s: &[u8]) -> bool {
    // Go ranges over runes: any non-ASCII rune is outside the set.
    s.iter().all(|&c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                b'-' | b'.'
                    | b'_'
                    | b':'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b'%'
                    | b'@'
            )
    })
}

/// `parseIPv4Fields` of `net/netip`: four decimal numbers up to 255 with a dot
/// between them and no leading zero.
fn is_ipv4(s: &[u8]) -> bool {
    let mut fields = 0;
    s.split(|&c| c == b'.').all(|field| {
        fields += 1;
        let value = field.iter().fold(0u32, |v, c| v.saturating_mul(10).saturating_add(u32::from(c.wrapping_sub(b'0'))));
        !field.is_empty() && field.iter().all(u8::is_ascii_digit) && (field.len() == 1 || field[0] != b'0') && value <= 255
    }) && fields == 4
}

/// `parseIPv6` of `net/netip`: eight groups of up to four hex digits, one run
/// of zero groups written `::`, the last two groups as an IPv4 address if so
/// written, and a zone after `%`.
fn is_ipv6(s: &[u8]) -> bool {
    let mut s = match find(s, b'%') {
        Some(i) if i + 1 == s.len() => return false,
        Some(i) => &s[..i],
        None => s,
    };
    let mut groups = 0;
    let mut ellipsis = false;
    if let Some(rest) = s.strip_prefix(b"::") {
        ellipsis = true;
        s = rest;
        if s.is_empty() {
            return true;
        }
    }
    while groups < 8 {
        let digits = s.iter().take_while(|c| c.is_ascii_hexdigit()).count();
        if digits == 0 || digits > 4 {
            return false;
        }
        if s.get(digits) == Some(&b'.') {
            if (!ellipsis && groups != 6) || groups > 6 || !is_ipv4(s) {
                return false;
            }
            groups += 2;
            s = &[];
            break;
        }
        groups += 1;
        s = &s[digits..];
        if s.is_empty() {
            break;
        }
        if s[0] != b':' || s.len() == 1 {
            return false;
        }
        s = &s[1..];
        if s[0] == b':' {
            if ellipsis {
                return false;
            }
            ellipsis = true;
            s = &s[1..];
            if s.is_empty() {
                break;
            }
        }
    }
    // `::` stands for at least one group.
    s.is_empty() && ellipsis == (groups < 8)
}

/// What `netip.ParseAddr` makes of the text between the brackets, and what
/// `parseHost` makes of that.
fn check_bracketed(name: &[u8]) -> Result<(), GoErrorKind> {
    match name.iter().find(|c| matches!(c, b'.' | b':' | b'%')) {
        Some(b'.') if is_ipv4(name) => Err(GoErrorKind::InvalidIpLiteral),
        Some(b':') if is_ipv6(name) => Ok(()),
        _ => Err(GoErrorKind::InvalidHost),
    }
}

fn parse_host(host: &[u8]) -> Result<Vec<u8>, GoErrorKind> {
    if let Some(open) = rfind(host, b'[') {
        let Some(close) = rfind(host, b']') else {
            return Err(GoErrorKind::MissingBracket);
        };
        // A `[` after the last `]` is caught here too: it is no port.
        let port = &host[close + 1..];
        if !valid_optional_port(port) {
            return Err(GoErrorKind::InvalidPort);
        }
        let name = &host[open + 1..close];
        let name = match find_sub(name, b"%25") {
            Some(zone) => {
                let mut out = unescape(&name[..zone], Mode::Host)?;
                out.extend(unescape(&name[zone..], Mode::Zone)?);
                out
            }
            None => unescape(name, Mode::Host)?,
        };
        check_bracketed(&name)?;
        // host[..open] is dropped, as in Go.
        let mut out = alloc::vec![b'['];
        out.extend(name);
        out.push(b']');
        out.extend_from_slice(port);
        return Ok(out);
    }
    if let Some(i) = rfind(host, b':') {
        if !valid_optional_port(&host[i..]) {
            return Err(GoErrorKind::InvalidPort);
        }
    }
    unescape(host, Mode::Host)
}

fn parse_authority(authority: &[u8]) -> Result<(Option<Userinfo>, Vec<u8>), GoErrorKind> {
    let at = rfind(authority, b'@');
    let host = parse_host(match at {
        Some(i) => &authority[i + 1..],
        None => authority,
    })?;
    let Some(i) = at else {
        return Ok((None, host));
    };
    let userinfo = &authority[..i];
    if !valid_userinfo(userinfo) {
        return Err(GoErrorKind::InvalidUserinfo);
    }
    let user = match find(userinfo, b':') {
        None => Userinfo { username: unescape(userinfo, Mode::UserPassword)?, password: Vec::new(), password_set: false },
        Some(c) => Userinfo {
            username: unescape(&userinfo[..c], Mode::UserPassword)?,
            password: unescape(&userinfo[c + 1..], Mode::UserPassword)?,
            password_set: true,
        },
    };
    Ok((Some(user), host))
}

impl GoUrl {
    fn set_path(&mut self, p: &[u8]) -> Result<(), GoErrorKind> {
        let path = unescape(p, Mode::Path)?;
        self.raw_path = if escape(&path, Mode::Path) == p { Vec::new() } else { p.to_vec() };
        self.path = path;
        Ok(())
    }

    fn set_fragment(&mut self, f: &[u8]) -> Result<(), GoErrorKind> {
        let frag = unescape(f, Mode::Fragment)?;
        self.raw_fragment = if escape(&frag, Mode::Fragment) == f { Vec::new() } else { f.to_vec() };
        self.fragment = frag;
        Ok(())
    }

    /// `u.EscapedPath()`.
    pub fn escaped_path(&self) -> Vec<u8> {
        if !self.raw_path.is_empty()
            && valid_encoded(&self.raw_path, Mode::Path)
            && unescape(&self.raw_path, Mode::Path).is_ok_and(|p| p == self.path)
        {
            return self.raw_path.clone();
        }
        if self.path == b"*" {
            return b"*".to_vec();
        }
        escape(&self.path, Mode::Path)
    }

    /// `u.EscapedFragment()`.
    pub fn escaped_fragment(&self) -> Vec<u8> {
        if !self.raw_fragment.is_empty()
            && valid_encoded(&self.raw_fragment, Mode::Fragment)
            && unescape(&self.raw_fragment, Mode::Fragment).is_ok_and(|f| f == self.fragment)
        {
            return self.raw_fragment.clone();
        }
        escape(&self.fragment, Mode::Fragment)
    }

    /// `u.String()`, as bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf: Vec<u8> = Vec::new();
        if !self.scheme.is_empty() {
            buf.extend_from_slice(&self.scheme);
            buf.push(b':');
        }
        if !self.opaque.is_empty() {
            buf.extend_from_slice(&self.opaque);
        } else {
            if (!self.scheme.is_empty() || !self.host.is_empty() || self.user.is_some())
                && !(self.omit_host && self.host.is_empty() && self.user.is_none())
            {
                if !self.host.is_empty() || !self.path.is_empty() || self.user.is_some() {
                    buf.extend_from_slice(b"//");
                }
                if let Some(ui) = &self.user {
                    buf.extend(escape(&ui.username, Mode::UserPassword));
                    if ui.password_set {
                        buf.push(b':');
                        buf.extend(escape(&ui.password, Mode::UserPassword));
                    }
                    buf.push(b'@');
                }
                if !self.host.is_empty() {
                    buf.extend(escape(&self.host, Mode::Host));
                }
            }
            let path = self.escaped_path();
            if path.first().is_some_and(|&c| c != b'/') && !self.host.is_empty() {
                buf.push(b'/');
            }
            if buf.is_empty() {
                let segment = match find(&path, b'/') {
                    Some(i) => &path[..i],
                    None => &path[..],
                };
                if segment.contains(&b':') {
                    buf.extend_from_slice(b"./");
                }
            }
            buf.extend_from_slice(&path);
        }
        if self.force_query || !self.raw_query.is_empty() {
            buf.push(b'?');
            buf.extend_from_slice(&self.raw_query);
        }
        if !self.fragment.is_empty() {
            buf.push(b'#');
            buf.extend(self.escaped_fragment());
        }
        buf
    }

    /// `u.String()`. Every byte Go writes is ASCII or copied from the input,
    /// so the result is UTF-8 whenever the input was.
    pub fn to_string_lossy(&self) -> String {
        match String::from_utf8(self.to_bytes()) {
            Ok(s) => s,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        }
    }

    /// `u.ResolveReference(ref)`.
    pub fn resolve_reference(&self, r: &GoUrl) -> GoUrl {
        let mut url = r.clone();
        if r.scheme.is_empty() {
            url.scheme = self.scheme.clone();
        }
        if !r.scheme.is_empty() || !r.host.is_empty() || r.user.is_some() {
            let p = resolve_path(&r.escaped_path(), b"");
            let _ = url.set_path(&p);
            return url;
        }
        if !r.opaque.is_empty() {
            url.user = None;
            url.host.clear();
            url.path.clear();
            return url;
        }
        if r.path.is_empty() && !r.force_query && r.raw_query.is_empty() {
            url.raw_query = self.raw_query.clone();
            if r.fragment.is_empty() {
                url.fragment = self.fragment.clone();
                url.raw_fragment = self.raw_fragment.clone();
            }
        }
        if r.path.is_empty() && !self.opaque.is_empty() {
            url.opaque = self.opaque.clone();
            url.user = None;
            url.host.clear();
            url.path.clear();
            return url;
        }
        url.host = self.host.clone();
        url.user = self.user.clone();
        let p = resolve_path(&self.escaped_path(), &r.escaped_path());
        let _ = url.set_path(&p);
        url
    }
}

/// `resolvePath(base, ref)`: merge and remove dot segments on escaped paths.
fn resolve_path(base: &[u8], r: &[u8]) -> Vec<u8> {
    let full: Vec<u8> = if r.is_empty() {
        base.to_vec()
    } else if r[0] != b'/' {
        let cut = rfind(base, b'/').map_or(0, |i| i + 1);
        let mut f = base[..cut].to_vec();
        f.extend_from_slice(r);
        f
    } else {
        r.to_vec()
    };
    if full.is_empty() {
        return Vec::new();
    }
    let mut dst: Vec<u8> = alloc::vec![b'/'];
    let mut first = true;
    let mut remaining: &[u8] = &full;
    let mut found = true;
    let mut elem: &[u8] = &[];
    while found {
        match find(remaining, b'/') {
            Some(i) => {
                elem = &remaining[..i];
                remaining = &remaining[i + 1..];
            }
            None => {
                elem = remaining;
                remaining = &[];
                found = false;
            }
        }
        if elem == b"." {
            first = false;
            continue;
        }
        if elem == b".." {
            let rest = dst[1..].to_vec();
            dst.clear();
            dst.push(b'/');
            match rfind(&rest, b'/') {
                None => first = true,
                Some(ix) => dst.extend_from_slice(&rest[..ix]),
            }
        } else {
            if !first {
                dst.push(b'/');
            }
            dst.extend_from_slice(elem);
            first = false;
        }
    }
    if elem == b"." || elem == b".." {
        dst.push(b'/');
    }
    if dst.len() > 1 && dst[1] == b'/' {
        dst.remove(0);
    }
    dst
}

fn parse_inner(raw: &[u8]) -> Result<GoUrl, GoErrorKind> {
    if raw.iter().any(|&b| b < b' ' || b == 0x7F) {
        return Err(GoErrorKind::ControlCharacter);
    }
    let mut url = GoUrl::default();
    if raw == b"*" {
        url.path = b"*".to_vec();
        return Ok(url);
    }
    let (scheme, mut rest) = get_scheme(raw)?;
    url.scheme = scheme.to_ascii_lowercase();
    if rest.last() == Some(&b'?') && rest.iter().filter(|&&c| c == b'?').count() == 1 {
        url.force_query = true;
        rest = &rest[..rest.len() - 1];
    } else if let Some(q) = find(rest, b'?') {
        url.raw_query = rest[q + 1..].to_vec();
        rest = &rest[..q];
    }
    if rest.first() != Some(&b'/') {
        if !url.scheme.is_empty() {
            url.opaque = rest.to_vec();
            return Ok(url);
        }
        let segment = match find(rest, b'/') {
            Some(i) => &rest[..i],
            None => rest,
        };
        if segment.contains(&b':') {
            return Err(GoErrorKind::ColonInFirstSegment);
        }
    }
    if (!url.scheme.is_empty() || !rest.starts_with(b"///")) && rest.starts_with(b"//") {
        let mut authority = &rest[2..];
        rest = &[];
        if let Some(i) = find(authority, b'/') {
            rest = &authority[i..];
            authority = &authority[..i];
        }
        let (user, host) = parse_authority(authority)?;
        url.user = user;
        url.host = host;
    } else if !url.scheme.is_empty() && rest.first() == Some(&b'/') {
        url.omit_host = true;
    }
    url.set_path(rest)?;
    Ok(url)
}

/// `url.Parse(raw)`.
pub fn parse(raw: &str) -> Result<GoUrl, GoErrorKind> {
    let raw = raw.as_bytes();
    let (u, frag) = match find(raw, b'#') {
        Some(i) => (&raw[..i], &raw[i + 1..]),
        None => (raw, &[][..]),
    };
    let mut url = parse_inner(u)?;
    if !frag.is_empty() {
        url.set_fragment(frag)?;
    }
    Ok(url)
}

/// `url.Parse(base)`, `url.Parse(reference)`, then
/// `base.ResolveReference(ref).String()`, as Go 1.24 computes it.
///
/// ```
/// use uriref::go::resolve_reference;
/// let base = "http://a/b/c/d;p?q";
/// assert_eq!(resolve_reference(base, "../g").unwrap(), "http://a/b/g");
/// assert_eq!(resolve_reference(base, "http:g").unwrap(), "http:g");       // strict
/// assert_eq!(resolve_reference(base, "g h").unwrap(), "http://a/b/c/g%20h");
/// assert_eq!(resolve_reference("http://a/b#f", "").unwrap(), "http://a/b#f");
/// assert!(resolve_reference(base, "%zz").is_err());
/// ```
pub fn resolve_reference(base: &str, reference: &str) -> Result<String, GoError> {
    let b = parse(base).map_err(|kind| GoError { in_base: true, kind })?;
    let r = parse(reference).map_err(|kind| GoError { in_base: false, kind })?;
    Ok(b.resolve_reference(&r).to_string_lossy())
}
