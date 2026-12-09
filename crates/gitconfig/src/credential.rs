//! Which credential helpers git runs for a URL, and what it tells them:
//! `credential.*` and `credential.<url>.*` (`credential_apply_config` in
//! git's credential.c), measured against git 2.43 and 2.52.0 on 4,176
//! cases each (research/gitconfig/credential; both answer alike).
//!
//! git's rules, which differ from `http.<url>.*`:
//!
//! - Every entry whose URL matches applies, in config order, not only the
//!   best match. Helpers add up across all of them (`credential.helper`
//!   and `credential.https://example.com.helper` both run); an empty
//!   `helper` value clears the list before it. The last `username` wins,
//!   unless the URL itself names a user.
//! - A `<url>` that git can normalize is matched like `http.<url>`:
//!   scheme, host (with `*` for one name component) and port must agree,
//!   its path must be a prefix of the request's on a `/` boundary, and a
//!   user name in it must equal the request's.
//! - Any other `<url>` (`example.com`, `https://`, `user@example.com`,
//!   `example.com/repo`) is a partial URL: git splits it into protocol,
//!   user, host and path and compares each field it has with the request,
//!   byte for byte. No lower-casing, no default ports, no path prefixes;
//!   the user is the one the request has at that point in the config, so
//!   an earlier `credential.username` counts.
//! - The request's path takes part in the matching even when it is not
//!   sent: after the config is read, git drops it for `http` and `https`
//!   unless `useHttpPath` is true.
//! - A URL with both a user name and a password asks no helper and reads
//!   no `credential` config.

use alloc::vec::Vec;

use crate::urlmatch::Url;
use crate::{Config, Entry};

/// The fields git keeps for a credential request (`struct credential`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// The scheme as written (`https`).
    pub protocol: Option<Vec<u8>>,
    /// The host, with the port if there is one (`example.com:8443`).
    pub host: Option<Vec<u8>>,
    /// The path without leading and trailing slashes (`org/repo.git`).
    pub path: Option<Vec<u8>>,
    /// The user name.
    pub username: Option<Vec<u8>>,
    /// The password.
    pub password: Option<Vec<u8>>,
    /// The URL named a (non-empty) user, which config cannot change.
    pub username_from_url: bool,
}

/// Why git refuses a URL as a credential request (`credential url cannot
/// be parsed: URL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlRefused {
    /// No `scheme://` (`warning: url has no scheme: URL`).
    NoScheme,
    /// A field holds a newline once decoded (`warning: url contains a
    /// newline in its host component: URL`); the field's name.
    Newline(&'static str),
}

