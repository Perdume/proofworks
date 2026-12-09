//! A model of CPython 3.13 `email.message.Message.get_content_type()` and
//! `get_content_charset()` (policy `compat32`): what `http.server`,
//! `http.client`, and other code built on `email.message` see.
//!
//! Input is the header value as Python holds it after the HTTP layer decoded
//! it as ISO-8859-1: one code point per byte. The model is a line-by-line
//! port of `_splitparam`, `_parseparam`, `_get_params_preserve`,
//! `email.utils.decode_params`/`unquote`/`decode_rfc2231` and
//! `get_content_charset`, keeping Python's `str.find`/`str.count` slice index
//! rules. `tests/models.rs` checks it against the real interpreter's output
//! recorded in `tests/data/oracle-record.tsv`.
//!
//! Behaviour that differs from browsers (WHATWG):
//! - it never fails: anything without exactly one `/` before the first `;`
//!   becomes `text/plain` ("fail open"), and anything with one `/` is taken
//!   as is (`text/html garbage`);
//! - `str.strip()` also strips VT, FF, FS..US, NEL and NBSP;
//! - a quote-counting splitter decides where parameters end, so backslashes
//!   in quoted strings move the boundaries;
//! - RFC 2231 parameters are decoded, and a bare `charset=x` before the slash
//!   counts as a charset.

use alloc::vec::Vec;

/// What the model returns for one header value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PyOutcome {
    /// `get_content_type()` and `get_content_charset()`, as ISO-8859-1 bytes.
    Modeled {
        /// Lowercase type; `text/plain` when the value is not `x/y`-shaped.
        content_type: Vec<u8>,
        /// Lowercase charset (always ASCII), or `None`.
        charset: Option<Vec<u8>>,
    },
    /// `get_content_charset()` raises `ValueError` ("embedded null
    /// character"): the RFC 2231 charset name has a NUL, which `%00` in an
    /// ASCII-only header produces. Only `LookupError` and `UnicodeError` are
    /// caught there, so the caller gets the exception.
    RaisesValueError {
        /// `get_content_type()`, which still works.
        content_type: Vec<u8>,
    },
    /// An RFC 2231 charset parameter names one of the 32 "opaque" Python
    /// codecs (UTF-7, UTF-16/32, EBCDIC, ISO-2022, escape codecs, ...),
    /// which can turn ASCII into other text: `charset*=utf-7''+AGc-bk`
    /// reads as `gbk`. Their decoding is not modeled.
    Unmodeled,
}

impl PyOutcome {
    /// The content type, when modeled.
    pub fn content_type(&self) -> Option<&[u8]> {
        match self {
            PyOutcome::Modeled { content_type, .. } | PyOutcome::RaisesValueError { content_type } => Some(content_type),
            PyOutcome::Unmodeled => None,
        }
    }

    /// The charset, when modeled.
    pub fn charset(&self) -> Option<&[u8]> {
        match self {
            PyOutcome::Modeled { charset, .. } => charset.as_deref(),
            PyOutcome::RaisesValueError { .. } | PyOutcome::Unmodeled => None,
        }
    }
}

/// `str.isspace()` for code points up to U+00FF.
fn is_space(c: u8) -> bool {
    matches!(c, 0x09..=0x0D | 0x1C..=0x20 | 0x85 | 0xA0)
}

fn strip(s: &[u8]) -> &[u8] {
    rstrip(lstrip(s))
}

fn lstrip(s: &[u8]) -> &[u8] {
    let n = s.iter().position(|&c| !is_space(c)).unwrap_or(s.len());
    &s[n..]
}

fn rstrip(s: &[u8]) -> &[u8] {
    let n = s.iter().rposition(|&c| !is_space(c)).map_or(0, |i| i + 1);
    &s[..n]
}

/// `str.lower()` for code points up to U+00FF.
fn lower(s: &[u8]) -> Vec<u8> {
    s.iter().map(|&c| if c.is_ascii_uppercase() || ((0xC0..=0xDE).contains(&c) && c != 0xD7) { c + 0x20 } else { c }).collect()
}

