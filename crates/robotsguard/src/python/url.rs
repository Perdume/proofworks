//! `urllib.parse` as `urllib.robotparser` calls it: `urlsplit`, `urlparse`,
//! their inverses, `quote`, `unquote`, and the netloc checks that make
//! `urlsplit` raise ValueError (brackets, IPv6 syntax from `ipaddress`, NFKC).

use alloc::vec::Vec;

use super::pystr::{self, Errors, PyStr};

/// Why a call raised `ValueError` (the models only report that it did).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueError;

/// The `urlsplit` behaviour of one CPython line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UrlFlavor {
    /// 3.13.18 accepts `[V1.x]` as well as `[v1.x]` (IPvFuture).
    pub ipvfuture_upper: bool,
}

const SCHEME_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-.";

const USES_NETLOC: &[&str] = &[
    "",
    "ftp",
    "http",
    "gopher",
    "nntp",
    "telnet",
    "imap",
    "wais",
    "file",
    "mms",
    "https",
    "shttp",
    "snews",
    "prospero",
    "rtsp",
    "rtsps",
    "rtspu",
    "rsync",
    "svn",
    "svn+ssh",
    "sftp",
    "nfs",
    "git",
    "git+ssh",
    "ws",
    "wss",
    "itms-services",
];

const USES_PARAMS: &[&str] = &[
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu", "sip", "sips", "mms",
    "sftp", "tel",
];

fn in_list(s: &[u32], list: &[&str]) -> bool {
    list.iter().any(|w| s.len() == w.len() && s.iter().zip(w.bytes()).all(|(&c, b)| c == b as u32))
}

/// `urlsplit` components; `None` marks a delimiter that was absent (only the
/// 3.14 private `_urlsplit` distinguishes that from empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    pub scheme: PyStr,
    pub netloc: Option<PyStr>,
    pub path: PyStr,
    pub query: Option<PyStr>,
    pub fragment: Option<PyStr>,
}

/// `urlsplit(url)` (3.12–3.14; `_urlsplit` returns the same values with
/// `None` for missing parts).
pub fn urlsplit(url: &[u32], flavor: UrlFlavor) -> Result<Split, ValueError> {
    // url.lstrip(_WHATWG_C0_CONTROL_OR_SPACE); remove tab, CR, LF.
    let start = url.iter().position(|&c| c > 0x20).unwrap_or(url.len());
    let mut url: PyStr = url[start..].iter().copied().filter(|&c| c != 0x09 && c != 0x0D && c != 0x0A).collect();
    let mut scheme = PyStr::new();
    if let Some(i) = pystr::find_char(&url, ':') {
        if i > 0
            && url[0] < 0x80
            && (url[0] as u8).is_ascii_alphabetic()
            && url[..i].iter().all(|&c| c < 0x80 && SCHEME_CHARS.contains(&(c as u8)))
        {
            scheme = pystr::lower(&url[..i]);
            url = url[i + 1..].to_vec();
        }
    }
    let mut netloc = None;
    if url.len() >= 2 && url[0] == b'/' as u32 && url[1] == b'/' as u32 {
        let delim = url[2..].iter().position(|&c| c == b'/' as u32 || c == b'?' as u32 || c == b'#' as u32);
        let end = delim.map_or(url.len(), |d| d + 2);
        let n = url[2..end].to_vec();
        url = url[end..].to_vec();
        let has_open = pystr::find_char(&n, '[').is_some();
        let has_close = pystr::find_char(&n, ']').is_some();
        if has_open != has_close {
            return Err(ValueError);
        }
        if has_open && has_close {
            check_bracketed_netloc(&n, flavor)?;
        }
        netloc = Some(n);
    }
    let mut fragment = None;
    if let Some(i) = pystr::find_char(&url, '#') {
        fragment = Some(url[i + 1..].to_vec());
        url.truncate(i);
    }
    let mut query = None;
    if let Some(i) = pystr::find_char(&url, '?') {
        query = Some(url[i + 1..].to_vec());
        url.truncate(i);
    }
    if let Some(n) = &netloc {
        check_netloc(n)?;
    }
    Ok(Split { scheme, netloc, path: url, query, fragment })
}

