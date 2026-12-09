//! Executable models of backend data: URL parsers.
//!
//! Each model reproduces what one real implementation returns for a data:
//! URL string: whether it loads, the type string an application reads, and
//! the body bytes. They are written from the implementations' source and
//! checked result for result against the real implementations
//! (`tests/models.rs` over `tests/data/oracle-record.json`; `make verify-full`
//! re-runs the implementations themselves).

use alloc::string::String;
use alloc::vec::Vec;

use crate::base64 as b64;
use crate::mime::MimeType;
use crate::percent::{self, hex_val};
use crate::url::{self, Url};

/// A backend data: URL parser that this crate models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Backend {
    /// CPython 3.13 `urllib.request` (`urlopen`, `DataHandler`, RFC 2397);
    /// the type is `response.headers.get_content_type()`.
    PythonUrllib,
    /// PHP 8.3 `data:` stream wrapper (`fopen`, `file_get_contents`); the
    /// type is `stream_get_meta_data()["mediatype"]`, absent for `data:,x`.
    PhpDataWrapper,
    /// axios 1.22 in Node.js (http adapter, `fromDataURI`); the type is the
    /// `Blob` type of `responseType: "blob"`.
    Axios,
    /// node-fetch 3.3 (`data-uri-to-buffer` 4); the type is the
    /// `Content-Type` response header.
    NodeFetch,
    /// The Rust `data-url` crate 0.3 (rust-url); the type is `mime_type()`.
    RustDataUrl,
}

impl Backend {
    pub const ALL: [Backend; 5] = [Backend::PythonUrllib, Backend::PhpDataWrapper, Backend::Axios, Backend::NodeFetch, Backend::RustDataUrl];

    /// The name used in the oracle record and in reports.
    pub const fn name(self) -> &'static str {
        match self {
            Backend::PythonUrllib => "python-urllib",
            Backend::PhpDataWrapper => "php-data-wrapper",
            Backend::Axios => "axios",
            Backend::NodeFetch => "node-fetch",
            Backend::RustDataUrl => "rust-data-url",
        }
    }

    /// The implementation version the model was checked against.
    pub const fn checked_version(self) -> &'static str {
        match self {
            Backend::PythonUrllib => "CPython 3.13.18",
            Backend::PhpDataWrapper => "PHP 8.3.6",
            Backend::Axios => "axios 1.22.0",
            Backend::NodeFetch => "node-fetch 3.3.2 (data-uri-to-buffer 4.0.1)",
            Backend::RustDataUrl => "data-url 0.3.2",
        }
    }

    /// Decode `input` the way this backend does.
    pub fn decode(self, input: &str) -> Result<Decoded, &'static str> {
        match self {
            Backend::PythonUrllib => python(input),
            Backend::PhpDataWrapper => php(input),
            Backend::Axios => axios(input),
            Backend::NodeFetch => node_fetch(input),
            Backend::RustDataUrl => rust_data_url(input),
        }
    }
}

/// What a backend returns for a data: URL it loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The type string the application reads (see [`Backend`]); `None` when
    /// the backend reports no type.
    pub type_: Option<String>,
    /// The body bytes.
    pub body: Vec<u8>,
    /// Python only: the raw `Content-Type` header next to `get_content_type()`.
    pub raw_type: Option<String>,
}

impl Decoded {
    /// `type/subtype` in lower case as an application would compare it:
    /// the type string up to `;`, HTTP whitespace trimmed. `None` when empty.
    pub fn essence(&self) -> Option<String> {
        let t = self.type_.as_deref()?;
        let e = t.split(';').next().unwrap_or("").trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
        (!e.is_empty()).then(|| e.to_ascii_lowercase())
    }
}

// ---------------------------------------------------------------------------
// CPython urllib.request