/// CPython's slice index adjustment for `find`/`count`.
fn adjust(len: usize, start: isize, end: isize) -> (isize, isize) {
    let len = len as isize;
    let mut end = end;
    if end > len {
        end = len;
    } else if end < 0 {
        end += len;
        if end < 0 {
            end = 0;
        }
    }
    let mut start = start;
    if start < 0 {
        start += len;
        if start < 0 {
            start = 0;
        }
    }
    (start, end)
}

/// `s.find(sub, start, end)` for a one-character `sub`.
fn find(s: &[u8], c: u8, start: isize, end: isize) -> isize {
    let (start, end) = adjust(s.len(), start, end);
    if start > s.len() as isize || end <= start {
        return -1;
    }
    match s[start as usize..end as usize].iter().position(|&x| x == c) {
        Some(i) => start + i as isize,
        None => -1,
    }
}

/// `s.count(sub, start, end)`, non-overlapping.
fn count(s: &[u8], sub: &[u8], start: isize, end: isize) -> isize {
    let (start, end) = adjust(s.len(), start, end);
    if start > s.len() as isize || end <= start {
        return 0;
    }
    let hay = &s[start as usize..end as usize];
    let mut n = 0;
    let mut i = 0;
    while i + sub.len() <= hay.len() {
        if &hay[i..i + sub.len()] == sub {
            n += 1;
            i += sub.len();
        } else {
            i += 1;
        }
    }
    n
}

/// `email.message._parseparam`.
fn parse_param(value: &[u8]) -> Vec<Vec<u8>> {
    let mut s = Vec::with_capacity(value.len() + 1);
    s.push(b';');
    s.extend_from_slice(value);
    let len = s.len() as isize;
    let mut plist = Vec::new();
    let mut start: isize = 0;
    while find(&s, b';', start, len) == start {
        start += 1;
        let mut end = find(&s, b';', start, len);
        let mut ind = start;
        let mut diff: isize = 0;
        while end > 0 {
            diff += count(&s, b"\"", ind, end) - count(&s, b"\\\"", ind, end);
            if diff.rem_euclid(2) == 0 {
                break;
            }
            // `end, ind = ind, s.find(';', end + 1)`
            let next = find(&s, b';', end + 1, len);
            end = ind;
            ind = next;
        }
        if end < 0 {
            end = len;
        }
        // Slices below use Python semantics: `s[a:b]` with b < a is empty.
        let slice = |a: isize, b: isize| -> &[u8] {
            let (a, b) = (a.clamp(0, len) as usize, b.clamp(0, len) as usize);
            if b <= a { &[] } else { &s[a..b] }
        };
        let i = find(&s, b'=', start, end);
        let f: Vec<u8> = if i == -1 {
            slice(start, end).to_vec()
        } else {
            let mut f = lower(rstrip(slice(start, i)));
            f.push(b'=');
            f.extend_from_slice(lstrip(slice(i + 1, end)));
            f
        };
        plist.push(strip(&f).to_vec());
        start = end;
    }
    plist
}

/// `email.utils.unquote`.
fn unquote(s: &[u8]) -> Vec<u8> {
    if s.len() > 1 {
        if s[0] == b'"' && s[s.len() - 1] == b'"' {
            let inner = replace(&s[1..s.len() - 1], b"\\\\", b"\\");
            return replace(&inner, b"\\\"", b"\"");
        }
        if s[0] == b'<' && s[s.len() - 1] == b'>' {
            return s[1..s.len() - 1].to_vec();
        }
    }
    s.to_vec()
}

/// `email.utils.quote`.
fn quote(s: &[u8]) -> Vec<u8> {
    let t = replace(s, b"\\", b"\\\\");
    replace(&t, b"\"", b"\\\"")
}