/// `_checknetloc`: non-ASCII netlocs whose NFKC form gains `/?#@:`.
fn check_netloc(netloc: &[u32]) -> Result<(), ValueError> {
    if netloc.iter().all(|&c| c < 0x80) {
        return Ok(());
    }
    if netloc.iter().any(|&c| pystr::nfkc_netloc_bad(c)) {
        return Err(ValueError);
    }
    Ok(())
}

fn rpartition_at(s: &[u32]) -> &[u32] {
    match s.iter().rposition(|&c| c == b'@' as u32) {
        Some(i) => &s[i + 1..],
        None => s,
    }
}

/// `_check_bracketed_netloc` and `_check_bracketed_host`.
fn check_bracketed_netloc(netloc: &[u32], flavor: UrlFlavor) -> Result<(), ValueError> {
    let hp = rpartition_at(netloc);
    let (before, have_open, bracketed) = pystr::partition(hp, '[');
    let hostname = if have_open {
        if !before.is_empty() {
            return Err(ValueError);
        }
        let (host, _, port) = pystr::partition(bracketed, ']');
        if !port.is_empty() && port[0] != b':' as u32 {
            return Err(ValueError);
        }
        host
    } else {
        pystr::partition(hp, ':').0
    };
    let v = hostname.first() == Some(&(b'v' as u32))
        || (flavor.ipvfuture_upper && hostname.first() == Some(&(b'V' as u32)));
    if v {
        // \A[vV][a-fA-F0-9]+\..+\Z  ('.' does not match '\n')
        let rest = &hostname[1..];
        let nhex = rest.iter().take_while(|&&c| c < 0x80 && (c as u8).is_ascii_hexdigit()).count();
        if nhex == 0 || rest.get(nhex) != Some(&(b'.' as u32)) {
            return Err(ValueError);
        }
        let tail = &rest[nhex + 1..];
        if tail.is_empty() || tail.contains(&0x0A) {
            return Err(ValueError);
        }
        return Ok(());
    }
    // ipaddress.ip_address(): an IPv4 address in brackets is an error too.
    if is_ipv6(hostname) { Ok(()) } else { Err(ValueError) }
}

fn is_ipv4(s: &[u32]) -> bool {
    if s.is_empty() || s.contains(&(b'/' as u32)) {
        return false;
    }
    let parts: Vec<&[u32]> = s.split(|&c| c == b'.' as u32).collect();
    parts.len() == 4
        && parts.iter().all(|o| {
            !o.is_empty()
                && o.len() <= 3
                && o.iter().all(|&c| (b'0' as u32..=b'9' as u32).contains(&c))
                && !(o.len() > 1 && o[0] == b'0' as u32)
                && o.iter().fold(0u32, |n, &c| n * 10 + (c - b'0' as u32)) <= 255
        })
}

/// `ipaddress.IPv6Address(s)` accepts `s`.
fn is_ipv6(s: &[u32]) -> bool {
    if s.contains(&(b'/' as u32)) {
        return false;
    }
    let (addr, sep, scope) = pystr::partition(s, '%');
    if sep && (scope.is_empty() || scope.contains(&(b'%' as u32))) {
        return false;
    }
    if addr.is_empty() || addr.len() > 45 {
        return false;
    }
    let mut parts: Vec<PyStr> = addr.split(|&c| c == b':' as u32).map(|p| p.to_vec()).collect();
    if parts.len() < 3 {
        return false;
    }
    if parts.last().is_some_and(|p| p.contains(&(b'.' as u32))) {
        let last = parts.pop().unwrap_or_default();
        if !is_ipv4(&last) {
            return false;
        }
        parts.push(pystr::ascii("0"));
        parts.push(pystr::ascii("0"));
    }
    if parts.len() > 9 {
        return false;
    }
    let mut skip = None;
    for (i, p) in parts.iter().enumerate().take(parts.len() - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return false;
            }
            skip = Some(i);
        }
    }
    let (hi, lo) = if let Some(k) = skip {
        let mut hi = k;
        let mut lo = parts.len() - k - 1;
        if parts[0].is_empty() {
            hi -= 1;
            if hi > 0 {
                return false;
            }
        }
        if parts[parts.len() - 1].is_empty() {
            lo -= 1;
            if lo > 0 {
                return false;
            }
        }
        if 8 < hi + lo + 1 {
            return false;
        }
        (hi, lo)
    } else {
        if parts.len() != 8 || parts[0].is_empty() || parts[7].is_empty() {
            return false;
        }
        (8, 0)
    };
    let hextet =
        |p: &PyStr| !p.is_empty() && p.len() <= 4 && p.iter().all(|&c| c < 0x80 && (c as u8).is_ascii_hexdigit());
    parts[..hi].iter().all(hextet) && parts[parts.len() - lo..].iter().all(hextet)
}