/// `str.isspace()`: Unicode White_Space plus U+001C..U+001F.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn python(input: &str) -> Result<Decoded, &'static str> {
    // Request.full_url = unwrap(url), then _splittag.
    let mut s = input.trim_matches(py_space);
    if s.len() >= 2 && s.starts_with('<') && s.ends_with('>') {
        s = s[1..s.len() - 1].trim_matches(py_space);
    }
    if let Some(rest) = s.strip_prefix("URL:") {
        s = rest.trim_matches(py_space);
    }
    let (base, frag) = match s.rfind('#') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    // _splittype: '([^/:]+):(.*)' on the URL without its fragment.
    let colon = base.find(':').ok_or("unknown url type")?;
    let scheme = &base[..colon];
    if scheme.is_empty() || scheme.contains('/') {
        return Err("unknown url type");
    }
    if scheme.to_lowercase() != "data" {
        return Err("unknown url type");
    }
    // DataHandler reads req.full_url: the fragment comes back if non-empty.
    let mut full = String::from(base);
    if !frag.is_empty() {
        full.push('#');
        full.push_str(frag);
    }
    // Request.__init__ -> request_host -> urlparse(full_url) can raise.
    if !py_urlsplit_ok(&full) {
        return Err("ValueError: Invalid IPv6 URL");
    }
    let data = &full[full.find(':').unwrap() + 1..];
    let comma = data.find(',').ok_or("ValueError")?;
    let mut mediatype = &data[..comma];
    if mediatype.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return Err("ValueError");
    }
    let mut body = percent::decode(&data.as_bytes()[comma + 1..]);
    if let Some(m) = mediatype.strip_suffix(";base64") {
        body = py_a2b_base64(&body).ok_or("binascii.Error")?;
        mediatype = m;
    }
    if mediatype.is_empty() {
        mediatype = "text/plain;charset=US-ASCII";
    }
    // email.message_from_string("Content-type: %s\n"): the compat32 header
    // value is lstrip(' \t').
    let raw = mediatype.trim_start_matches([' ', '\t']);
    let ctype = raw.split(';').next().unwrap().trim_matches(py_space).to_lowercase();
    let essence = if ctype.matches('/').count() == 1 { ctype } else { String::from("text/plain") };
    Ok(Decoded { type_: Some(essence), body, raw_type: Some(raw.into()) })
}

/// Whether `urllib.parse.urlsplit(url)` returns rather than raising
/// ValueError: bracket checks on the netloc and the NFKC netloc check.
fn py_urlsplit_ok(url: &str) -> bool {
    let url: String = url.trim_start_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\r' | '\n')).collect();
    let mut rest = url.as_str();
    if let Some(i) = rest.find(':') {
        let scheme = &rest[..i];
        if i > 0 && scheme.as_bytes()[0].is_ascii_alphabetic() && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
            rest = &rest[i + 1..];
        }
    }
    let Some(after) = rest.strip_prefix("//") else { return true };
    let netloc = &after[..after.find(['/', '?', '#']).unwrap_or(after.len())];
    let (open, close) = (netloc.contains('['), netloc.contains(']'));
    if open != close {
        return false;
    }
    if open {
        let hp = netloc.rsplit('@').next().unwrap();
        let hostname = match hp.split_once('[') {
            Some((before, bracketed)) => {
                if !before.is_empty() {
                    return false;
                }
                let (h, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
                if !port.is_empty() && !port.starts_with(':') {
                    return false;
                }
                h
            }
            None => hp.split_once(':').map_or(hp, |(h, _)| h),
        };
        let ok = if hostname.starts_with(['v', 'V']) {
            // \A[vV][a-fA-F0-9]+\..+\Z
            let r = &hostname[1..];
            let hex = r.bytes().take_while(u8::is_ascii_hexdigit).count();
            hex > 0 && r.as_bytes().get(hex) == Some(&b'.') && r.len() > hex + 1
        } else {
            py_ipv6(hostname)
        };
        if !ok {
            return false;
        }
    }
    // _checknetloc: characters whose NFKC form holds '/', '?', '#', '@' or ':'
    // (Unicode 15.1, the 19 code points of CPython 3.13's unicodedata).
    const NFKC_DELIMS: [u32; 19] = [
        0x2047, 0x2048, 0x2049, 0x2100, 0x2101, 0x2105, 0x2106, 0x2A74, 0xFE13, 0xFE16, 0xFE55, 0xFE56, 0xFE5F, 0xFE6B, 0xFF03, 0xFF0F, 0xFF1A, 0xFF1F, 0xFF20,
    ];
    !netloc.chars().any(|c| NFKC_DELIMS.contains(&(c as u32)))
}

