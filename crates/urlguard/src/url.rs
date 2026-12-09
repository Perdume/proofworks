//! The basic URL parser and URL serializer (WHATWG URL Standard, section 4).
//!
//! The state machine follows the standard step by step (no state override:
//! this crate parses, it does not implement the setters).

use crate::host::{self, Host, HostError};
use crate::percent::{self, EncodeSet};
use alloc::borrow::ToOwned;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// A parsed URL record.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Url {
    scheme: String,
    username: String,
    password: String,
    host: Option<Host>,
    port: Option<u16>,
    path: UrlPath,
    query: Option<String>,
    fragment: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum UrlPath {
    Opaque(String),
    List(Vec<String>),
}

/// Why parsing failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParseError {
    /// No scheme and no usable base URL.
    MissingScheme,
    /// A special URL with an empty host, or credentials without a host.
    HostMissing,
    /// Port is not a number or is above 65535.
    InvalidPort,
    /// The base URL failed to parse.
    InvalidBase,
    /// Host parsing failed.
    Host(HostError),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::MissingScheme => f.write_str("missing scheme (relative URL without a base)"),
            ParseError::HostMissing => f.write_str("missing host"),
            ParseError::InvalidPort => f.write_str("invalid port"),
            ParseError::InvalidBase => f.write_str("invalid base URL"),
            ParseError::Host(e) => write!(f, "invalid host: {e}"),
        }
    }
}

impl From<HostError> for ParseError {
    fn from(e: HostError) -> Self {
        ParseError::Host(e)
    }
}

/// Default port of a special scheme.
pub fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    }
}

/// Is `scheme` a special scheme?
pub fn is_special_scheme(scheme: &str) -> bool {
    matches!(scheme, "ftp" | "file" | "http" | "https" | "ws" | "wss")
}

fn is_windows_drive_letter(s: &[char]) -> bool {
    s.len() == 2 && s[0].is_ascii_alphabetic() && (s[1] == ':' || s[1] == '|')
}

