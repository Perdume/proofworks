//! The part of the WHATWG URL parser that a `data:` URL goes through.
//!
//! `data` is a non-special scheme, so an absolute `data:` URL never touches
//! the special-scheme machinery (IDNA, IPv4 hosts, backslashes, default ports,
//! base URLs). What is left is implemented here exactly as the URL Standard
//! writes it: input trimming, scheme, authority (userinfo, opaque host or
//! IPv6, port), path with dot segments, opaque path, query and fragment, and
//! the URL serializer.
//!
//! The parser accepts any absolute URL with a non-special scheme, so it can be
//! checked against every such case of WPT `urltestdata.json`.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// Why the URL parser returned failure, or why this module does not apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// The input does not start with `scheme:`, so it would need a base URL.
    NoScheme,
    /// The scheme is special (`http`, `https`, `ws`, `wss`, `ftp`, `file`).
    SpecialScheme,
    /// A credential (`@`) without a host, as in `data://user@/`.
    HostMissing,
    /// The host contains a forbidden host code point.
    InvalidHost,
    /// `[` without a matching `]`, or an invalid IPv6 address.
    InvalidIpv6,
    /// A port that is not decimal digits or is above 65535.
    InvalidPort,
}

/// A URL's path: opaque (`data:text/plain,x`) or a list of segments (`data:/a/b`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Path {
    Opaque(String),
    Segments(Vec<String>),
}

/// A parsed URL record. Every string is already percent-encoded as the parser
/// left it, so serialization is plain concatenation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub username: String,
    pub password: String,
    /// Serialized host (`[::1]` for IPv6), `None` when there is no authority.
    pub host: Option<String>,
    pub port: Option<u16>,
    pub path: Path,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

const SPECIAL: [&str; 6] = ["ftp", "file", "http", "https", "ws", "wss"];