/// `ipaddress.IPv4Address(s)` succeeds.
fn py_ipv4(s: &str) -> bool {
    let octets: Vec<&str> = s.split('.').collect();
    octets.len() == 4
        && octets.iter().all(|o| {
            !o.is_empty() && o.len() <= 3 && o.bytes().all(|b| b.is_ascii_digit()) && !(o.len() > 1 && o.starts_with('0')) && o.parse::<u32>().unwrap() <= 255
        })
}

/// `ipaddress.ip_address(s)` returns an IPv6Address.
fn py_ipv6(s: &str) -> bool {
    if s.contains('/') || py_ipv4(s) {
        return false;
    }
    let s = match s.split_once('%') {
        Some((a, scope)) => {
            if scope.is_empty() || scope.contains('%') {
                return false;
            }
            a
        }
        None => s,
    };
    if s.is_empty() || s.chars().count() > 45 {
        return false;
    }
    let mut parts: Vec<String> = s.splitn(10, ':').map(String::from).collect();
    if parts.len() < 3 {
        return false;
    }
    if parts.last().unwrap().contains('.') {
        let v4 = parts.pop().unwrap();
        if !py_ipv4(&v4) {
            return false;
        }
        parts.push(String::from("0"));
        parts.push(String::from("0"));
    }
    if parts.len() > 9 {
        return false;
    }
    let n = parts.len();
    let mut skip = None;
    for (i, p) in parts.iter().enumerate().take(n - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return false;
            }
            skip = Some(i);
        }
    }
    let (hi, lo) = match skip {
        Some(k) => {
            let (mut hi, mut lo) = (k, n - k - 1);
            if parts[0].is_empty() {
                hi -= 1;
                if hi != 0 {
                    return false;
                }
            }
            if parts[n - 1].is_empty() {
                lo -= 1;
                if lo != 0 {
                    return false;
                }
            }
            if 8 < hi + lo + 1 {
                return false;
            }
            (hi, lo)
        }
        None => {
            if n != 8 || parts[0].is_empty() || parts[n - 1].is_empty() {
                return false;
            }
            (n, 0)
        }
    };
    let hextet = |h: &str| !h.is_empty() && h.len() <= 4 && h.bytes().all(|b| b.is_ascii_hexdigit());
    let first = if skip.is_some() && parts[0].is_empty() { 1 } else { 0 };
    parts[first..first + hi].iter().all(|h| hextet(h)) && parts[n - lo..].iter().all(|h| hextet(h))
}

