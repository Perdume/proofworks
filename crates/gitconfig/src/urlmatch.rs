//! `<section>.<url>.<name>` lookups (`git config --get-urlmatch`), as used
//! by `http.<url>.*` and friends.
//!
//! A port of git's `urlmatch.c`: URL normalization (lower-case scheme and
//! host, `%XX` escapes normalized, default ports dropped, dot segments
//! resolved), host matching with `*` components, path prefix matching on
//! `/` boundaries, user names, and the ranking that decides which of
//! several matching entries wins (host pattern length, then path match
//! length, then whether a user name matched; the later entry on a tie).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::parse::cstr;
use crate::{Config, Entry};

const SCHEME_EXTRA: &[u8] = b"+.-";
const HOST_EXTRA: &[u8] = b".-_[:]";
const UNSAFE: &[u8] = b" <>\"%{}|\\^`";
const RESERVED: &[u8] = b":/?#[]@!$&'()*+,;=";

/// Why a URL was refused (git's messages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UrlError {
    /// "invalid URL scheme name or missing '://' suffix"
    Scheme,
    /// "invalid %XX escape sequence"
    Escape,
    /// "missing host and scheme is not 'file:'"
    MissingHost,
    /// "a 'file:' URL may not have a port number"
    FilePort,
    /// "invalid characters in host name"
    HostChars,
    /// "invalid port number"
    Port,
    /// "invalid '..' path segment"
    DotDot,
}

impl core::fmt::Display for UrlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            UrlError::Scheme => "invalid URL scheme name or missing '://' suffix",
            UrlError::Escape => "invalid %XX escape sequence",
            UrlError::MissingHost => "missing host and scheme is not 'file:'",
            UrlError::FilePort => "a 'file:' URL may not have a port number",
            UrlError::HostChars => "invalid characters in host name",
            UrlError::Port => "invalid port number",
            UrlError::DotDot => "invalid '..' path segment",
        })
    }
}

#[cfg(feature = "std")]
impl std::error::Error for UrlError {}

/// A normalized URL (`struct url_info`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    url: Vec<u8>,
    scheme_len: usize,
    /// 0: no user name.
    user_off: usize,
    user_len: usize,
    passwd_off: usize,
    passwd_len: usize,
    /// 0: no host (file URLs).
    host_off: usize,
    host_len: usize,
    port_off: usize,
    port_len: usize,
    path_off: usize,
    path_len: usize,
}

impl Url {
    /// Normalize like git's `url_normalize`.
    pub fn parse(url: impl AsRef<[u8]>) -> Result<Url, UrlError> {
        normalize(cstr(url.as_ref()), false)
    }

    /// Normalize a config key's URL, where `*` is allowed in the host.
    pub fn parse_pattern(url: impl AsRef<[u8]>) -> Result<Url, UrlError> {
        normalize(cstr(url.as_ref()), true)
    }

    /// The normalized URL.
    pub fn as_bytes(&self) -> &[u8] {
        &self.url
    }

    /// The scheme (lower case).
    pub fn scheme(&self) -> &[u8] {
        &self.url[..self.scheme_len]
    }

    /// The user name, if the URL has one (possibly empty).
    pub fn user(&self) -> Option<&[u8]> {
        (self.user_off != 0).then(|| &self.url[self.user_off..self.user_off + self.user_len])
    }

    /// The password, if the URL has one.
    pub fn password(&self) -> Option<&[u8]> {
        (self.passwd_off != 0)
            .then(|| &self.url[self.passwd_off..self.passwd_off + self.passwd_len])
    }

    /// The host (lower case); empty for `file:///...`.
    pub fn host(&self) -> &[u8] {
        &self.url[self.host_off..self.host_off + self.host_len]
    }

    /// The port, if not the scheme's default.
    pub fn port(&self) -> Option<&[u8]> {
        (self.port_off != 0).then(|| &self.url[self.port_off..self.port_off + self.port_len])
    }

    /// The path (always starts with `/`), without `?query` or `#fragment`.
    pub fn path(&self) -> &[u8] {
        &self.url[self.path_off..self.path_off + self.path_len]
    }

    /// How well `pattern` (a config key's URL) matches this URL, or `None`.
    pub fn matched_by(&self, pattern: &Url) -> Option<Specificity> {
        match_urls(self, pattern)
    }
}