/// `urlunsplit((scheme, netloc, path, query, fragment))`; with
/// `keep_empty` it is 3.14's `_urlunsplit` (a present-but-empty query or
/// fragment keeps its delimiter).
pub fn urlunsplit(
    scheme: &[u32],
    netloc: &[u32],
    path: &[u32],
    query: Option<&[u32]>,
    fragment: Option<&[u32]>,
    keep_empty: bool,
) -> PyStr {
    let mut url: PyStr = path.to_vec();
    let slash2 = url.len() >= 2 && url[0] == b'/' as u32 && url[1] == b'/' as u32;
    if !netloc.is_empty() {
        if !url.is_empty() && url[0] != b'/' as u32 {
            url.insert(0, b'/' as u32);
        }
        let mut u = pystr::ascii("//");
        u.extend_from_slice(netloc);
        u.extend_from_slice(&url);
        url = u;
    } else if slash2
        || (!scheme.is_empty() && in_list(scheme, USES_NETLOC) && (url.is_empty() || url[0] == b'/' as u32))
    {
        let mut u = pystr::ascii("//");
        u.extend_from_slice(&url);
        url = u;
    }
    if !scheme.is_empty() {
        let mut u = scheme.to_vec();
        u.push(b':' as u32);
        u.extend_from_slice(&url);
        url = u;
    }
    if let Some(q) = query {
        if keep_empty || !q.is_empty() {
            url.push(b'?' as u32);
            url.extend_from_slice(q);
        }
    }
    if let Some(f) = fragment {
        if keep_empty || !f.is_empty() {
            url.push(b'#' as u32);
            url.extend_from_slice(f);
        }
    }
    url
}

/// `urlparse(url)`: `urlsplit` plus `;params` of the last path segment for
/// schemes in `uses_params`. Returns (split, params).
pub fn urlparse(url: &[u32], flavor: UrlFlavor) -> Result<(Split, PyStr), ValueError> {
    let mut sp = urlsplit(url, flavor)?;
    let mut params = PyStr::new();
    if in_list(&sp.scheme, USES_PARAMS) && sp.path.contains(&(b';' as u32)) {
        let path = &sp.path;
        let i = if let Some(slash) = path.iter().rposition(|&c| c == b'/' as u32) {
            path[slash..].iter().position(|&c| c == b';' as u32).map(|k| slash + k)
        } else {
            path.iter().position(|&c| c == b';' as u32)
        };
        if let Some(i) = i {
            params = path[i + 1..].to_vec();
            sp.path.truncate(i);
        }
    }
    Ok((sp, params))
}

/// `urlunparse((scheme, netloc, path, params, query, fragment))` (3.12/3.13).
pub fn urlunparse(sp: &Split, params: &[u32]) -> PyStr {
    let mut path = sp.path.clone();
    if !params.is_empty() {
        path.push(b';' as u32);
        path.extend_from_slice(params);
    }
    urlunsplit(
        &sp.scheme,
        sp.netloc.as_deref().unwrap_or(&[]),
        &path,
        sp.query.as_deref(),
        sp.fragment.as_deref(),
        false,
    )
}