/// `binascii.a2b_base64(data, strict_mode=False)` as of CPython 3.13.18:
/// `=` and non-alphabet bytes are skipped anywhere; the end needs a whole
/// quad, or enough `=` since the last data character to complete one.
fn py_a2b_base64(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let (mut quad_pos, mut leftchar, mut pads) = (0u32, 0u8, 0u32);
    for &c in data {
        if c == b'=' {
            pads += 1;
            continue;
        }
        let Some(v) = b64::value(c) else { continue };
        pads = 0;
        match quad_pos {
            0 => {
                quad_pos = 1;
                leftchar = v;
            }
            1 => {
                quad_pos = 2;
                out.push(leftchar << 2 | v >> 4);
                leftchar = v & 0x0f;
            }
            2 => {
                quad_pos = 3;
                out.push(leftchar << 4 | v >> 2);
                leftchar = v & 0x03;
            }
            _ => {
                quad_pos = 0;
                out.push(leftchar << 6 | v);
                leftchar = 0;
            }
        }
    }
    if quad_pos == 1 || (quad_pos != 0 && quad_pos + pads < 4) {
        return None;
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// PHP data: stream wrapper

fn php(input: &str) -> Result<Decoded, &'static str> {
    let b = input.as_bytes();
    if !b.starts_with(b"data:") {
        return Err("not a data: URL for PHP");
    }
    if b.contains(&0) {
        return Err("ValueError: path must not contain any null bytes");
    }
    let mut path = &b[5..];
    if path.starts_with(b"//") {
        path = &path[2..];
    }
    let comma = path.iter().position(|&c| c == b',').ok_or("rfc2397: no comma in URL")?;
    let mut mediatype: Option<&[u8]> = None;
    let mut base64 = false;
    if comma != 0 {
        let find = |from: usize, len: usize, c: u8| path[from..from + len].iter().position(|&x| x == c).map(|i| from + i);
        let mut pos = 0usize;
        let mut mlen = comma;
        let mut semi = find(0, mlen, b';');
        let sep = find(0, mlen, b'/');
        if semi.is_none() && sep.is_none() {
            return Err("rfc2397: illegal media type");
        }
        match (semi, sep) {
            (None, _) => {
                mediatype = Some(&path[..mlen]);
                mlen = 0;
            }
            (Some(se), Some(sp)) if sp < se => {
                mediatype = Some(&path[..se]);
                mlen -= se;
                pos = se;
            }
            (Some(se), _) => {
                if se != 0 || mlen != 7 || &path[..7] != b";base64" {
                    return Err("rfc2397: illegal media type");
                }
            }
        }
        while semi.is_some() && semi == Some(pos) {
            pos += 1;
            mlen -= 1;
            let sep = find(pos, mlen, b'=');
            semi = find(pos, mlen, b';');
            let base64_branch = match (sep, semi) {
                (None, _) => true,
                (Some(sp), Some(se)) => se < sp,
                _ => false,
            };
            if base64_branch {
                if mlen != 6 || &path[pos..pos + 6] != b"base64" {
                    return Err("rfc2397: illegal parameter");
                }
                base64 = true;
                mlen -= 6;
                break;
            }
            let sp = sep.unwrap();
            let plen = sp - pos;
            let vlen = match semi {
                Some(se) => se - sp,
                None => mlen - plen,
            } - 1;
            let step = plen + vlen + 1;
            mlen -= step;
            pos += step;
        }
        if mlen != 0 {
            return Err("rfc2397: illegal URL");
        }
    }
    let data = &path[comma + 1..];
    let body = if base64 { php_base64_strict(data).ok_or("rfc2397: unable to decode")? } else { php_url_decode(data) };
    let type_ = mediatype.map(|m| String::from_utf8_lossy(m).into_owned());
    Ok(Decoded { type_, body, raw_type: None })
}

/// `php_base64_decode_ex(str, len, strict = 1)`.
fn php_base64_strict(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let (mut i, mut padding) = (0usize, 0usize);
    let mut cur = 0u8;
    for &c in data {
        if c == b'=' {
            padding += 1;
            continue;
        }
        if matches!(c, b'\t' | b'\n' | b'\r' | b' ') {
            continue;
        }
        let v = b64::value(c)?;
        if padding > 0 {
            return None;
        }
        match i % 4 {
            0 => cur = v << 2,
            1 => {
                out.push(cur | v >> 4);
                cur = (v & 0x0f) << 4;
            }
            2 => {
                out.push(cur | v >> 2);
                cur = (v & 0x03) << 6;
            }
            _ => out.push(cur | v),
        }
        i += 1;
    }
    if i % 4 == 1 {
        return None;
    }
    if padding > 0 && (padding > 2 || (i + padding) % 4 != 0) {
        return None;
    }
    Some(out)
}

/// `php_url_decode`: `+` is a space, `%XX` a byte.
fn php_url_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        if c == b'+' {
            out.push(b' ');
        } else if c == b'%' && i + 2 < data.len() && hex_val(data[i + 1]).is_some() && hex_val(data[i + 2]).is_some() {
            out.push(hex_val(data[i + 1]).unwrap() << 4 | hex_val(data[i + 2]).unwrap());
            i += 2;
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Node.js helpers: JavaScript strings are UTF-16 code unit sequences.

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Node's legacy base64 decoder (`nbytes::Base64Decode`), which accepts both
/// alphabets, skips other characters, and stops at `=`. Characters are read
/// as their low byte. `Buffer.from(str, "base64")` uses it whenever the input
/// is not valid forgiving-base64, and agrees with the forgiving decoder when
/// it is.
fn node_base64(src: &[u16]) -> Vec<u8> {
    fn unb(c: u16) -> u8 {
        match c as u8 {
            b'-' => 62,
            b'_' => 63,
            x => b64::value(x).unwrap_or(0xFF),
        }
    }
    let srclen = src.len();
    // Buffer.from: pool path writes into string.length * 4 bytes; longer
    // strings are sized by base64ByteLength.
    let dstlen = if srclen * 4 < 4096 {
        srclen * 4
    } else {
        let mut n = srclen;
        if n > 0 && src[n - 1] == b'=' as u16 {
            n -= 1;
        }
        if n > 1 && src[n - 1] == b'=' as u16 {
            n -= 1;
        }
        (n * 3) >> 2
    };
    let decoded_size = {
        let mut size = srclen;
        if size < 2 {
            0
        } else {
            if src[size - 1] == b'=' as u16 {
                size -= 1;
                if src[size - 1] == b'=' as u16 {
                    size -= 1;
                }
            }
            if size > 1 { (size / 4) * 3 + (size % 4).div_ceil(2) } else { 0 }
        }
    };
    let mut dst: Vec<u8> = Vec::new();
    let mut i = 0usize;
    // One slow group; returns false to stop decoding.
    let slow = |dst: &mut Vec<u8>, i: &mut usize| -> bool {
        let mut hi;
        let mut lo = 0u8;
        let take = |i: &mut usize, lo: &mut u8| -> bool {
            loop {
                let c = src[*i];
                *lo = unb(c);
                *i += 1;
                if *lo < 64 {
                    return true;
                }
                if c == b'=' as u16 || *i >= srclen {
                    return false;
                }
            }
        };
        if !take(i, &mut lo) || *i >= srclen || dst.len() >= dstlen {
            return false;
        }
        hi = lo;
        if !take(i, &mut lo) {
            return false;
        }
        dst.push((hi & 0x3F) << 2 | (lo & 0x30) >> 4);
        if *i >= srclen || dst.len() >= dstlen {
            return false;
        }
        hi = lo;
        if !take(i, &mut lo) {
            return false;
        }
        dst.push((hi & 0x0F) << 4 | (lo & 0x3C) >> 2);
        if *i >= srclen || dst.len() >= dstlen {
            return false;
        }
        hi = lo;
        if !take(i, &mut lo) {
            return false;
        }
        dst.push((hi & 0x03) << 6 | (lo & 0x3F));
        if *i >= srclen || dst.len() >= dstlen {
            return false;
        }
        true
    };
    let available = dstlen.min(decoded_size);
    let max_k = available / 3 * 3;
    let mut max_i = srclen / 4 * 4;
    while i < max_i && dst.len() < max_k {
        let t = [unb(src[i]), unb(src[i + 1]), unb(src[i + 2]), unb(src[i + 3])];
        if t.iter().any(|&x| x >= 64) {
            if !slow(&mut dst, &mut i) {
                return dst;
            }
            max_i = i + (srclen - i) / 4 * 4;
        } else {
            dst.push(t[0] << 2 | t[1] >> 4);
            dst.push(t[1] << 4 | t[2] >> 2);
            dst.push(t[2] << 6 | t[3]);
            i += 4;
        }
    }
    if i < srclen && dst.len() < dstlen {
        slow(&mut dst, &mut i);
    }
    dst
}

/// `decodeURIComponent`: every `%` must start `%XX`, and escaped bytes must
/// form valid UTF-8 code points. Returns the UTF-8 bytes of the result.
fn decode_uri_component(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let byte_at = |i: usize| -> Option<u8> {
        if b.get(i) != Some(&b'%') {
            return None;
        }
        Some(hex_val(*b.get(i + 1)?)? << 4 | hex_val(*b.get(i + 2)?)?)
    };
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let first = byte_at(i)?;
        i += 3;
        let n = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return None,
        };
        let mut cp = alloc::vec![first];
        for _ in 1..n {
            let c = byte_at(i)?;
            if c & 0xC0 != 0x80 {
                return None;
            }
            cp.push(c);
            i += 3;
        }
        core::str::from_utf8(&cp).ok()?;
        out.extend_from_slice(&cp);
    }
    Some(out)
}