/// How specifically a config key's URL matched (`struct urlmatch_item`).
/// Larger is better: the host pattern's length, then the length of the path
/// match, then whether the pattern named the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity {
    /// Length of the pattern's host (so `*.example.com` ranks as 13).
    pub host_len: usize,
    /// Length of the matched path, counting an implicit final `/`.
    pub path_len: usize,
    /// The pattern had a user name (and it matched).
    pub user_matched: bool,
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// The normalized URL being built, optionally tracking how git's strbuf
/// would grow (see [`git_may_realloc_in_path`]).
struct Norm {
    buf: Vec<u8>,
    /// git's `alloc`, when simulating.
    alloc: Option<usize>,
    in_path: bool,
    realloc_in_path: bool,
}

impl core::ops::Deref for Norm {
    type Target = Vec<u8>;
    fn deref(&self) -> &Vec<u8> {
        &self.buf
    }
}

impl Norm {
    fn new(hint: usize, simulate: bool) -> Norm {
        let mut n = Norm {
            buf: Vec::new(),
            alloc: simulate.then_some(0),
            in_path: false,
            realloc_in_path: false,
        };
        if hint > 0 {
            n.grow(hint);
        }
        n
    }

    /// `strbuf_grow` (`ALLOC_GROW` with `alloc_nr(x) = (x + 16) * 3 / 2`).
    fn grow(&mut self, extra: usize) {
        if let Some(alloc) = self.alloc {
            let need = self.buf.len() + extra + 1;
            if need > alloc {
                let nr = (alloc + 16) * 3 / 2;
                self.alloc = Some(if nr < need { need } else { nr });
                self.realloc_in_path |= self.in_path;
            }
        }
    }

    fn avail(&self) -> usize {
        self.alloc.map_or(usize::MAX, |a| a - self.buf.len() - 1)
    }

    /// `strbuf_addch`.
    fn ch(&mut self, c: u8) {
        if self.avail() == 0 {
            self.grow(1);
        }
        self.buf.push(c);
    }

    /// `strbuf_add`.
    fn add(&mut self, b: &[u8]) {
        self.grow(b.len());
        self.buf.extend_from_slice(b);
    }

    /// `strbuf_addf(sb, "%%%02X", c)`.
    fn esc(&mut self, c: u8) {
        if self.avail() == 0 {
            self.grow(64);
        }
        if 3 > self.avail() {
            self.grow(3);
        }
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        self.buf.push(b'%');
        self.buf.push(HEX[usize::from(c >> 4)]);
        self.buf.push(HEX[usize::from(c & 15)]);
    }

    fn truncate(&mut self, n: usize) {
        self.buf.truncate(n);
    }
}

/// `append_normalized_escapes` with `esc_extra = ""`, `esc_ok = RESERVED`.
fn append_escapes(out: &mut Norm, from: &[u8]) -> Result<(), UrlError> {
    let mut i = 0;
    while i < from.len() {
        let mut ch = from[i];
        i += 1;
        let mut was_esc = false;
        if ch == b'%' {
            if from.len() - i < 2 {
                return Err(UrlError::Escape);
            }
            match (hexval(from[i]), hexval(from[i + 1])) {
                (Some(h), Some(l)) => ch = h << 4 | l,
                _ => return Err(UrlError::Escape),
            }
            i += 2;
            was_esc = true;
        }
        if ch <= 0x1f || ch >= 0x7f || UNSAFE.contains(&ch) || (was_esc && RESERVED.contains(&ch)) {
            out.esc(ch);
        } else {
            out.ch(ch);
        }
    }
    Ok(())
}

fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// `url_normalize_1`. `s` is a C string (no NUL inside).
fn normalize(s: &[u8], allow_globs: bool) -> Result<Url, UrlError> {
    normalize_1(s, allow_globs, false).0
}

/// Whether git's `url_normalize` may reallocate its buffer while resolving
/// the path of `url`.
///
/// git keeps `path_start`, a pointer into that buffer, across the appends
/// of the path loop and compares segment pointers with it. When the buffer
/// moves, the comparisons see a stale pointer: a leading `..` is accepted
/// instead of rejected, and the path offset ends up past the string's end
/// (FINDINGS.md §6). Whether `realloc` moves the block depends on the
/// allocator, so for such URLs git's answer is not a function of the URL;
/// this crate gives the answer git gives when the buffer does not move.
#[doc(hidden)]
pub fn git_may_realloc_in_path(url: &[u8], allow_globs: bool) -> bool {
    normalize_1(cstr(url), allow_globs, true).1
}