/// Code point sets of the URL Standard, as predicates on a code point.
fn c0_control_set(c: char) -> bool {
    c <= '\u{1F}' || c > '\u{7E}'
}
fn fragment_set(c: char) -> bool {
    c0_control_set(c) || matches!(c, ' ' | '"' | '<' | '>' | '`')
}
fn query_set(c: char) -> bool {
    c0_control_set(c) || matches!(c, ' ' | '"' | '#' | '<' | '>')
}
fn path_set(c: char) -> bool {
    query_set(c) || matches!(c, '?' | '^' | '`' | '{' | '}')
}
fn userinfo_set(c: char) -> bool {
    path_set(c) || matches!(c, '/' | ':' | ';' | '=' | '@' | '['..=']' | '|')
}
fn forbidden_host(c: char) -> bool {
    matches!(c, '\0' | '\t' | '\n' | '\r' | ' ' | '#' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|')
}

/// UTF-8 percent-encode `c` with `set` and append it to `out`.
fn encode_into(out: &mut String, c: char, set: fn(char) -> bool) {
    if set(c) {
        let mut buf = [0u8; 4];
        for b in c.encode_utf8(&mut buf).bytes() {
            let _ = write!(out, "%{b:02X}");
        }
    } else {
        out.push(c);
    }
}

fn is_single_dot(s: &str) -> bool {
    s == "." || s.eq_ignore_ascii_case("%2e")
}
fn is_double_dot(s: &str) -> bool {
    matches!(s.len(), 2 | 4 | 6) && matches!(s.to_ascii_lowercase().as_str(), ".." | ".%2e" | "%2e." | "%2e%2e")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    PathOrAuthority,
    Authority,
    Host,
    Port,
    PathStart,
    Path,
    OpaquePath,
    Query,
    Fragment,
}

/// The URL parser, without a base URL, for an input whose scheme is not special.
pub fn parse(input: &str) -> Result<Url, UrlError> {
    // Strip leading and trailing C0 control or space, then remove every ASCII
    // tab or newline.
    let trimmed = input.trim_matches(|c: char| c <= '\u{20}');
    let cps: Vec<char> = trimmed.chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let len = cps.len();

    // Scheme start state and scheme state.
    if len == 0 || !cps[0].is_ascii_alphabetic() {
        return Err(UrlError::NoScheme);
    }
    let mut scheme = String::new();
    let mut i = 0;
    while i < len && (cps[i].is_ascii_alphanumeric() || matches!(cps[i], '+' | '-' | '.')) {
        scheme.push(cps[i].to_ascii_lowercase());
        i += 1;
    }
    if i == len || cps[i] != ':' {
        return Err(UrlError::NoScheme);
    }
    if SPECIAL.contains(&scheme.as_str()) {
        return Err(UrlError::SpecialScheme);
    }

    let mut url =
        Url { scheme, username: String::new(), password: String::new(), host: None, port: None, path: Path::Segments(Vec::new()), query: None, fragment: None };
    // Pointer at the code point after ':'.
    let mut p: isize = i as isize + 1;
    let mut state = if cps.get(p as usize) == Some(&'/') {
        p += 1;
        State::PathOrAuthority
    } else {
        url.path = Path::Opaque(String::new());
        State::OpaquePath
    };

    let mut buffer: Vec<char> = Vec::new();
    let mut at_sign_seen = false;
    let mut inside_brackets = false;
    let mut password_token_seen = false;
    let mut segments: Vec<String> = Vec::new();
    let mut seg = String::new();
    let mut opaque = String::new();
    let mut query = String::new();
    let mut fragment = String::new();

    loop {
        let c: Option<char> = if (p as usize) < len { Some(cps[p as usize]) } else { None };
        match state {
            State::PathOrAuthority => {
                if c == Some('/') {
                    state = State::Authority;
                } else {
                    state = State::Path;
                    p -= 1;
                }
            }
            State::Authority => match c {
                Some('@') => {
                    if at_sign_seen {
                        let mut b = alloc::vec!['%', '4', '0'];
                        b.extend_from_slice(&buffer);
                        buffer = b;
                    }
                    at_sign_seen = true;
                    for &cp in &buffer {
                        if cp == ':' && !password_token_seen {
                            password_token_seen = true;
                            continue;
                        }
                        if password_token_seen {
                            encode_into(&mut url.password, cp, userinfo_set);
                        } else {
                            encode_into(&mut url.username, cp, userinfo_set);
                        }
                    }
                    buffer.clear();
                }
                None | Some('/' | '?' | '#') => {
                    if at_sign_seen && buffer.is_empty() {
                        return Err(UrlError::HostMissing);
                    }
                    p -= buffer.len() as isize + 1;
                    buffer.clear();
                    state = State::Host;
                }
                Some(ch) => buffer.push(ch),
            },
            State::Host => match c {
                Some(':') if !inside_brackets => {
                    if buffer.is_empty() {
                        return Err(UrlError::HostMissing);
                    }
                    url.host = Some(parse_host(&buffer)?);
                    buffer.clear();
                    state = State::Port;
                }
                None | Some('/' | '?' | '#') => {
                    p -= 1;
                    url.host = Some(parse_host(&buffer)?);
                    buffer.clear();
                    state = State::PathStart;
                }
                Some(ch) => {
                    if ch == '[' {
                        inside_brackets = true;
                    } else if ch == ']' {
                        inside_brackets = false;
                    }
                    buffer.push(ch);
                }
            },
            State::Port => match c {
                Some(d) if d.is_ascii_digit() => buffer.push(d),
                None | Some('/' | '?' | '#') => {
                    if !buffer.is_empty() {
                        let mut v: u32 = 0;
                        for &d in &buffer {
                            v = v * 10 + (d as u32 - '0' as u32);
                            if v > 65535 {
                                return Err(UrlError::InvalidPort);
                            }
                        }
                        url.port = Some(v as u16);
                        buffer.clear();
                    }
                    state = State::PathStart;
                    p -= 1;
                }
                Some(_) => return Err(UrlError::InvalidPort),
            },
            State::PathStart => match c {
                Some('?') => {
                    url.query = Some(String::new());
                    state = State::Query;
                }
                Some('#') => {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                }
                Some(ch) => {
                    state = State::Path;
                    if ch != '/' {
                        p -= 1;
                    }
                }
                None => {}
            },
            State::Path => match c {
                None | Some('/' | '?' | '#') => {
                    if is_double_dot(&seg) {
                        segments.pop();
                        if c != Some('/') {
                            segments.push(String::new());
                        }
                    } else if is_single_dot(&seg) {
                        if c != Some('/') {
                            segments.push(String::new());
                        }
                    } else {
                        segments.push(core::mem::take(&mut seg));
                    }
                    seg.clear();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    } else if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    }
                }
                Some(ch) => encode_into(&mut seg, ch, path_set),
            },
            State::OpaquePath => match c {
                Some('?') => {
                    url.query = Some(String::new());
                    state = State::Query;
                }
                Some('#') => {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                }
                Some(' ') => {
                    if matches!(cps.get(p as usize + 1), Some('?' | '#')) {
                        opaque.push_str("%20");
                    } else {
                        opaque.push(' ');
                    }
                }
                Some(ch) => encode_into(&mut opaque, ch, c0_control_set),
                None => {}
            },
            State::Query => match c {
                Some('#') => {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                }
                Some(ch) => encode_into(&mut query, ch, query_set),
                None => {}
            },
            State::Fragment => {
                if let Some(ch) = c {
                    encode_into(&mut fragment, ch, fragment_set);
                }
            }
        }
        if p as usize >= len {
            break;
        }
        p += 1;
    }

    url.path = match url.path {
        Path::Opaque(_) => Path::Opaque(opaque),
        Path::Segments(_) => Path::Segments(segments),
    };
    if url.query.is_some() {
        url.query = Some(query);
    }
    if url.fragment.is_some() {
        url.fragment = Some(fragment);
    }
    Ok(url)
}