/// `url_decode_mem`: `%XX` escapes (not `%00`) become bytes, the rest is
/// kept.
fn url_decode(s: &[u8]) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' && i + 3 <= s.len() {
            if let (Some(h), Some(l)) = (
                s.get(i + 1).copied().and_then(hex),
                s.get(i + 2).copied().and_then(hex),
            ) {
                let v = h << 4 | l;
                if v > 0 {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

fn find(s: &[u8], what: &[u8]) -> Option<usize> {
    s.windows(what.len()).position(|w| w == what)
}

impl Request {
    /// The request git builds from a URL (`credential_from_url`), as for
    /// `printf 'url=URL\n\n' | git credential fill` or a remote's URL.
    pub fn from_url(url: impl AsRef<[u8]>) -> Result<Request, UrlRefused> {
        from_url_1(crate::parse::cstr(url.as_ref()), false)
    }

    /// The URL git matches `credential.<url>` patterns against
    /// (`credential_format`): fields percent-encoded, the path after a `/`.
    pub fn format(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let Some(protocol) = &self.protocol else {
            return out;
        };
        out.extend_from_slice(protocol);
        out.extend_from_slice(b"://");
        if let Some(u) = self.username.as_deref().filter(|u| !u.is_empty()) {
            encode(&mut out, u, Encode::Slash);
            out.push(b'@');
        }
        if let Some(h) = &self.host {
            encode(&mut out, h, Encode::HostAndPort);
        }
        if let Some(p) = &self.path {
            out.push(b'/');
            encode(&mut out, p, Encode::Plain);
        }
        out
    }

    /// How git names the request in its own messages when
    /// `credential.sanitizePrompt` is false (`credential_describe`):
    /// fields as they are.
    pub fn describe(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let Some(protocol) = &self.protocol else {
            return out;
        };
        out.extend_from_slice(protocol);
        out.extend_from_slice(b"://");
        if let Some(u) = self.username.as_deref().filter(|u| !u.is_empty()) {
            out.extend_from_slice(u);
            out.push(b'@');
        }
        if let Some(h) = &self.host {
            out.extend_from_slice(h);
        }
        if let Some(p) = &self.path {
            out.push(b'/');
            out.extend_from_slice(p);
        }
        out
    }

    fn is_http(&self) -> bool {
        matches!(self.protocol.as_deref(), Some(b"http" | b"https"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Encode {
    Plain,
    Slash,
    HostAndPort,
}

/// `strbuf_add_percentencode`.
fn encode(out: &mut Vec<u8>, s: &[u8], how: Encode) {
    const UNSAFE: &[u8] = b" <>\"%{}|\\^`:?#[]@!$&'()*+,;=";
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &c in s {
        let bad = c <= 0x1f
            || c >= 0x7f
            || (c == b'/' && how == Encode::Slash)
            || if how == Encode::HostAndPort {
                !c.is_ascii_alphanumeric() && !b"-.:[]".contains(&c)
            } else {
                UNSAFE.contains(&c)
            };
        if bad {
            out.extend_from_slice(&[b'%', HEX[usize::from(c >> 4)], HEX[usize::from(c & 15)]]);
        } else {
            out.push(c);
        }
    }
}

/// `credential_from_url_1`: a whole URL, or (`partial`) a pattern that may
/// lack any field.
fn from_url_1(url: &[u8], partial: bool) -> Result<Request, UrlRefused> {
    let mut c = Request::default();
    let proto_end = find(url, b"://");
    if !partial && proto_end.is_none_or(|e| e == 0) {
        return Err(UrlRefused::NoScheme);
    }
    let cp = proto_end.map_or(0, |e| e + 3);
    let rest = &url[cp..];
    let at = rest.iter().position(|&b| b == b'@');
    let colon = rest.iter().position(|&b| b == b':');
    let slash = rest
        .iter()
        .position(|&b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(rest.len());
    let host = match at {
        Some(at) if at < slash => {
            match colon {
                Some(colon) if colon < at => {
                    c.username = Some(url_decode(&rest[..colon]));
                    c.password = Some(url_decode(&rest[colon + 1..at]));
                }
                _ => c.username = Some(url_decode(&rest[..at])),
            }
            c.username_from_url = c.username.as_ref().is_some_and(|u| !u.is_empty());
            at + 1
        }
        _ => 0,
    };
    if let Some(e) = proto_end.filter(|&e| e > 0) {
        c.protocol = Some(url[..e].to_vec());
    }
    if !partial || slash > host {
        c.host = Some(url_decode(&rest[host..slash]));
    }
    let mut p = slash;
    while rest.get(p) == Some(&b'/') {
        p += 1;
    }
    if p < rest.len() {
        let mut path = url_decode(&rest[p..]);
        while path.len() > 1 && path.last() == Some(&b'/') {
            path.pop();
        }
        c.path = Some(path);
    }
    for (name, v) in [
        ("username", &c.username),
        ("password", &c.password),
        ("protocol", &c.protocol),
        ("host", &c.host),
        ("path", &c.path),
    ] {
        if v.as_ref().is_some_and(|v| v.contains(&b'\n')) {
            return Err(UrlRefused::Newline(name));
        }
    }
    Ok(c)
}

/// How a `credential.<url>` entry's URL matched (or `Plain` for
/// `credential.<name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matched {
    /// `credential.<name>`: every request.
    Plain,
    /// A URL git normalizes, matched like `http.<url>`.
    Url,
    /// A partial URL, compared field by field.
    Partial,
}

/// Why a `credential.<url>` entry for the request's host did not apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Miss {
    /// Another scheme (or protocol, for a partial URL).
    Scheme,
    /// Another port; for a partial URL, any difference in the port as
    /// written (`example.com` is not `example.com:443`).
    Port,
    /// The host differs only in case, in a partial URL, which git compares
    /// byte for byte.
    HostCase,
    /// Another user name (for a partial URL, the user name the request has
    /// at that point of the config, which an earlier
    /// `credential.username` sets).
    User,
    /// A URL pattern with a user name, and a URL without one: git matches
    /// URL patterns against the URL as given, so a `credential.username`
    /// does not count (it does for partial URLs).
    UserNotInUrl,
    /// The path is not a prefix of the request's on a `/` boundary
    /// (`/org/repo` does not cover `/org/repo.git`); for a partial URL,
    /// any difference.
    Path,
}

fn without_port(host: &[u8]) -> &[u8] {
    match host.iter().rposition(|&c| c == b':') {
        Some(i) if !host[i..].contains(&b']') => &host[..i],
        _ => host,
    }
}

/// Why `pat`, which names the request's host, does not match it.
fn url_miss(url: &Url, pat: &Url) -> Option<Miss> {
    if url.host() != pat.host() || url.matched_by(pat).is_some() {
        return None;
    }
    Some(if url.scheme() != pat.scheme() {
        Miss::Scheme
    } else if url.port() != pat.port() {
        Miss::Port
    } else if pat.user().is_some() && url.user().is_none() {
        Miss::UserNotInUrl
    } else if pat.user().is_some() && pat.user() != url.user() {
        Miss::User
    } else {
        Miss::Path
    })
}

/// Why the partial URL `want`, which names the request's host, does not
/// match the request `c`.
fn partial_miss(want: &Request, c: &Request) -> Option<Miss> {
    let (Some(w), Some(h)) = (&want.host, &c.host) else {
        return None;
    };
    if !without_port(w).eq_ignore_ascii_case(without_port(h)) || fields_match(want, c) {
        return None;
    }
    let differs = |w: &Option<Vec<u8>>, h: &Option<Vec<u8>>| w.is_some() && w != h;
    Some(if differs(&want.protocol, &c.protocol) {
        Miss::Scheme
    } else if without_port(w) == without_port(h) && w != h {
        Miss::Port
    } else if w != h {
        Miss::HostCase
    } else if differs(&want.username, &c.username) {
        Miss::User
    } else {
        Miss::Path
    })
}

/// An error git stops on while reading the `credential` config for a
/// request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError<'a> {
    /// A matching entry with no `=` (`error: missing value for
    /// 'credential.helper'`, then `fatal: bad config variable
    /// 'credential.https://example.com.helper' in file ... at line N`).
    MissingValue(&'a Entry),
    /// `useHttpPath`, `sanitizePrompt` or `protectProtocol` with a value
    /// that is not a boolean (`fatal: bad boolean config value 'maybe'
    /// for 'credential.usehttppath'`).
    BadBool(&'a Entry),
}

impl ConfigError<'_> {
    /// The entry git stops on.
    pub fn entry(&self) -> &Entry {
        match self {
            ConfigError::MissingValue(e) | ConfigError::BadBool(e) => e,
        }
    }
}

/// What git does for a request: the helpers it asks, in order, and what it
/// sends them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings<'a> {
    /// The request as the helpers see it: the config's user name, and no
    /// path for `http`/`https` unless `use_http_path`.
    pub request: Request,
    /// The helpers git runs, in order (`helper` values).
    pub helpers: Vec<&'a Entry>,
    /// The entries that applied, in config order (with the way their URL
    /// matched), including those whose effect a later one undid.
    pub applied: Vec<(&'a Entry, Matched)>,
    /// The `credential.<url>` entries that name the request's host but do
    /// not apply, and why: the near misses worth a look when a helper does
    /// not run.
    pub missed: Vec<(&'a Entry, Miss)>,
    /// `credential.useHttpPath`.
    pub use_http_path: bool,
    /// `credential.sanitizePrompt` (git 2.48 and later; default true).
    pub sanitize_prompt: bool,
    /// `credential.protectProtocol` (git 2.48 and later; default true).
    pub protect_protocol: bool,
    /// The URL has a user name and a password: git asks no helper and
    /// reads no `credential` config (`helpers` and `applied` are empty).
    pub complete: bool,
}

impl Settings<'_> {
    /// What git asks for at the terminal when no helper answers: `Username`
    /// or `Password`, and the URL it names (`Password for
    /// 'https://user@example.com'`).
    pub fn prompt(&self) -> (&'static str, Vec<u8>) {
        let what = if self.request.username.is_some() {
            "Password"
        } else {
            "Username"
        };
        let desc = if self.sanitize_prompt {
            self.request.format()
        } else {
            self.request.describe()
        };
        (what, desc)
    }
}

/// The shell command git runs for a helper value and operation
/// (`credential_do`): `!cmd` runs `cmd`, an absolute path runs as is, and
/// a name runs `git credential-<name>`; the operation (`get`, `store`,
/// `erase`) is appended after a space.
///
/// ```
/// use gitconfig::credential::helper_command;
/// assert_eq!(helper_command(b"cache --timeout=300", "get"), b"git credential-cache --timeout=300 get");
/// assert_eq!(helper_command(b"!f() { echo password=x; }; f", "get"), b"f() { echo password=x; }; f get");
/// assert_eq!(helper_command(b"/usr/bin/helper", "store"), b"/usr/bin/helper store");
/// ```
pub fn helper_command(helper: &[u8], operation: &str) -> Vec<u8> {
    let mut cmd = Vec::new();
    if let Some(rest) = helper.strip_prefix(b"!") {
        cmd.extend_from_slice(rest);
    } else if helper.first() == Some(&b'/') {
        cmd.extend_from_slice(helper);
    } else {
        cmd.extend_from_slice(b"git credential-");
        cmd.extend_from_slice(helper);
    }
    cmd.push(b' ');
    cmd.extend_from_slice(operation.as_bytes());
    cmd
}

/// `credential_match(want, have, 0)`: every field `want` has, `have` has
/// with the same bytes.
fn fields_match(want: &Request, have: &Request) -> bool {
    fn check(w: &Option<Vec<u8>>, h: &Option<Vec<u8>>) -> bool {
        w.is_none() || h.is_some() && w == h
    }
    check(&want.protocol, &have.protocol)
        && check(&want.host, &have.host)
        && check(&want.path, &have.path)
        && check(&want.username, &have.username)
}

/// How a `credential.<url>.<name>` URL is read: `Some(true)` if git
/// normalizes it (matched like `http.<url>`), `Some(false)` if it is a
/// partial URL compared field by field, `None` for a plain
/// `credential.<name>` key (or one outside the section).
pub fn pattern_kind(key: &[u8]) -> Option<bool> {
    let rest = key.strip_prefix(b"credential.")?;
    let dot = rest.iter().rposition(|&c| c == b'.')?;
    Some(Url::parse_pattern(&rest[..dot]).is_ok())
}

/// The partial URL git reads a `credential.<url>` pattern as, when it
/// cannot normalize it (`credential_from_potentially_partial_url`).
pub fn partial_url(pattern: &[u8]) -> Result<Request, UrlRefused> {
    from_url_1(crate::parse::cstr(pattern), true)
}

/// What git does for `url` with this configuration: `git credential fill`
/// given `url=URL`, or git fetching from or pushing to `url` over a
/// protocol that asks for a password.
///
/// ```
/// let cfg = gitconfig::parse(
///     b"[credential]\n\thelper = cache\n\
///       [credential \"https://github.com\"]\n\thelper =\n\thelper = manager\n\tusername = me\n\
///       [credential \"https://*.corp.example\"]\n\thelper = store\n",
/// ).unwrap();
/// let s = gitconfig::credential::settings(&cfg, "https://github.com/org/repo").unwrap().unwrap();
/// let helpers: Vec<_> = s.helpers.iter().map(|e| e.value().unwrap()).collect();
/// assert_eq!(helpers, [&b"manager"[..]]);
/// assert_eq!(s.request.username.as_deref(), Some(&b"me"[..]));
/// assert_eq!(s.request.path, None); // not sent without useHttpPath
/// let s = gitconfig::credential::settings(&cfg, "https://git.corp.example/x").unwrap().unwrap();
/// let helpers: Vec<_> = s.helpers.iter().map(|e| e.value().unwrap()).collect();
/// assert_eq!(helpers, [&b"cache"[..], &b"store"[..]]);
/// ```
pub fn settings<'a>(
    cfg: &'a Config,
    url: impl AsRef<[u8]>,
) -> Result<Result<Settings<'a>, ConfigError<'a>>, UrlRefused> {
    Ok(settings_for(cfg.entries(), Request::from_url(url)?))
}

/// [`settings`] for a request already split into fields, over a list of
/// entries in git's order.
pub fn settings_for(entries: &[Entry], mut c: Request) -> Result<Settings<'_>, ConfigError<'_>> {
    let mut s = Settings {
        request: Request::default(),
        helpers: Vec::new(),
        applied: Vec::new(),
        missed: Vec::new(),
        use_http_path: false,
        sanitize_prompt: true,
        protect_protocol: true,
        complete: false,
    };
    if c.username.is_some() && c.password.is_some() {
        s.complete = true;
        s.request = c;
        return Ok(s);
    }
    let url = Url::parse(c.format()).ok();
    for e in entries {
        let Some(rest) = e.key().strip_prefix(b"credential.") else {
            continue;
        };
        let (name, how) = match rest.iter().rposition(|&b| b == b'.') {
            None => (rest, Matched::Plain),
            Some(dot) => {
                let pattern = &rest[..dot];
                let (ok, how, miss) = match Url::parse_pattern(pattern) {
                    Ok(pat) => match &url {
                        Some(u) => (
                            u.matched_by(&pat).is_some(),
                            Matched::Url,
                            url_miss(u, &pat),
                        ),
                        None => (false, Matched::Url, None),
                    },
                    Err(_) => match partial_url(pattern) {
                        Ok(want) => (
                            fields_match(&want, &c),
                            Matched::Partial,
                            partial_miss(&want, &c),
                        ),
                        Err(_) => (false, Matched::Partial, None),
                    },
                };
                if !ok {
                    if let Some(m) = miss {
                        s.missed.push((e, m));
                    }
                    continue;
                }
                (&rest[dot + 1..], how)
            }
        };
        let Some(value) = e.value() else {
            return Err(ConfigError::MissingValue(e));
        };
        s.applied.push((e, how));
        let flag = |v: &mut bool| -> Result<(), ConfigError<'_>> {
            *v = crate::value::boolean(Some(value)).map_err(|_| ConfigError::BadBool(e))?;
            Ok(())
        };
        match name {
            b"helper" if value.is_empty() => s.helpers.clear(),
            b"helper" => s.helpers.push(e),
            b"username" => {
                if !c.username_from_url {
                    c.username = Some(value.to_vec());
                }
            }
            b"usehttppath" => flag(&mut s.use_http_path)?,
            b"sanitizeprompt" => flag(&mut s.sanitize_prompt)?,
            b"protectprotocol" => flag(&mut s.protect_protocol)?,
            _ => {}
        }
    }
    if !s.use_http_path && c.is_http() {
        c.path = None;
    }
    s.request = c;
    Ok(s)
}

/// What `git2::Cred::credential_helper(config, url, user)` does (git2-rs
/// 0.21.0, `CredentialHelper`): the lookup cargo makes for a git
/// dependency over http(s), unless `net.git-fetch-with-cli` is set, with
/// `user` the user name libgit2 found in the URL. Measured on the 4,176
/// cases of research/gitconfig/credential (credential-git2-0.21.0.tsv).
///
/// git2 does not match URLs as git does. It reads three keys, each with
/// `get_string` (one value, the last):
///
/// 1. `credential.<URL>.helper`, the URL exactly as given;
/// 2. `credential.<scheme>://<host>.helper`, the host lower-cased and
///    without the port or user name (none for an IP address);
/// 3. `credential.helper`;
///
/// and runs them in that order (the same entry twice when the first two
/// keys are one). No path prefixes, no `*`, no partial URLs.
/// `credential.username` is read and then replaced by
/// the URL's user name, so helpers never see it; `useHttpPath` comes from
/// the same three keys, first readable value first, and sends the URL's
/// path as written (percent-encoded, `''` for none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Git2Settings<'a> {
    /// The helpers git2 runs, in order.
    pub helpers: Vec<&'a Entry>,
    /// The lines it writes to each helper: `protocol`, `host` (with the
    /// port only if the URL has a non-default one), `path`, `username`.
    pub lines: Vec<(&'static str, Vec<u8>)>,
}

/// A URL as git2's `url::Url::parse` sees it, for http(s), ws(s) and ftp: the
/// scheme, a domain host (lower-cased; `None` for an IP address), a
/// non-default port, and the path.
struct WhatwgUrl {
    scheme: Vec<u8>,
    host: Option<Vec<u8>>,
    port: Option<u16>,
    path: Vec<u8>,
}

fn whatwg(url: &[u8]) -> Option<WhatwgUrl> {
    let colon = url.iter().position(|&c| c == b':')?;
    let scheme = url[..colon].to_ascii_lowercase();
    let default = match &scheme[..] {
        b"http" | b"ws" => 80,
        b"https" | b"wss" => 443,
        b"ftp" => 21,
        _ => return None,
    };
    let rest = url[colon + 1..].strip_prefix(b"//")?;
    let end = rest
        .iter()
        .position(|&c| matches!(c, b'/' | b'?' | b'#' | b'\\'))
        .unwrap_or(rest.len());
    let auth = &rest[..end];
    let hostport = match auth.iter().rposition(|&c| c == b'@') {
        Some(at) => &auth[at + 1..],
        None => auth,
    };
    let (host, port) = match hostport.iter().rposition(|&c| c == b':') {
        Some(i) if !hostport[i..].contains(&b']') => (&hostport[..i], &hostport[i + 1..]),
        _ => (hostport, &b""[..]),
    };
    if host.is_empty() || !port.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let port = match port {
        b"" => None,
        p => {
            let n: u32 = p.iter().try_fold(0u32, |n, &d| {
                n.checked_mul(10)?.checked_add(u32::from(d - b'0'))
            })?;
            let n = u16::try_from(n).ok()?;
            (n != default).then_some(n)
        }
    };
    let host = host.to_ascii_lowercase();
    let last = host
        .rsplit(|&c| c == b'.')
        .find(|l| !l.is_empty())
        .unwrap_or(b"");
    let ip = host.starts_with(b"[")
        || !last.is_empty() && last.iter().all(u8::is_ascii_digit)
        || last.starts_with(b"0x") && last[2..].iter().all(u8::is_ascii_hexdigit);
    if !ip
        && host
            .iter()
            .any(|&c| !(c.is_ascii_alphanumeric() || b"-._~%!$&'()*+,;=".contains(&c)))
    {
        return None;
    }
    let raw = &rest[end..];
    let raw = &raw[..raw
        .iter()
        .position(|&c| c == b'?' || c == b'#')
        .unwrap_or(raw.len())];
    // The URL standard's path state: `.` and `..` (also `%2e`) go away, and
    // leave an empty last segment (a final `/`) when they end the path.
    let mut segments: Vec<Vec<u8>> = Vec::new();
    let parts: Vec<&[u8]> = raw.split(|&c| c == b'/' || c == b'\\').skip(1).collect();
    for (i, seg) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let lower = seg.to_ascii_lowercase();
        match &lower[..] {
            b"." | b"%2e" => {
                if last {
                    segments.push(Vec::new());
                }
            }
            b".." | b".%2e" | b"%2e." | b"%2e%2e" => {
                segments.pop();
                if last {
                    segments.push(Vec::new());
                }
            }
            _ => {
                let mut out = Vec::new();
                for &c in *seg {
                    if c <= 0x20 || c >= 0x7f || b"\"#<>?`{}".contains(&c) {
                        const HEX: &[u8; 16] = b"0123456789ABCDEF";
                        out.extend_from_slice(&[
                            b'%',
                            HEX[usize::from(c >> 4)],
                            HEX[usize::from(c & 15)],
                        ]);
                    } else {
                        out.push(c);
                    }
                }
                segments.push(out);
            }
        }
    }
    let mut path = Vec::new();
    for seg in &segments {
        path.push(b'/');
        path.extend_from_slice(seg);
    }
    if path.is_empty() {
        path.push(b'/');
    }
    Some(WhatwgUrl {
        scheme,
        host: (!ip).then_some(host),
        port,
        path,
    })
}

/// [`Git2Settings`] for `url`, with `user` the URL's user name as libgit2
/// hands it to cargo (decoded), or `None`.
pub fn git2_settings<'a>(cfg: &'a Config, url: &[u8], user: Option<&[u8]>) -> Git2Settings<'a> {
    let parsed = whatwg(url);
    let get = |sub: Option<&[u8]>, name: &[u8]| {
        cfg.entries()
            .iter()
            .rev()
            .find(|e| e.section() == b"credential" && e.subsection() == sub && e.name() == name)
    };
    let host_key = parsed.as_ref().and_then(|u| {
        let host = u.host.as_ref()?;
        let mut k = u.scheme.clone();
        k.extend_from_slice(b"://");
        k.extend_from_slice(host);
        Some(k)
    });
    let keys: [Option<&[u8]>; 3] = [Some(url), host_key.as_deref(), None];
    let keys: Vec<Option<&[u8]>> = keys
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != 1 || host_key.is_some())
        .map(|(_, k)| *k)
        .collect();
    let mut helpers = Vec::new();
    for k in &keys {
        if let Some(e) = get(*k, b"helper").filter(|e| e.value().is_some_and(|v| !v.is_empty())) {
            helpers.push(e);
        }
    }
    let use_http_path = keys
        .iter()
        .find_map(|k| get(*k, b"usehttppath").and_then(|e| git2_bool(e.value())))
        .unwrap_or(false);
    let mut lines = Vec::new();
    if let Some(u) = &parsed {
        lines.push(("protocol", u.scheme.clone()));
        if let Some(h) = &u.host {
            let mut h = h.clone();
            if let Some(p) = u.port {
                h.extend_from_slice(alloc::format!(":{p}").as_bytes());
            }
            lines.push(("host", h));
        }
        if use_http_path {
            lines.push(("path", u.path[1..].to_vec()));
        }
    }
    if let Some(u) = user {
        lines.push(("username", u.to_vec()));
    }
    Git2Settings { helpers, lines }
}

/// libgit2's `git_config_parse_bool`: no value is true; `true`, `yes`,
/// `on`, `false`, `no`, `off` (any case) and the empty string (false); else
/// a number, non-zero for true.
fn git2_bool(v: Option<&[u8]>) -> Option<bool> {
    let Some(v) = v else { return Some(true) };
    let l = v.to_ascii_lowercase();
    match &l[..] {
        b"true" | b"yes" | b"on" => Some(true),
        b"false" | b"no" | b"off" | b"" => Some(false),
        _ => crate::value::int64(Some(v)).ok().map(|n| n != 0),
    }
}