fn normalize_1(s: &[u8], allow_globs: bool, simulate: bool) -> (Result<Url, UrlError>, bool) {
    let mut norm = Norm::new(s.len(), simulate);
    let r = normalize_into(s, allow_globs, &mut norm);
    (r, norm.realloc_in_path)
}

fn normalize_into(s: &[u8], allow_globs: bool, norm: &mut Norm) -> Result<Url, UrlError> {
    let scheme_chars = |c: u8| c.is_ascii_alphanumeric() || SCHEME_EXTRA.contains(&c);
    let spanned = s.iter().take_while(|&&c| scheme_chars(c)).count();
    if spanned == 0
        || !at(s, 0).is_ascii_alphabetic()
        || spanned + 3 > s.len()
        || s[spanned] != b':'
        || s[spanned + 1] != b'/'
        || s[spanned + 2] != b'/'
    {
        return Err(UrlError::Scheme);
    }
    for &c in &s[..spanned + 3] {
        norm.ch(c.to_ascii_lowercase());
    }
    let scheme_len = spanned;
    let mut u = spanned + 3;
    let (mut user_off, mut user_len, mut passwd_off, mut passwd_len) = (0, 0, 0, 0);
    let (mut host_off, mut host_len, mut port_off, mut port_len) = (0, 0, 0, 0);

    // user[:password]@
    let at_ptr = s[u..].iter().position(|&c| c == b'@').map(|i| u + i);
    let slash = u + s[u..]
        .iter()
        .position(|c| b"/?#".contains(c))
        .unwrap_or(s.len() - u);
    if let Some(a) = at_ptr.filter(|&a| a < slash) {
        user_off = norm.len();
        if a > u {
            append_escapes(norm, &s[u..a])?;
            let base = scheme_len + 3;
            match norm[base..].iter().position(|&c| c == b':') {
                Some(c) => {
                    passwd_off = base + c + 1;
                    passwd_len = norm.len() - passwd_off;
                    user_len = (passwd_off - 1) - base;
                }
                None => user_len = norm.len() - base,
            }
        }
        norm.ch(b'@');
        u = a + 1;
    }

    // host
    if u >= s.len() || b":/?#".contains(&s[u]) {
        if !norm.starts_with(b"file:") {
            return Err(UrlError::MissingHost);
        }
    } else {
        host_off = norm.len();
    }
    let mut colon = slash;
    if slash > u {
        let mut c = slash - 1;
        while c > u && s[c] != b':' && s[c] != b']' {
            c -= 1;
        }
        if s[c] == b':' {
            colon = c;
            if host_off == 0 && c + 1 != slash {
                return Err(UrlError::FilePort);
            }
        }
    }
    let host_char =
        |c: u8| c.is_ascii_alphanumeric() || HOST_EXTRA.contains(&c) || (allow_globs && c == b'*');
    let spanned = s[u..].iter().take_while(|&&c| host_char(c)).count();
    if spanned < colon - u {
        return Err(UrlError::HostChars);
    }
    for &c in &s[u..colon] {
        norm.ch(c.to_ascii_lowercase());
    }
    u = colon;

    // :port
    if colon < slash {
        u += 1;
        while u < slash && s[u] == b'0' {
            u += 1;
        }
        if u == slash && s[u - 1] == b'0' {
            u -= 1;
        }
        let port = &s[u..slash];
        if port.is_empty()
            || (port == b"80" && norm.starts_with(b"http:"))
            || (port == b"443" && norm.starts_with(b"https:"))
        {
            // the scheme's default
        } else {
            if !port.iter().all(u8::is_ascii_digit) {
                return Err(UrlError::Port);
            }
            let pnum: u32 = if port.len() <= 5 {
                port.iter().fold(0, |n, &d| n * 10 + u32::from(d - b'0'))
            } else {
                0
            };
            if pnum == 0 || pnum > 65535 {
                return Err(UrlError::Port);
            }
            norm.ch(b':');
            port_off = norm.len();
            norm.add(port);
            port_len = port.len();
        }
        u = slash;
    }
    if host_off != 0 {
        host_len = norm.len() - host_off - if port_len != 0 { port_len + 1 } else { 0 };
    }

    // path, resolving dot segments
    let path_off = norm.len();
    norm.in_path = true;
    norm.ch(b'/');
    if at(s, u) == b'/' {
        u += 1;
    }
    loop {
        let seg_start = norm.len();
        let next = u + s[u..]
            .iter()
            .position(|c| b"/?#".contains(c))
            .unwrap_or(s.len() - u);
        append_escapes(norm, &s[u..next])?;
        let mut skip_add_slash = false;
        let seg = &norm[seg_start..];
        if seg == b"." {
            if seg_start == path_off + 1 {
                norm.truncate(norm.len() - 1);
                skip_add_slash = true;
            } else {
                norm.truncate(norm.len() - 2);
            }
        } else if seg == b".." {
            let mut prev = norm.len() - 3;
            if prev == path_off {
                return Err(UrlError::DotDot);
            }
            loop {
                prev -= 1;
                if norm[prev] == b'/' {
                    break;
                }
            }
            if prev == path_off {
                norm.truncate(prev + 1);
                skip_add_slash = true;
            } else {
                norm.truncate(prev);
            }
        }
        u = next;
        if at(s, u) != b'/' {
            break;
        }
        u += 1;
        if !skip_add_slash {
            norm.ch(b'/');
        }
    }
    norm.in_path = false;
    let path_len = norm.len() - path_off;

    // ?query#fragment
    if u < s.len() {
        append_escapes(norm, &s[u..])?;
    }
    Ok(Url {
        url: norm.buf.clone(),
        scheme_len,
        user_off,
        user_len,
        passwd_off,
        passwd_len,
        host_off,
        host_len,
        port_off,
        port_len,
        path_off,
        path_len,
    })
}