/// The host parser with `isOpaque` true: IPv6 in brackets, otherwise an opaque host.
fn parse_host(input: &[char]) -> Result<String, UrlError> {
    if input.first() == Some(&'[') {
        if input.last() != Some(&']') || input.len() < 2 {
            return Err(UrlError::InvalidIpv6);
        }
        let addr = parse_ipv6(&input[1..input.len() - 1]).ok_or(UrlError::InvalidIpv6)?;
        let mut s = String::from("[");
        serialize_ipv6(&addr, &mut s);
        s.push(']');
        return Ok(s);
    }
    if input.iter().any(|&c| forbidden_host(c)) {
        return Err(UrlError::InvalidHost);
    }
    let mut s = String::new();
    for &c in input {
        encode_into(&mut s, c, c0_control_set);
    }
    Ok(s)
}

/// The IPv6 parser of the URL Standard.
pub fn parse_ipv6(input: &[char]) -> Option<[u16; 8]> {
    let mut address = [0u16; 8];
    let mut piece_index = 0usize;
    let mut compress: Option<usize> = None;
    let mut p = 0usize;
    let at = |i: usize| input.get(i).copied();

    if at(p) == Some(':') {
        if at(p + 1) != Some(':') {
            return None;
        }
        p += 2;
        piece_index += 1;
        compress = Some(piece_index);
    }
    while at(p).is_some() {
        if piece_index == 8 {
            return None;
        }
        if at(p) == Some(':') {
            if compress.is_some() {
                return None;
            }
            p += 1;
            piece_index += 1;
            compress = Some(piece_index);
            continue;
        }
        let mut value: u32 = 0;
        let mut length = 0;
        while length < 4 {
            match at(p).and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    value = value * 16 + d;
                    p += 1;
                    length += 1;
                }
                None => break,
            }
        }
        if at(p) == Some('.') {
            if length == 0 {
                return None;
            }
            p -= length;
            if piece_index > 6 {
                return None;
            }
            let mut numbers_seen = 0;
            while at(p).is_some() {
                let mut ipv4_piece: Option<u32> = None;
                if numbers_seen > 0 {
                    if at(p) == Some('.') && numbers_seen < 4 {
                        p += 1;
                    } else {
                        return None;
                    }
                }
                if !at(p).is_some_and(|c| c.is_ascii_digit()) {
                    return None;
                }
                while let Some(d) = at(p).and_then(|c| if c.is_ascii_digit() { c.to_digit(10) } else { None }) {
                    ipv4_piece = match ipv4_piece {
                        None => Some(d),
                        Some(0) => return None,
                        Some(v) => Some(v * 10 + d),
                    };
                    if ipv4_piece > Some(255) {
                        return None;
                    }
                    p += 1;
                }
                address[piece_index] = (address[piece_index] as u32 * 0x100 + ipv4_piece.unwrap_or(0)) as u16;
                numbers_seen += 1;
                if numbers_seen == 2 || numbers_seen == 4 {
                    piece_index += 1;
                }
            }
            if numbers_seen != 4 {
                return None;
            }
            break;
        } else if at(p) == Some(':') {
            p += 1;
            at(p)?;
        } else if at(p).is_some() {
            return None;
        }
        address[piece_index] = value as u16;
        piece_index += 1;
    }
    if let Some(compress) = compress {
        let mut swaps = piece_index - compress;
        piece_index = 7;
        while piece_index != 0 && swaps > 0 {
            address.swap(piece_index, compress + swaps - 1);
            piece_index -= 1;
            swaps -= 1;
        }
    } else if piece_index != 8 {
        return None;
    }
    Some(address)
}