fn hexval(c: u32) -> Option<u8> {
    match c {
        0x30..=0x39 => Some((c - 0x30) as u8),
        0x41..=0x46 => Some((c - 0x41 + 10) as u8),
        0x61..=0x66 => Some((c - 0x61 + 10) as u8),
        _ => None,
    }
}

/// `unquote(s, errors=errors)` (UTF-8).
pub fn unquote(s: &[u32], errors: Errors) -> PyStr {
    if !s.contains(&(b'%' as u32)) {
        return s.to_vec();
    }
    let mut out = PyStr::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] >= 0x80 {
            out.push(s[i]);
            i += 1;
            continue;
        }
        // An ASCII run: unquote_to_bytes, then decode.
        let mut j = i;
        while j < s.len() && s[j] < 0x80 {
            j += 1;
        }
        let run = &s[i..j];
        let mut bytes = Vec::with_capacity(run.len());
        let mut k = 0;
        while k < run.len() {
            if run[k] == b'%' as u32 {
                if let (Some(a), Some(b)) =
                    (run.get(k + 1).and_then(|&c| hexval(c)), run.get(k + 2).and_then(|&c| hexval(c)))
                {
                    bytes.push(a * 16 + b);
                    k += 3;
                    continue;
                }
            }
            bytes.push(run[k] as u8);
            k += 1;
        }
        out.extend(pystr::decode_utf8(&bytes, errors).unwrap_or_default());
        i = j;
    }
    out
}

const ALWAYS_SAFE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.-~";

/// `quote(s, safe, errors=errors)`; `None` on UnicodeEncodeError.
pub fn quote(s: &[u32], safe: &[u8], errors: Errors) -> Option<PyStr> {
    if s.is_empty() {
        return Some(PyStr::new());
    }
    let bytes = pystr::encode_utf8(s, errors)?;
    let mut out = PyStr::with_capacity(bytes.len());
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for b in bytes {
        if b < 0x80 && (ALWAYS_SAFE.contains(&b) || safe.contains(&b)) {
            out.push(b as u32);
        } else {
            out.push(b'%' as u32);
            out.push(HEX[(b >> 4) as usize] as u32);
            out.push(HEX[(b & 15) as usize] as u32);
        }
    }
    Some(out)
}

/// robotparser's `normalize(path)`: unquote then quote, both with
/// surrogateescape, `/` safe.
pub fn normalize(s: &[u32]) -> PyStr {
    let u = unquote(s, Errors::SurrogateEscape);
    quote(&u, b"/", Errors::SurrogateEscape).unwrap_or_default()
}

/// `re.sub(r'[^<keep>]+', normalize, s)`: normalize each run of characters
/// outside `keep`.
pub fn normalize_runs(s: &[u32], keep: &[u8]) -> PyStr {
    let is_keep = |c: u32| c < 0x80 && keep.contains(&(c as u8));
    let mut out = PyStr::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if is_keep(s[i]) {
            out.push(s[i]);
            i += 1;
        } else {
            let j = s[i..].iter().position(|&c| is_keep(c)).map_or(s.len(), |p| p + i);
            out.extend(normalize(&s[i..j]));
            i = j;
        }
    }
    out
}

/// robotparser's `normalize_path` / `normalize_uri` (3.13.8+): the path is
/// normalized whole, the query run by run between `=` and `&`.
pub fn normalize_path(s: &[u32]) -> PyStr {
    let (path, sep, query) = pystr::partition(s, '?');
    let mut out = normalize(path);
    if sep {
        out.push(b'?' as u32);
        out.extend(normalize_runs(query, b"=&"));
    }
    out
}

/// robotparser's `normalize_pattern` (3.13.14+): like `normalize_path` but `*`
/// and `$` are kept as they are.
pub fn normalize_pattern(s: &[u32]) -> PyStr {
    let (path, sep, query) = pystr::partition(s, '?');
    let mut out = normalize_runs(path, b"*$");
    if sep {
        out.push(b'?' as u32);
        out.extend(normalize_runs(query, b"=&*$"));
    }
    out
}