/// `match_host`: component by component, a lone `*` matches any one.
fn match_host(url: &Url, pat: &Url) -> bool {
    let mut a = url.host();
    let mut b = pat.host();
    while !a.is_empty() && !b.is_empty() {
        let an = a.iter().position(|&c| c == b'.').unwrap_or(a.len());
        let bn = b.iter().position(|&c| c == b'.').unwrap_or(b.len());
        if !(b[..bn] == *b"*" || a[..an] == b[..bn]) {
            return false;
        }
        a = &a[(an + 1).min(a.len())..];
        b = &b[(bn + 1).min(b.len())..];
    }
    a.is_empty() && b.is_empty()
}

/// `url_match_prefix`: `url` and `prefix` run to the end of their URLs.
fn match_prefix(url: &[u8], prefix: &[u8]) -> usize {
    let mut plen = prefix.len();
    if plen == 0 || (plen == 1 && prefix[0] == b'/') {
        return usize::from(url.is_empty() || url[0] == b'/');
    }
    if prefix[plen - 1] == b'/' {
        plen -= 1;
    }
    if url.len() < plen || url[..plen] != prefix[..plen] {
        return 0;
    }
    if url.len() == plen || url[plen] == b'/' {
        plen + 1
    } else {
        0
    }
}

/// `match_urls`.
fn match_urls(url: &Url, pat: &Url) -> Option<Specificity> {
    if pat.scheme_len != url.scheme_len || url.url[..url.scheme_len] != pat.url[..url.scheme_len] {
        return None;
    }
    let mut user_matched = false;
    if pat.user_off != 0 {
        if url.user_off == 0 || url.user() != pat.user() {
            return None;
        }
        user_matched = true;
    }
    if !match_host(url, pat) {
        return None;
    }
    if pat.port_len != url.port_len
        || url.url[url.port_off..url.port_off + url.port_len]
            != pat.url[pat.port_off..pat.port_off + url.port_len]
    {
        return None;
    }
    let path_len = match_prefix(&url.url[url.path_off..], &pat.url[pat.path_off..]);
    if path_len == 0 {
        return None;
    }
    Some(Specificity {
        host_len: pat.host_len,
        path_len,
        user_matched,
    })
}