/// `new URL(input)` must succeed for both Node backends.
fn whatwg_url(input: &str) -> Result<Url, &'static str> {
    url::parse(input).map_err(|_| "TypeError: Invalid URL")
}

// ---------------------------------------------------------------------------
// axios (http adapter)

fn axios(input: &str) -> Result<Decoded, &'static str> {
    if input.len() < 5 || !input.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        return Err("not a data: URL for axios");
    }
    let parsed = whatwg_url(input)?;
    if parsed.scheme != "data" {
        return Err("Unsupported protocol");
    }
    // fromDataURI: /^([^,;/]+\/[^,;/]+)?((?:;[^,;=]+=[^,;]+)*)(;base64)?,([\s\S]*)$/i
    let u = &input[5..];
    let b = u.as_bytes();
    let run = |from: usize, stop: &[u8]| from + b[from..].iter().take_while(|c| !stop.contains(c)).count();
    let mut pos = 0;
    let mut type_ = "";
    let t_end = run(0, b",;/");
    if t_end > 0 && b.get(t_end) == Some(&b'/') {
        let s_end = run(t_end + 1, b",;/");
        if s_end > t_end + 1 && b.get(s_end) != Some(&b'/') {
            type_ = &u[..s_end];
            pos = s_end;
        }
    }
    let params_start = pos;
    while b.get(pos) == Some(&b';') {
        let n_end = run(pos + 1, b",;=");
        if n_end == pos + 1 || b.get(n_end) != Some(&b'=') {
            break;
        }
        let v_end = run(n_end + 1, b",;");
        if v_end == n_end + 1 {
            break;
        }
        pos = v_end;
    }
    let params = &u[params_start..pos];
    let mut base64 = false;
    if b.len() >= pos + 8 && b[pos..pos + 7].eq_ignore_ascii_case(b";base64") && b[pos + 7] == b',' {
        base64 = true;
        pos += 7;
    }
    if b.get(pos) != Some(&b',') {
        return Err("ERR_INVALID_URL");
    }
    let body = &u[pos + 1..];
    let mime = if !type_.is_empty() {
        alloc::format!("{type_}{params}")
    } else if !params.is_empty() {
        alloc::format!("text/plain{params}")
    } else {
        String::new()
    };
    let bytes = if base64 {
        // body.replace(/%([\da-f]{2})/gi, String.fromCharCode) then base64.
        let units = utf16(body);
        let mut s: Vec<u16> = Vec::with_capacity(units.len());
        let mut i = 0;
        while i < units.len() {
            let h = |k: usize| units.get(k).and_then(|&c| u8::try_from(c).ok()).and_then(hex_val);
            if units[i] == b'%' as u16 {
                if let (Some(x), Some(y)) = (h(i + 1), h(i + 2)) {
                    s.push((x << 4 | y) as u16);
                    i += 3;
                    continue;
                }
            }
            s.push(units[i]);
            i += 1;
        }
        node_base64(&s)
    } else {
        decode_uri_component(body).ok_or("URIError")?
    };
    // new Blob([buf], {type}): non-printable-ASCII types become "", others lower case.
    let blob_type = if mime.chars().all(|c| (' '..='~').contains(&c)) { mime.to_ascii_lowercase() } else { String::new() };
    Ok(Decoded { type_: Some(blob_type), body: bytes, raw_type: None })
}