/// `str.replace(old, new)`, left to right, non-overlapping.
fn replace(s: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(old) {
            out.extend_from_slice(new);
            i += old.len();
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

fn wrap_quotes(s: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(s.len() + 2);
    v.push(b'"');
    v.extend_from_slice(s);
    v.push(b'"');
    v
}

/// A parameter value as `decode_params` leaves it.
#[derive(Clone, Debug)]
enum Val {
    Str(Vec<u8>),
    /// RFC 2231 `(charset, language, value)`.
    Tuple(Option<Vec<u8>>, Option<Vec<u8>>, Vec<u8>),
}

/// `rfc2231_continuation.match(name)`: `^(\w+)\*((\d+)\*?)?$` (re.ASCII).
/// Returns (base name, number as normalized decimal digits).
fn match_continuation(name: &[u8]) -> Option<(&[u8], Option<Vec<u8>>)> {
    let star = name.iter().position(|&c| c == b'*')?;
    let base = &name[..star];
    if base.is_empty() || !base.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_') {
        return None;
    }
    let rest = &name[star + 1..];
    if rest.is_empty() {
        return Some((base, None));
    }
    let digits = rest.strip_suffix(b"*").unwrap_or(rest);
    if digits.is_empty() || !digits.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // int(num): drop leading zeros.
    let nz = digits.iter().position(|&c| c != b'0').unwrap_or(digits.len());
    let num = if nz == digits.len() { b"0".to_vec() } else { digits[nz..].to_vec() };
    Some((base, Some(num)))
}

/// Compare normalized decimal digit strings numerically.
fn num_cmp(a: &[u8], b: &[u8]) -> core::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// `urllib.parse.unquote(s, encoding="latin-1")`: `%XX` to the code point XX.
fn percent_unquote_latin1(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' && i + 2 < s.len() && s[i + 1].is_ascii_hexdigit() && s[i + 2].is_ascii_hexdigit() {
            let h = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(h(s[i + 1]) << 4 | h(s[i + 2]));
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// `email.utils.decode_rfc2231`: `s.split("'", 2)`.
fn decode_rfc2231(s: &[u8]) -> Val {
    let Some(a) = s.iter().position(|&c| c == b'\'') else { return Val::Tuple(None, None, wrap_quotes(s)) };
    let Some(b) = s[a + 1..].iter().position(|&c| c == b'\'').map(|j| a + 1 + j) else {
        return Val::Tuple(None, None, wrap_quotes(s));
    };
    Val::Tuple(Some(s[..a].to_vec()), Some(s[a + 1..b].to_vec()), wrap_quotes(&s[b + 1..]))
}

/// One RFC 2231 piece: (number, value, `%`-encoded).
type Continuation = (Option<Vec<u8>>, Vec<u8>, bool);

/// `Message._get_params_preserve` (with `decode_params`).
fn get_params_preserve(value: &[u8]) -> Vec<(Vec<u8>, Val)> {
    let mut params: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    for p in parse_param(value) {
        match p.iter().position(|&c| c == b'=') {
            Some(i) => params.push((strip(&p[..i]).to_vec(), strip(&p[i + 1..]).to_vec())),
            None => params.push((strip(&p).to_vec(), Vec::new())),
        }
    }
    // decode_params
    let mut out: Vec<(Vec<u8>, Val)> = Vec::new();
    let mut it = params.into_iter();
    if let Some((n, v)) = it.next() {
        out.push((n, Val::Str(v)));
    }
    // name -> [(num, value, encoded)], in first-seen order.
    let mut rfc: Vec<(Vec<u8>, Vec<Continuation>)> = Vec::new();
    for (name, value) in it {
        let encoded = name.last() == Some(&b'*');
        let value = unquote(&value);
        match match_continuation(&name) {
            Some((base, num)) => match rfc.iter_mut().find(|(n, _)| n == base) {
                Some((_, list)) => list.push((num, value, encoded)),
                None => rfc.push((base.to_vec(), alloc::vec![(num, value, encoded)])),
            },
            None => out.push((name, Val::Str(wrap_quotes(&quote(&value))))),
        }
    }
    for (name, conts) in rfc {
        let has_zero = conts.iter().any(|(n, _, _)| n.as_deref() == Some(b"0"));
        let mut conts: Vec<(Vec<u8>, Vec<u8>, bool)> = if has_zero {
            conts.into_iter().filter_map(|(n, v, e)| n.map(|n| (n, v, e))).collect()
        } else {
            conts.into_iter().map(|(n, v, e)| (n.unwrap_or_else(|| b"0".to_vec()), v, e)).collect()
        };
        conts.sort_by(|a, b| num_cmp(&a.0, &b.0)); // stable, like list.sort
        let mut joined = Vec::new();
        let mut extended = false;
        for (_, s, encoded) in conts {
            if encoded {
                joined.extend_from_slice(&percent_unquote_latin1(&s));
                extended = true;
            } else {
                joined.extend_from_slice(&s);
            }
        }
        let q = quote(&joined);
        if extended {
            out.push((name, decode_rfc2231(&q)));
        } else {
            out.push((name, Val::Str(wrap_quotes(&q))));
        }
    }
    out
}

#[path = "python_codecs.rs"]
mod codecs;

/// CPython's `_Py_normalize_encoding` (run on the UTF-8 bytes of the name):
/// ASCII alphanumerics and `.` are kept, lowercased; every run of other
/// bytes, non-ASCII included, becomes one `_` between kept characters.
fn normalize_encoding(name: &[u8]) -> Vec<u8> {
    let mut norm = Vec::new();
    let mut punct = false;
    for &c in name {
        if c.is_ascii_alphanumeric() || c == b'.' {
            if punct && !norm.is_empty() {
                norm.push(b'_');
            }
            punct = false;
            norm.push(c.to_ascii_lowercase());
        } else {
            punct = true;
        }
    }
    norm
}

/// Whether `str(raw, name)` reaches a codec that is "opaque" (ASCII does
/// not decode to itself, or non-ASCII can decode to ASCII), following
/// `encodings.search_function`. Every other name - transparent codecs,
/// non-text codecs and unknown names (`LookupError`) - leaves
/// get_content_charset with "the text if it is ASCII". `name` is a Python
/// str of code points up to U+00FF with no NUL.
fn reaches_opaque_codec(name: &[u8]) -> bool {
    // The C side sees the name as UTF-8: code points >= U+0080 are 2 bytes,
    // all non-alphanumeric, so they act as separators either way.
    let norm = normalize_encoding(name);
    fn as_str(b: &[u8]) -> &str {
        core::str::from_utf8(b).unwrap_or("")
    }
    let dotted: Vec<u8> = norm.iter().map(|&c| if c == b'.' { b'_' } else { c }).collect();
    let aliased = [as_str(&norm), as_str(&dotted)].into_iter().find(|n| codecs::ALL_ALIASES.binary_search(n).is_ok());
    if let Some(a) = aliased {
        // Every alias in the table points at an importable codec module.
        return codecs::OPAQUE_ALIASES.binary_search(&a).is_ok();
    }
    let n = as_str(&norm);
    if n.is_empty() || n.contains('.') {
        return false; // LookupError
    }
    codecs::ALL_MODULES.binary_search(&n).is_ok() && codecs::OPAQUE_MODULES.binary_search(&n).is_ok()
}

/// `Message.get_content_type()` and `get_content_charset()` for a message
/// whose only `Content-Type` header has this value (ISO-8859-1 code points).
pub fn content_type(value: &[u8]) -> PyOutcome {
    // get_content_type: _splitparam(value)[0].lower(), one "/" or text/plain.
    let head = match value.iter().position(|&c| c == b';') {
        Some(i) => &value[..i],
        None => value,
    };
    let ctype = lower(strip(head));
    let content_type = if ctype.iter().filter(|&&c| c == b'/').count() == 1 { ctype } else { b"text/plain".to_vec() };

    // get_param('charset'): first parameter whose lowercased name is "charset".
    let params = get_params_preserve(value);
    let found = params.into_iter().find(|(k, _)| lower(k) == b"charset").map(|(_, v)| v);
    let charset: Option<Vec<u8>> = match found {
        None => None,
        Some(Val::Str(v)) => Some(unquote(&v)),
        Some(Val::Tuple(cs, _lang, text)) => {
            let text = unquote(&text);
            let pcharset = match cs {
                Some(c) if !c.is_empty() => c,
                _ => b"us-ascii".to_vec(),
            };
            if pcharset.contains(&0) {
                return PyOutcome::RaisesValueError { content_type };
            }
            if reaches_opaque_codec(&pcharset) {
                return PyOutcome::Unmodeled;
            }
            // Decoding gives back ASCII text unchanged, and text with a
            // byte >= 0x80 either fails (raw text kept) or decodes to
            // non-ASCII; either way the ASCII check below decides on `text`.
            Some(text)
        }
    };
    // "charset characters must be in us-ascii range"; then lower().
    let charset = charset.filter(|c| c.is_ascii()).map(|c| c.to_ascii_lowercase());
    PyOutcome::Modeled { content_type, charset }
}