/// One answer of [`Config::get_urlmatch`].
#[derive(Clone, Copy, Debug)]
pub struct UrlMatched<'a> {
    /// `section.name` (lower case), as git prints it.
    pub key: &'a [u8],
    /// The entry that won.
    pub entry: &'a Entry,
    /// How it matched (all zero for a plain `section.name` entry).
    pub specificity: Specificity,
}

/// The result of [`Config::get_urlmatch`]: the winning entry per name, in
/// git's output order (sorted by key).
#[derive(Clone, Debug)]
pub struct UrlMatches<'a> {
    found: Vec<(Vec<u8>, &'a Entry, Specificity)>,
}

impl<'a> UrlMatches<'a> {
    /// The winners, sorted by key.
    pub fn iter(&self) -> impl Iterator<Item = UrlMatched<'_>> + '_ {
        self.found.iter().map(|(k, e, s)| UrlMatched {
            key: k,
            entry: e,
            specificity: *s,
        })
    }

    /// The number of names found.
    pub fn len(&self) -> usize {
        self.found.len()
    }

    /// Nothing matched (`git config --get-urlmatch` exits 1).
    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// The winning entry for `name` (lower case, without the section).
    pub fn get(&self, name: &[u8]) -> Option<&'a Entry> {
        self.found
            .iter()
            .find(|(k, _, _)| {
                k.iter()
                    .position(|&c| c == b'.')
                    .is_some_and(|d| &k[d + 1..] == name)
            })
            .map(|(_, e, _)| *e)
    }
}