/// The IPv6 serializer of the URL Standard (without brackets).
pub fn serialize_ipv6(address: &[u16; 8], out: &mut String) {
    // First longest run of two or more zero pieces.
    let mut compress: Option<usize> = None;
    let mut best = 1;
    let mut i = 0;
    while i < 8 {
        if address[i] == 0 {
            let start = i;
            while i < 8 && address[i] == 0 {
                i += 1;
            }
            if i - start > best {
                best = i - start;
                compress = Some(start);
            }
        } else {
            i += 1;
        }
    }
    let mut ignore0 = false;
    for (idx, &piece) in address.iter().enumerate() {
        if ignore0 && piece == 0 {
            continue;
        }
        ignore0 = false;
        if compress == Some(idx) {
            out.push_str(if idx == 0 { "::" } else { ":" });
            ignore0 = true;
            continue;
        }
        let _ = write!(out, "{piece:x}");
        if idx != 7 {
            out.push(':');
        }
    }
}

impl Url {
    /// The URL serializer. With `exclude_fragment` the fragment is left out,
    /// which is how the data: URL processor reads a URL.
    pub fn serialize(&self, exclude_fragment: bool) -> String {
        let mut out = String::with_capacity(self.scheme.len() + 16);
        out.push_str(&self.scheme);
        out.push(':');
        if let Some(host) = &self.host {
            out.push_str("//");
            if !self.username.is_empty() || !self.password.is_empty() {
                out.push_str(&self.username);
                if !self.password.is_empty() {
                    out.push(':');
                    out.push_str(&self.password);
                }
                out.push('@');
            }
            out.push_str(host);
            if let Some(port) = self.port {
                let _ = write!(out, ":{port}");
            }
        }
        if let Path::Segments(segs) = &self.path {
            if self.host.is_none() && segs.len() > 1 && segs[0].is_empty() {
                out.push_str("/.");
            }
        }
        out.push_str(&self.pathname());
        if let Some(q) = &self.query {
            out.push('?');
            out.push_str(q);
        }
        if !exclude_fragment {
            if let Some(f) = &self.fragment {
                out.push('#');
                out.push_str(f);
            }
        }
        out
    }

    /// The `pathname` getter: the URL path serializer.
    pub fn pathname(&self) -> String {
        match &self.path {
            Path::Opaque(s) => s.clone(),
            Path::Segments(segs) => {
                let mut out = String::new();
                for s in segs {
                    out.push('/');
                    out.push_str(s);
                }
                out
            }
        }
    }
}