fn is_normalized_windows_drive_letter(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn starts_with_windows_drive_letter(s: &[char]) -> bool {
    s.len() >= 2 && is_windows_drive_letter(&s[..2]) && (s.len() == 2 || matches!(s[2], '/' | '\\' | '?' | '#'))
}

fn is_single_dot(s: &str) -> bool {
    s == "." || s.eq_ignore_ascii_case("%2e")
}

fn is_double_dot(s: &str) -> bool {
    s == ".." || [".%2e", "%2e.", "%2e%2e"].iter().any(|p| s.eq_ignore_ascii_case(p))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    SchemeStart,
    Scheme,
    NoScheme,
    SpecialRelativeOrAuthority,
    PathOrAuthority,
    Relative,
    RelativeSlash,
    SpecialAuthoritySlashes,
    SpecialAuthorityIgnoreSlashes,
    Authority,
    Host,
    Port,
    File,
    FileSlash,
    FileHost,
    PathStart,
    Path,
    OpaquePath,
    Query,
    Fragment,
}

impl Url {
    /// Parse an absolute URL.
    pub fn parse(input: &str) -> Result<Url, ParseError> {
        basic_parse(input, None)
    }

    /// Parse `input` against `base` (the `new URL(input, base)` form).
    pub fn parse_with_base(input: &str, base: &str) -> Result<Url, ParseError> {
        let base = basic_parse(base, None).map_err(|_| ParseError::InvalidBase)?;
        basic_parse(input, Some(&base))
    }

    /// Parse `input` against an already parsed base.
    pub fn join(&self, input: &str) -> Result<Url, ParseError> {
        basic_parse(input, Some(self))
    }

    fn is_special(&self) -> bool {
        is_special_scheme(&self.scheme)
    }

    fn shorten_path(&mut self) {
        let is_file = self.scheme == "file";
        if let UrlPath::List(p) = &mut self.path {
            if is_file && p.len() == 1 && is_normalized_windows_drive_letter(&p[0]) {
                return;
            }
            p.pop();
        }
    }

    fn path_list(&mut self) -> &mut Vec<String> {
        if let UrlPath::Opaque(_) = self.path {
            self.path = UrlPath::List(Vec::new());
        }
        match &mut self.path {
            UrlPath::List(p) => p,
            UrlPath::Opaque(_) => unreachable!(),
        }
    }

    /// The scheme, lowercase, without `:`.
    pub fn scheme(&self) -> &str {
        &self.scheme
    }
    /// The host record, if any.
    pub fn host(&self) -> Option<&Host> {
        self.host.as_ref()
    }
    /// The port, `None` if absent or the scheme's default.
    pub fn port(&self) -> Option<u16> {
        self.port
    }
    /// The port, or the scheme's default port.
    pub fn port_or_default(&self) -> Option<u16> {
        self.port.or_else(|| default_port(&self.scheme))
    }
    /// Does the URL have an opaque path (`mailto:x`, `data:...`)?
    pub fn has_opaque_path(&self) -> bool {
        matches!(self.path, UrlPath::Opaque(_))
    }
    /// The `href` getter: the URL serializer.
    pub fn href(&self) -> String {
        self.serialize(false)
    }
    /// The URL serializer, optionally without the fragment.
    pub fn serialize(&self, exclude_fragment: bool) -> String {
        let mut out = String::new();
        out.push_str(&self.scheme);
        out.push(':');
        if let Some(h) = &self.host {
            out.push_str("//");
            if !self.username.is_empty() || !self.password.is_empty() {
                out.push_str(&self.username);
                if !self.password.is_empty() {
                    out.push(':');
                    out.push_str(&self.password);
                }
                out.push('@');
            }
            let _ = write!(out, "{h}");
            if let Some(p) = self.port {
                let _ = write!(out, ":{p}");
            }
        }
        if let UrlPath::List(p) = &self.path {
            if self.host.is_none() && p.len() > 1 && p[0].is_empty() {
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
    /// The `protocol` getter (`"https:"`).
    pub fn protocol(&self) -> String {
        let mut s = self.scheme.clone();
        s.push(':');
        s
    }
    /// The `username` getter.
    pub fn username(&self) -> &str {
        &self.username
    }
    /// The `password` getter.
    pub fn password(&self) -> &str {
        &self.password
    }
    /// The `host` getter (`hostname[:port]`).
    pub fn host_str(&self) -> String {
        match &self.host {
            None => String::new(),
            Some(h) => match self.port {
                Some(p) => alloc::format!("{h}:{p}"),
                None => h.to_string(),
            },
        }
    }
    /// The `hostname` getter.
    pub fn hostname(&self) -> String {
        self.host.as_ref().map(|h| h.to_string()).unwrap_or_default()
    }
    /// The `port` getter (`""` when absent).
    pub fn port_str(&self) -> String {
        self.port.map(|p| p.to_string()).unwrap_or_default()
    }
    /// The `pathname` getter (URL path serializer).
    pub fn pathname(&self) -> String {
        match &self.path {
            UrlPath::Opaque(s) => s.clone(),
            UrlPath::List(p) => {
                let mut out = String::new();
                for seg in p {
                    out.push('/');
                    out.push_str(seg);
                }
                out
            }
        }
    }
    /// The `search` getter.
    pub fn search(&self) -> String {
        match &self.query {
            Some(q) if !q.is_empty() => alloc::format!("?{q}"),
            _ => String::new(),
        }
    }
    /// The `hash` getter.
    pub fn hash(&self) -> String {
        match &self.fragment {
            Some(f) if !f.is_empty() => alloc::format!("#{f}"),
            _ => String::new(),
        }
    }
    /// The query, without `?` (`None` when absent).
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }
    /// The fragment, without `#` (`None` when absent).
    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }
    /// The `origin` getter, serialized (`"null"` for opaque origins).
    pub fn origin(&self) -> String {
        match self.scheme.as_str() {
            "blob" => {
                if let UrlPath::Opaque(p) = &self.path {
                    if let Ok(inner) = Url::parse(p) {
                        if inner.scheme == "http" || inner.scheme == "https" {
                            return inner.origin();
                        }
                    }
                }
                "null".to_owned()
            }
            "ftp" | "http" | "https" | "ws" | "wss" => {
                let mut s = alloc::format!("{}://{}", self.scheme, self.host.as_ref().map(|h| h.to_string()).unwrap_or_default());
                if let Some(p) = self.port {
                    let _ = write!(s, ":{p}");
                }
                s
            }
            _ => "null".to_owned(),
        }
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.href())
    }
}

fn basic_parse(input: &str, base: Option<&Url>) -> Result<Url, ParseError> {
    let trimmed = input.trim_matches(|c: char| c <= ' ');
    let s: Vec<char> = trimmed.chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r')).collect();
    let len = s.len() as isize;
    let mut url = Url {
        scheme: String::new(),
        username: String::new(),
        password: String::new(),
        host: None,
        port: None,
        path: UrlPath::List(Vec::new()),
        query: None,
        fragment: None,
    };
    let mut state = State::SchemeStart;
    let mut buffer = String::new();
    let mut at_sign_seen = false;
    let mut inside_brackets = false;
    let mut password_token_seen = false;
    let mut ptr: isize = 0;
    let at = |i: isize| -> Option<char> { if i >= 0 && i < len { Some(s[i as usize]) } else { None } };
    let remaining = |i: isize| -> &[char] { if i + 1 < len { &s[(i + 1) as usize..] } else { &[] } };
    let rest_from = |i: isize| -> &[char] { if i < len { &s[i.max(0) as usize..] } else { &[] } };

    loop {
        let c = at(ptr);
        match state {
            State::SchemeStart => {
                if let Some(ch) = c.filter(char::is_ascii_alphabetic) {
                    buffer.push(ch.to_ascii_lowercase());
                    state = State::Scheme;
                } else {
                    state = State::NoScheme;
                    ptr -= 1;
                }
            }
            State::Scheme => {
                if let Some(ch) = c.filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
                    buffer.push(ch.to_ascii_lowercase());
                } else if c == Some(':') {
                    url.scheme = core::mem::take(&mut buffer);
                    if url.scheme == "file" {
                        state = State::File;
                    } else if url.is_special() && base.is_some_and(|b| b.scheme == url.scheme) {
                        state = State::SpecialRelativeOrAuthority;
                    } else if url.is_special() {
                        state = State::SpecialAuthoritySlashes;
                    } else if remaining(ptr).first() == Some(&'/') {
                        state = State::PathOrAuthority;
                        ptr += 1;
                    } else {
                        url.path = UrlPath::Opaque(String::new());
                        state = State::OpaquePath;
                    }
                } else {
                    buffer.clear();
                    state = State::NoScheme;
                    ptr = -1;
                }
            }
            State::NoScheme => {
                let Some(b) = base else { return Err(ParseError::MissingScheme) };
                if b.has_opaque_path() && c != Some('#') {
                    return Err(ParseError::MissingScheme);
                } else if b.has_opaque_path() && c == Some('#') {
                    url.scheme = b.scheme.clone();
                    url.path = b.path.clone();
                    url.query = b.query.clone();
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if b.scheme != "file" {
                    state = State::Relative;
                    ptr -= 1;
                } else {
                    state = State::File;
                    ptr -= 1;
                }
            }
            State::SpecialRelativeOrAuthority => {
                if c == Some('/') && remaining(ptr).first() == Some(&'/') {
                    state = State::SpecialAuthorityIgnoreSlashes;
                    ptr += 1;
                } else {
                    state = State::Relative;
                    ptr -= 1;
                }
            }
            State::PathOrAuthority => {
                if c == Some('/') {
                    state = State::Authority;
                } else {
                    state = State::Path;
                    ptr -= 1;
                }
            }
            State::Relative => {
                let b = base.expect("relative state needs a base");
                url.scheme = b.scheme.clone();
                if c == Some('/') || (url.is_special() && c == Some('\\')) {
                    state = State::RelativeSlash;
                } else {
                    url.username = b.username.clone();
                    url.password = b.password.clone();
                    url.host = b.host.clone();
                    url.port = b.port;
                    url.path = b.path.clone();
                    url.query = b.query.clone();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    } else if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    } else if c.is_some() {
                        url.query = None;
                        url.shorten_path();
                        state = State::Path;
                        ptr -= 1;
                    }
                }
            }
            State::RelativeSlash => {
                let b = base.expect("relative slash state needs a base");
                if url.is_special() && (c == Some('/') || c == Some('\\')) {
                    state = State::SpecialAuthorityIgnoreSlashes;
                } else if c == Some('/') {
                    state = State::Authority;
                } else {
                    url.username = b.username.clone();
                    url.password = b.password.clone();
                    url.host = b.host.clone();
                    url.port = b.port;
                    state = State::Path;
                    ptr -= 1;
                }
            }
            State::SpecialAuthoritySlashes => {
                if c == Some('/') && remaining(ptr).first() == Some(&'/') {
                    state = State::SpecialAuthorityIgnoreSlashes;
                    ptr += 1;
                } else {
                    state = State::SpecialAuthorityIgnoreSlashes;
                    ptr -= 1;
                }
            }
            State::SpecialAuthorityIgnoreSlashes => {
                if c != Some('/') && c != Some('\\') {
                    state = State::Authority;
                    ptr -= 1;
                }
            }
            State::Authority => {
                if c == Some('@') {
                    if at_sign_seen {
                        buffer.insert_str(0, "%40");
                    }
                    at_sign_seen = true;
                    for ch in buffer.chars() {
                        if ch == ':' && !password_token_seen {
                            password_token_seen = true;
                            continue;
                        }
                        let target = if password_token_seen { &mut url.password } else { &mut url.username };
                        percent::encode_char(ch, EncodeSet::Userinfo, target);
                    }
                    buffer.clear();
                } else if matches!(c, None | Some('/' | '?' | '#')) || (url.is_special() && c == Some('\\')) {
                    if at_sign_seen && buffer.is_empty() {
                        return Err(ParseError::HostMissing);
                    }
                    ptr -= buffer.chars().count() as isize + 1;
                    buffer.clear();
                    state = State::Host;
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::Host => {
                if c == Some(':') && !inside_brackets {
                    if buffer.is_empty() {
                        return Err(ParseError::HostMissing);
                    }
                    url.host = Some(host::parse(&buffer, !url.is_special())?);
                    buffer.clear();
                    state = State::Port;
                } else if matches!(c, None | Some('/' | '?' | '#')) || (url.is_special() && c == Some('\\')) {
                    ptr -= 1;
                    if url.is_special() && buffer.is_empty() {
                        return Err(ParseError::HostMissing);
                    }
                    url.host = Some(if buffer.is_empty() { Host::Empty } else { host::parse(&buffer, !url.is_special())? });
                    buffer.clear();
                    state = State::PathStart;
                } else if let Some(ch) = c {
                    if ch == '[' {
                        inside_brackets = true;
                    }
                    if ch == ']' {
                        inside_brackets = false;
                    }
                    buffer.push(ch);
                }
            }
            State::Port => {
                if let Some(ch) = c.filter(char::is_ascii_digit) {
                    buffer.push(ch);
                } else if matches!(c, None | Some('/' | '?' | '#')) || (url.is_special() && c == Some('\\')) {
                    if !buffer.is_empty() {
                        let mut port: u32 = 0;
                        for d in buffer.bytes() {
                            port = port * 10 + (d - b'0') as u32;
                            if port > 65535 {
                                return Err(ParseError::InvalidPort);
                            }
                        }
                        let port = port as u16;
                        url.port = if default_port(&url.scheme) == Some(port) { None } else { Some(port) };
                        buffer.clear();
                    }
                    state = State::PathStart;
                    ptr -= 1;
                } else {
                    return Err(ParseError::InvalidPort);
                }
            }
            State::File => {
                url.scheme = "file".to_owned();
                url.host = Some(Host::Empty);
                if c == Some('/') || c == Some('\\') {
                    state = State::FileSlash;
                } else if let Some(b) = base.filter(|b| b.scheme == "file") {
                    url.host = b.host.clone();
                    url.path = b.path.clone();
                    url.query = b.query.clone();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    } else if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    } else if c.is_some() {
                        url.query = None;
                        if !starts_with_windows_drive_letter(rest_from(ptr)) {
                            url.shorten_path();
                        } else {
                            url.path = UrlPath::List(Vec::new());
                        }
                        state = State::Path;
                        ptr -= 1;
                    }
                } else {
                    state = State::Path;
                    ptr -= 1;
                }
            }
            State::FileSlash => {
                if c == Some('/') || c == Some('\\') {
                    state = State::FileHost;
                } else {
                    if let Some(b) = base.filter(|b| b.scheme == "file") {
                        url.host = b.host.clone();
                        if !starts_with_windows_drive_letter(rest_from(ptr)) {
                            if let UrlPath::List(bp) = &b.path {
                                if let Some(first) = bp.first().filter(|f| is_normalized_windows_drive_letter(f)) {
                                    let first = first.clone();
                                    url.path_list().push(first);
                                }
                            }
                        }
                    }
                    state = State::Path;
                    ptr -= 1;
                }
            }
            State::FileHost => {
                if matches!(c, None | Some('/' | '\\' | '?' | '#')) {
                    ptr -= 1;
                    let bchars: Vec<char> = buffer.chars().collect();
                    if is_windows_drive_letter(&bchars) {
                        state = State::Path;
                    } else if buffer.is_empty() {
                        url.host = Some(Host::Empty);
                        state = State::PathStart;
                    } else {
                        let mut h = host::parse(&buffer, !url.is_special())?;
                        if h == Host::Domain("localhost".to_owned()) {
                            h = Host::Empty;
                        }
                        url.host = Some(h);
                        buffer.clear();
                        state = State::PathStart;
                    }
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::PathStart => {
                if url.is_special() {
                    state = State::Path;
                    if c != Some('/') && c != Some('\\') {
                        ptr -= 1;
                    }
                } else if c == Some('?') {
                    url.query = Some(String::new());
                    state = State::Query;
                } else if c == Some('#') {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if c.is_some() {
                    state = State::Path;
                    if c != Some('/') {
                        ptr -= 1;
                    }
                }
            }
            State::Path => {
                let special_slash = url.is_special() && c == Some('\\');
                if matches!(c, None | Some('/' | '?' | '#')) || special_slash {
                    let slash = c == Some('/') || special_slash;
                    if is_double_dot(&buffer) {
                        url.shorten_path();
                        if !slash {
                            url.path_list().push(String::new());
                        }
                    } else if is_single_dot(&buffer) && !slash {
                        url.path_list().push(String::new());
                    } else if !is_single_dot(&buffer) {
                        let is_file = url.scheme == "file";
                        if is_file && matches!(&url.path, UrlPath::List(p) if p.is_empty()) {
                            let bchars: Vec<char> = buffer.chars().collect();
                            if is_windows_drive_letter(&bchars) {
                                buffer = alloc::format!("{}:", bchars[0]);
                            }
                        }
                        let seg = core::mem::take(&mut buffer);
                        url.path_list().push(seg);
                    }
                    buffer.clear();
                    if c == Some('?') {
                        url.query = Some(String::new());
                        state = State::Query;
                    }
                    if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    }
                } else if let Some(ch) = c {
                    percent::encode_char(ch, EncodeSet::Path, &mut buffer);
                }
            }
            State::OpaquePath => {
                if c == Some('?') {
                    url.query = Some(String::new());
                    state = State::Query;
                } else if c == Some('#') {
                    url.fragment = Some(String::new());
                    state = State::Fragment;
                } else if c == Some(' ') {
                    let next = remaining(ptr).first();
                    let UrlPath::Opaque(p) = &mut url.path else { unreachable!() };
                    if next == Some(&'?') || next == Some(&'#') {
                        p.push_str("%20");
                    } else {
                        p.push(' ');
                    }
                } else if let Some(ch) = c {
                    let UrlPath::Opaque(p) = &mut url.path else { unreachable!() };
                    percent::encode_char(ch, EncodeSet::C0Control, p);
                }
            }
            State::Query => {
                if c == Some('#') || c.is_none() {
                    let set = if url.is_special() { EncodeSet::SpecialQuery } else { EncodeSet::Query };
                    let q = url.query.get_or_insert_with(String::new);
                    for ch in buffer.chars() {
                        percent::encode_char(ch, set, q);
                    }
                    buffer.clear();
                    if c == Some('#') {
                        url.fragment = Some(String::new());
                        state = State::Fragment;
                    }
                } else if let Some(ch) = c {
                    buffer.push(ch);
                }
            }
            State::Fragment => {
                if let Some(ch) = c {
                    let f = url.fragment.get_or_insert_with(String::new);
                    percent::encode_char(ch, EncodeSet::Fragment, f);
                }
            }
        }
        if ptr >= len {
            break;
        }
        ptr += 1;
    }
    Ok(url)
}