impl Config {
    /// `git config --get-urlmatch NAME URL`: for `NAME` = `section.key`,
    /// the `section.<url>.key` (or plain `section.key`) entry that matches
    /// `url` best; for `NAME` = `section`, the best entry for every key in
    /// the section.
    ///
    /// ```
    /// let cfg = gitconfig::parse(
    ///     b"[http]\n\tsslVerify = true\n\
    ///       [http \"https://*.corp.example\"]\n\tsslVerify = false\n\
    ///       [http \"https://git.corp.example/public/\"]\n\tsslVerify = true\n",
    /// ).unwrap();
    /// let m = cfg.get_urlmatch("http.sslverify", "https://git.corp.example/team/repo.git").unwrap();
    /// assert_eq!(m.get(b"sslverify").unwrap().value(), Some(&b"false"[..]));
    /// let m = cfg.get_urlmatch("http.sslverify", "https://git.corp.example/public/x").unwrap();
    /// assert_eq!(m.get(b"sslverify").unwrap().value(), Some(&b"true"[..]));
    /// ```
    pub fn get_urlmatch(
        &self,
        name: impl AsRef<[u8]>,
        url: impl AsRef<[u8]>,
    ) -> Result<UrlMatches<'_>, UrlError> {
        let url = Url::parse(url)?;
        let name = cstr(name.as_ref()).to_ascii_lowercase();
        let (section, want) = match name.iter().position(|&c| c == b'.') {
            Some(d) => (&name[..d], Some(&name[d + 1..])),
            None => (&name[..], None),
        };
        // key -> (specificity, entry)
        let mut best: BTreeMap<&[u8], (Specificity, &Entry)> = BTreeMap::new();
        for e in &self.entries {
            let var = &e.key[..];
            if !var.starts_with(section) || var.get(section.len()) != Some(&b'.') {
                continue;
            }
            let mut key = &var[section.len() + 1..];
            let mut spec = Specificity::default();
            if let Some(dot) = key.iter().rposition(|&c| c == b'.') {
                let Ok(pat) = Url::parse_pattern(&key[..dot]) else {
                    continue;
                };
                match match_urls(&url, &pat) {
                    Some(s) => spec = s,
                    None => continue,
                }
                key = &key[dot + 1..];
            }
            if want.is_some_and(|w| w != key) {
                continue;
            }
            match best.get(key) {
                Some((old, _)) if spec < *old => {}
                _ => {
                    best.insert(key, (spec, e));
                }
            }
        }
        let mut found: Vec<(Vec<u8>, &Entry, Specificity)> = best
            .into_iter()
            .map(|(k, (s, e))| {
                let mut full = section.to_vec();
                full.push(b'.');
                full.extend_from_slice(k);
                (full, e, s)
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(UrlMatches { found })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(u: &str) -> Result<alloc::string::String, UrlError> {
        Url::parse(u).map(|x| alloc::string::String::from_utf8(x.as_bytes().to_vec()).unwrap())
    }

    #[test]
    fn normalization() {
        // From git's t0110-urlmatch-normalization.sh.
        assert_eq!(n("HTTP://EXAMPLE.COM/").unwrap(), "http://example.com/");
        assert_eq!(n("http://example.com:80/").unwrap(), "http://example.com/");
        assert_eq!(
            n("https://example.com:0443/").unwrap(),
            "https://example.com/"
        );
        assert_eq!(
            n("http://example.com:008/").unwrap(),
            "http://example.com:8/"
        );
        assert_eq!(n("http://example.com:/").unwrap(), "http://example.com/");
        assert_eq!(n("http://example.com").unwrap(), "http://example.com/");
        assert_eq!(
            n("http://example.com/a/./b/../c").unwrap(),
            "http://example.com/a/c"
        );
        assert_eq!(
            n("http://example.com/%7euser").unwrap(),
            "http://example.com/~user"
        );
        assert_eq!(
            n("http://example.com/%2f").unwrap(),
            "http://example.com/%2F"
        );
        assert_eq!(
            n("http://example.com/ x").unwrap(),
            "http://example.com/%20x"
        );
        assert_eq!(n("http://u%3a:p@h/").unwrap(), "http://u%3A:p@h/");
        assert_eq!(n("file:///x").unwrap(), "file:///x");
        assert_eq!(n("http://h/..").unwrap_err(), UrlError::DotDot);
        assert_eq!(n("http://h:0/").unwrap_err(), UrlError::Port);
        assert_eq!(n("http://h:65536/").unwrap_err(), UrlError::Port);
        assert_eq!(n("http:///").unwrap_err(), UrlError::MissingHost);
        assert_eq!(n("file://h:1/").unwrap(), "file://h:1/");
        assert_eq!(n("file://:1/").unwrap_err(), UrlError::FilePort);
        assert_eq!(n("file://:/x").unwrap(), "file:///x");
        assert_eq!(n("1http://h/").unwrap_err(), UrlError::Scheme);
        assert_eq!(n("http://h/%zz").unwrap_err(), UrlError::Escape);
        assert_eq!(n("http://h*/").unwrap_err(), UrlError::HostChars);
        assert!(Url::parse_pattern("http://*.h/").is_ok());
        let u = Url::parse("https://me:pw@Example.com:8443/a/b?q#f").unwrap();
        assert_eq!(u.user(), Some(&b"me"[..]));
        assert_eq!(u.password(), Some(&b"pw"[..]));
        assert_eq!(u.host(), b"example.com");
        assert_eq!(u.port(), Some(&b"8443"[..]));
        assert_eq!(u.path(), b"/a/b");
    }

    #[test]
    fn realloc_detection() {
        // 16 bytes: a 24-byte buffer; four escaped spaces fill it right
        // before the path's ".." is appended.
        assert!(git_may_realloc_in_path(b"http://    @h/..", false));
        assert!(!git_may_realloc_in_path(b"http://   @h/..", false));
        assert!(!git_may_realloc_in_path(b"http://h/..", false));
        assert!(!git_may_realloc_in_path(
            b"https://example.com/a/b/c?q",
            false
        ));
    }

    #[test]
    fn ranking() {
        let cfg = crate::parse(
            b"[http \"https://example.com\"]\n\tx = host\n\
              [http \"https://example.com/foo\"]\n\tx = path\n\
              [http \"https://user@example.com\"]\n\tx = user\n\
              [http]\n\tx = plain\n",
        )
        .unwrap();
        let get = |u: &str| {
            cfg.get_urlmatch("http.x", u)
                .unwrap()
                .get(b"x")
                .and_then(|e| e.value_str().map(alloc::string::String::from))
        };
        assert_eq!(
            get("https://user@example.com/foo/bar").as_deref(),
            Some("path")
        );
        assert_eq!(
            get("https://user@example.com/other").as_deref(),
            Some("user")
        );
        assert_eq!(get("https://example.com/foobar").as_deref(), Some("host"));
        assert_eq!(get("http://example.com/").as_deref(), Some("plain"));
    }
}