// ---------------------------------------------------------------------------
// node-fetch 3 (data-uri-to-buffer 4) on the WHATWG href

fn node_fetch(input: &str) -> Result<Decoded, &'static str> {
    let parsed = whatwg_url(input)?;
    if parsed.scheme != "data" {
        return Err("not a data: URL for node-fetch");
    }
    if !parsed.username.is_empty() || !parsed.password.is_empty() {
        return Err("TypeError: url with embedded credentials");
    }
    let href = parsed.serialize(false);
    let first_comma = href.find(',').ok_or("malformed data: URI")?;
    if first_comma <= 4 {
        return Err("malformed data: URI");
    }
    let meta: Vec<&str> = href[5..first_comma].split(';').collect();
    let type_ = if meta[0].is_empty() { "text/plain" } else { meta[0] };
    let mut type_full = String::from(type_);
    let mut base64 = false;
    let mut charset_len = 0;
    for m in &meta[1..] {
        if *m == "base64" {
            base64 = true;
        } else if !m.is_empty() {
            type_full.push(';');
            type_full.push_str(m);
            if let Some(cs) = m.strip_prefix("charset=") {
                charset_len = cs.len();
            }
        }
    }
    if meta[0].is_empty() && charset_len == 0 {
        type_full.push_str(";charset=US-ASCII");
    }
    let data = js_unescape(&href[first_comma + 1..]);
    let body = if base64 { node_base64(&data) } else { data.iter().map(|&c| c as u8).collect() };
    Ok(Decoded { type_: Some(type_full), body, raw_type: None })
}

/// JavaScript `unescape`: `%uXXXX` and `%XX`, other characters as they are.
fn js_unescape(s: &str) -> Vec<u16> {
    let u = utf16(s);
    let h = |k: usize| u.get(k).and_then(|&c| u8::try_from(c).ok()).and_then(hex_val).map(u16::from);
    let mut out = Vec::with_capacity(u.len());
    let mut i = 0;
    while i < u.len() {
        if u[i] == b'%' as u16 {
            if u.get(i + 1) == Some(&(b'u' as u16)) {
                if let (Some(a), Some(b), Some(c), Some(d)) = (h(i + 2), h(i + 3), h(i + 4), h(i + 5)) {
                    out.push(a << 12 | b << 8 | c << 4 | d);
                    i += 6;
                    continue;
                }
            }
            if let (Some(a), Some(b)) = (h(i + 1), h(i + 2)) {
                out.push(a << 4 | b);
                i += 3;
                continue;
            }
        }
        out.push(u[i]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Rust data-url 0.3 ("pretend" URL parsing on the raw string)

fn rust_data_url(input: &str) -> Result<Decoded, &'static str> {
    // pretend_parse_data_url
    let left = input.trim_start_matches(|c: char| c <= ' ');
    let lb = left.as_bytes();
    let mut i = 0;
    let mut matched = 0;
    while matched < 5 {
        let &c = lb.get(i).ok_or("NotADataUrl")?;
        i += 1;
        if matches!(c, b'\t' | b'\n' | b'\r') {
            continue;
        }
        if !c.eq_ignore_ascii_case(&b"data:"[matched]) {
            return Err("NotADataUrl");
        }
        matched += 1;
    }
    let after_colon = left[i..].trim_end_matches(|c: char| c <= ' ');
    // find_comma_before_fragment
    let mut comma = None;
    for (k, c) in after_colon.bytes().enumerate() {
        if c == b',' {
            comma = Some(k);
            break;
        }
        if c == b'#' {
            break;
        }
    }
    let comma = comma.ok_or("NoComma")?;
    let header = &after_colon[..comma];
    let encoded = &after_colon[comma + 1..];
    // parse_header
    let trimmed = header.trim_matches([' ', '\t', '\n', '\r']);
    let without = rdu_remove_base64_suffix(trimmed);
    let base64 = without.is_some();
    let mime_type = without.unwrap_or(trimmed);
    let mut s = String::new();
    if mime_type.starts_with(';') {
        s.push_str("text/plain");
    }
    let mut in_query = false;
    for byte in mime_type.bytes() {
        match byte {
            b'\t' | b'\n' | b'\r' => continue,
            0..=0x1F | 0x7F..=0xFF => push_pct(&mut s, byte),
            b' ' | b'"' | b'<' | b'>' if in_query => push_pct(&mut s, byte),
            b'?' => {
                in_query = true;
                s.push('?');
            }
            _ => s.push(byte as char),
        }
    }
    let mime = MimeType::parse_impl(&s, true).unwrap_or_else(MimeType::text_plain_us_ascii);
    // decode_without_base64: percent-decode, skip tab/newline, stop at '#'.
    let eb = encoded.as_bytes();
    let mut raw = Vec::with_capacity(eb.len());
    let mut k = 0;
    while k < eb.len() {
        match eb[k] {
            b'#' => break,
            b'\t' | b'\n' | b'\r' => {}
            b'%' => match (eb.get(k + 1).copied().and_then(hex_val), eb.get(k + 2).copied().and_then(hex_val)) {
                (Some(h), Some(l)) => {
                    raw.push(h << 4 | l);
                    k += 2;
                }
                _ => raw.push(b'%'),
            },
            c => raw.push(c),
        }
        k += 1;
    }
    let body = if base64 { rdu_forgiving(&raw).ok_or("InvalidBase64")? } else { raw };
    Ok(Decoded { type_: Some(alloc::format!("{mime}")), body, raw_type: None })
}

fn push_pct(s: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    s.push('%');
    s.push(HEX[(b >> 4) as usize] as char);
    s.push(HEX[(b & 15) as usize] as char);
}

/// data-url's `remove_base64_suffix`: scanning back over non-tab/newline
/// bytes, `base64` (letters any case), spaces, `;`.
fn rdu_remove_base64_suffix(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let mut end = b.len();
    let mut next = || -> Option<u8> {
        while end > 0 {
            end -= 1;
            if !matches!(b[end], b'\t' | b'\n' | b'\r') {
                return Some(b[end]);
            }
        }
        None
    };
    for want in *b"46esab" {
        if !next()?.eq_ignore_ascii_case(&want) {
            return None;
        }
    }
    loop {
        let c = next()?;
        if c == b' ' {
            continue;
        }
        if c != b';' {
            return None;
        }
        break;
    }
    Some(&s[..end])
}

/// data-url's streaming forgiving-base64 decoder.
fn rdu_forgiving(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buf, mut bits, mut pads) = (0u32, 0u8, 0u8);
    for &c in input {
        let Some(v) = b64::value(c) else {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0C) {
                continue;
            }
            if c == b'=' {
                pads = pads.saturating_add(1);
                continue;
            }
            return None;
        };
        if pads > 0 {
            return None;
        }
        buf = buf << 6 | v as u32;
        if bits < 18 {
            bits += 6;
        } else {
            out.extend_from_slice(&[(buf >> 16) as u8, (buf >> 8) as u8, buf as u8]);
            bits = 0;
        }
    }
    match (bits, pads) {
        (0, 0) => {}
        (12, 2) | (12, 0) => out.push((buf >> 4) as u8),
        (18, 1) | (18, 0) => out.extend_from_slice(&[(buf >> 10) as u8, (buf >> 2) as u8]),
        _ => return None,
    }
    Some(out)
}
