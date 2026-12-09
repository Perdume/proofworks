//! A span-keeping XML tokenizer.
//!
//! Filling a template must leave every byte it does not change exactly as it
//! was, so this reader never builds a tree: it cuts a part into tokens that
//! point back into the source (start tags, end tags, text, everything else)
//! and checks well-formedness on the way (tag balance, attribute syntax,
//! entity references, no `<` in text or attribute values, one root element).
//! Entities declared in a DOCTYPE are never expanded.

use alloc::string::String;
use alloc::vec::Vec;

/// Deepest element nesting accepted.
pub const MAX_DEPTH: usize = 1024;
/// Largest XML part accepted, in bytes.
pub const MAX_BYTES: usize = 512 << 20;

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `<name ...>`
    Start,
    /// `<name .../>`
    Empty,
    /// `</name>`
    End,
    /// Character data between tags (entities still escaped).
    Text,
    /// `<![CDATA[...]]>`: the span covers the whole section; [`Token::inner`] the data.
    CData,
    /// Comment, processing instruction, XML declaration or DOCTYPE.
    Other,
}

/// One token: a byte range of the source.
#[derive(Clone, Copy, Debug)]
pub struct Token {
    /// What it is.
    pub kind: Kind,
    /// First byte.
    pub start: u32,
    /// One past the last byte.
    pub end: u32,
    /// For tags: end of the element name.
    pub name_end: u32,
}

impl Token {
    /// The element name of a tag (`w:p`), or empty.
    pub fn name<'a>(&self, src: &'a [u8]) -> &'a [u8] {
        match self.kind {
            Kind::Start | Kind::Empty => &src[self.start as usize + 1..self.name_end as usize],
            Kind::End => &src[self.start as usize + 2..self.name_end as usize],
            _ => &[],
        }
    }

    /// The bytes of the token.
    pub fn bytes<'a>(&self, src: &'a [u8]) -> &'a [u8] {
        &src[self.start as usize..self.end as usize]
    }

    /// For CDATA: the data inside; otherwise the whole token.
    pub fn inner(&self) -> (u32, u32) {
        if self.kind == Kind::CData { (self.start + 9, self.end - 3) } else { (self.start, self.end) }
    }

    /// Whether this is a start or empty-element tag.
    pub fn is_open(&self) -> bool {
        matches!(self.kind, Kind::Start | Kind::Empty)
    }
}

/// Why a part is not well-formed XML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    /// Byte offset of the problem.
    pub offset: u32,
    /// What is wrong.
    pub msg: &'static str,
}

fn err<T>(offset: usize, msg: &'static str) -> Result<T, XmlError> {
    Err(XmlError { offset: offset as u32, msg })
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b':' || b >= 0x80
}

fn is_name_byte(b: u8) -> bool {
    is_name_start(b) || b.is_ascii_digit() || b == b'-' || b == b'.'
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn find(src: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if pat.is_empty() || from > src.len() {
        return None;
    }
    let first = pat[0];
    let mut i = from;
    while i + pat.len() <= src.len() {
        let j = i + src[i..src.len() - pat.len() + 1].iter().position(|&b| b == first)?;
        if &src[j..j + pat.len()] == pat {
            return Some(j);
        }
        i = j + 1;
    }
    None
}

/// Checks an entity reference starting at `src[i] == b'&'`; returns its length.
fn entity_len(src: &[u8], i: usize) -> Option<usize> {
    let rest = &src[i + 1..];
    let semi = rest.iter().take(12).position(|&b| b == b';')?;
    let body = &rest[..semi];
    let ok = match body {
        b"amp" | b"lt" | b"gt" | b"quot" | b"apos" => true,
        [b'#', b'x', hex @ ..] => !hex.is_empty() && hex.iter().all(u8::is_ascii_hexdigit) && char_ref(body).is_some(),
        [b'#', dec @ ..] => !dec.is_empty() && dec.iter().all(u8::is_ascii_digit) && char_ref(body).is_some(),
        _ => false,
    };
    if ok { Some(semi + 2) } else { None }
}

fn char_ref(body: &[u8]) -> Option<char> {
    let (digits, radix) = if body.len() > 1 && body[1] == b'x' { (&body[2..], 16) } else { (&body[1..], 10) };
    let mut v: u32 = 0;
    for &d in digits {
        let x = (d as char).to_digit(radix)?;
        v = v.checked_mul(radix)?.checked_add(x)?;
    }
    let c = char::from_u32(v)?;
    if is_xml_char(c) { Some(c) } else { None }
}

/// Whether `c` may appear in an XML 1.0 document.
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

fn check_text(src: &[u8], a: usize, b: usize) -> Result<(), XmlError> {
    let mut i = a;
    while i < b {
        match src[i] {
            b'<' => return err(i, "'<' in text"),
            b'&' => match entity_len(&src[..b], i) {
                Some(n) => i += n,
                None => return err(i, "bad entity reference"),
            },
            b']' if src[i..b].starts_with(b"]]>") => return err(i, "']]>' in text"),
            c if c < 0x20 && !matches!(c, b'\t' | b'\n' | b'\r') => return err(i, "control character"),
            _ => i += 1,
        }
    }
    Ok(())
}

/// Parses the attributes of a start tag `src[a..b]` (after the name, before
/// `>` or `/>`), calling `f(name, value_start, value_end)` for each.
pub fn for_attrs(src: &[u8], a: usize, b: usize, mut f: impl FnMut(&[u8], u32, u32)) -> Result<(), XmlError> {
    let mut i = a;
    loop {
        let had_ws = i < b && is_ws(src[i]);
        while i < b && is_ws(src[i]) {
            i += 1;
        }
        if i >= b {
            return Ok(());
        }
        if !had_ws {
            return err(i, "attribute without space before it");
        }
        if !is_name_start(src[i]) {
            return err(i, "bad attribute name");
        }
        let ns = i;
        while i < b && is_name_byte(src[i]) {
            i += 1;
        }
        let ne = i;
        while i < b && is_ws(src[i]) {
            i += 1;
        }
        if i >= b || src[i] != b'=' {
            return err(i, "attribute without '='");
        }
        i += 1;
        while i < b && is_ws(src[i]) {
            i += 1;
        }
        if i >= b || (src[i] != b'"' && src[i] != b'\'') {
            return err(i, "attribute value not quoted");
        }
        let q = src[i];
        i += 1;
        let vs = i;
        while i < b && src[i] != q {
            i += 1;
        }
        if i >= b {
            return err(vs, "unterminated attribute value");
        }
        let ve = i;
        i += 1;
        for k in vs..ve {
            match src[k] {
                b'<' => return err(k, "'<' in attribute value"),
                b'&' if entity_len(&src[..ve], k).is_none() => return err(k, "bad entity reference"),
                c if c < 0x20 && !matches!(c, b'\t' | b'\n' | b'\r') => return err(k, "control character"),
                _ => {}
            }
        }
        f(&src[ns..ne], vs as u32, ve as u32);
    }
}

/// Cuts `src` into tokens and checks that it is well-formed XML with one root.
pub fn tokenize(src: &[u8]) -> Result<Vec<Token>, XmlError> {
    if src.len() > MAX_BYTES {
        return err(0, "part too large");
    }
    if core::str::from_utf8(src).is_err() {
        let bad = match core::str::from_utf8(src) {
            Err(e) => e.valid_up_to(),
            Ok(_) => 0,
        };
        return err(bad, "not UTF-8");
    }
    let mut toks = Vec::with_capacity(src.len() / 24 + 8);
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut roots = 0usize;
    let mut i = if src.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let n = src.len();
    while i < n {
        if src[i] != b'<' {
            let s = i;
            let e = src[i..].iter().position(|&b| b == b'<').map_or(n, |p| i + p);
            check_text(src, s, e)?;
            if stack.is_empty() && !src[s..e].iter().all(|&b| is_ws(b)) {
                return err(s, "text outside the root element");
            }
            toks.push(Token { kind: Kind::Text, start: s as u32, end: e as u32, name_end: s as u32 });
            i = e;
            continue;
        }
        let s = i;
        let rest = &src[i..];
        if rest.starts_with(b"<!--") {
            let e = find(src, i + 4, b"-->").ok_or(XmlError { offset: s as u32, msg: "unterminated comment" })?;
            i = e + 3;
            toks.push(Token { kind: Kind::Other, start: s as u32, end: i as u32, name_end: s as u32 });
        } else if rest.starts_with(b"<![CDATA[") {
            if stack.is_empty() {
                return err(s, "CDATA outside the root element");
            }
            let e = find(src, i + 9, b"]]>").ok_or(XmlError { offset: s as u32, msg: "unterminated CDATA" })?;
            i = e + 3;
            toks.push(Token { kind: Kind::CData, start: s as u32, end: i as u32, name_end: s as u32 });
        } else if rest.starts_with(b"<?") {
            let e = find(src, i + 2, b"?>")
                .ok_or(XmlError { offset: s as u32, msg: "unterminated processing instruction" })?;
            i = e + 2;
            toks.push(Token { kind: Kind::Other, start: s as u32, end: i as u32, name_end: s as u32 });
        } else if rest.starts_with(b"<!DOCTYPE") {
            if roots > 0 || !stack.is_empty() {
                return err(s, "DOCTYPE after the root element");
            }
            let mut depth = 0i32;
            let mut j = i + 9;
            loop {
                if j >= n {
                    return err(s, "unterminated DOCTYPE");
                }
                match src[j] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            toks.push(Token { kind: Kind::Other, start: s as u32, end: i as u32, name_end: s as u32 });
        } else if rest.starts_with(b"</") {
            let ns = i + 2;
            let mut j = ns;
            while j < n && is_name_byte(src[j]) {
                j += 1;
            }
            let ne = j;
            while j < n && is_ws(src[j]) {
                j += 1;
            }
            if j >= n || src[j] != b'>' || ne == ns {
                return err(s, "bad end tag");
            }
            let Some((os, oe)) = stack.pop() else { return err(s, "end tag without start tag") };
            if src[os..oe] != src[ns..ne] {
                return err(s, "end tag does not match start tag");
            }
            i = j + 1;
            toks.push(Token { kind: Kind::End, start: s as u32, end: i as u32, name_end: ne as u32 });
        } else {
            let ns = i + 1;
            if ns >= n || !is_name_start(src[ns]) {
                return err(s, "bad start tag");
            }
            let mut j = ns;
            while j < n && is_name_byte(src[j]) {
                j += 1;
            }
            let ne = j;
            // find the closing '>' outside quotes
            let mut q = 0u8;
            while j < n {
                let b = src[j];
                if q != 0 {
                    if b == q {
                        q = 0;
                    }
                } else if b == b'"' || b == b'\'' {
                    q = b;
                } else if b == b'>' || b == b'<' {
                    break;
                }
                j += 1;
            }
            if j >= n || src[j] != b'>' {
                return err(s, "unterminated start tag");
            }
            let empty = src[j - 1] == b'/' && j > ne;
            let attr_end = if empty { j - 1 } else { j };
            for_attrs(src, ne, attr_end, |_, _, _| {})?;
            if stack.is_empty() {
                roots += 1;
                if roots > 1 {
                    return err(s, "more than one root element");
                }
            }
            i = j + 1;
            if empty {
                toks.push(Token { kind: Kind::Empty, start: s as u32, end: i as u32, name_end: ne as u32 });
            } else {
                if stack.len() >= MAX_DEPTH {
                    return err(s, "elements nested too deeply");
                }
                stack.push((ns, ne));
                toks.push(Token { kind: Kind::Start, start: s as u32, end: i as u32, name_end: ne as u32 });
            }
        }
    }
    if let Some(&(os, _)) = stack.last() {
        return err(os - 1, "unclosed element");
    }
    if roots == 0 {
        return err(0, "no root element");
    }
    Ok(toks)
}

/// Checks that `src` is well-formed XML (one root, balanced tags, valid
/// entity references, UTF-8).
pub fn check(src: &[u8]) -> Result<(), XmlError> {
    tokenize(src).map(|_| ())
}

/// Finds the raw value span of attribute `name` in a start or empty tag.
pub fn attr(src: &[u8], t: &Token, name: &[u8]) -> Option<(u32, u32)> {
    if !t.is_open() {
        return None;
    }
    let end = if t.kind == Kind::Empty { t.end as usize - 2 } else { t.end as usize - 1 };
    let mut found = None;
    let _ = for_attrs(src, t.name_end as usize, end, |n, a, b| {
        if found.is_none() && n == name {
            found = Some((a, b));
        }
    });
    found
}

/// Finds attribute `local` with any prefix (or none), e.g. `embed` for `r:embed`.
pub fn attr_local(src: &[u8], t: &Token, local: &[u8]) -> Option<(u32, u32)> {
    if !t.is_open() {
        return None;
    }
    let end = if t.kind == Kind::Empty { t.end as usize - 2 } else { t.end as usize - 1 };
    let mut found = None;
    let _ = for_attrs(src, t.name_end as usize, end, |n, a, b| {
        if found.is_none() && local_name(n) == local {
            found = Some((a, b));
        }
    });
    found
}

/// The decoded value of attribute `name`.
pub fn attr_str(src: &[u8], t: &Token, name: &[u8]) -> Option<String> {
    attr(src, t, name).map(|(a, b)| decode(&src[a as usize..b as usize]))
}

/// The decoded value of attribute `local` with any prefix.
pub fn attr_local_str(src: &[u8], t: &Token, local: &[u8]) -> Option<String> {
    attr_local(src, t, local).map(|(a, b)| decode(&src[a as usize..b as usize]))
}

/// The part of a qualified name after the colon.
pub fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(p) => &name[p + 1..],
        None => name,
    }
}

/// The prefix of a qualified name (empty when unprefixed).
pub fn prefix(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(p) => &name[..p],
        None => &[],
    }
}

/// Decodes entity references (input already checked by [`tokenize`]).
pub fn decode(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    decode_each(raw, |c, _, _| out.push(c));
    out
}

/// Decodes `raw`, calling `f(char, raw_start, raw_end)` for every character;
/// offsets are relative to `raw`. Line ends are passed as they are.
pub fn decode_each(raw: &[u8], mut f: impl FnMut(char, usize, usize)) {
    let s = match core::str::from_utf8(raw) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&raw[..e.valid_up_to()]).unwrap_or_default(),
    };
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '&' {
            if let Some(n) = entity_len(raw, i) {
                let body = &raw[i + 1..i + n - 1];
                let d = match body {
                    b"amp" => Some('&'),
                    b"lt" => Some('<'),
                    b"gt" => Some('>'),
                    b"quot" => Some('"'),
                    b"apos" => Some('\''),
                    _ => char_ref(body),
                };
                if let Some(d) = d {
                    f(d, i, i + n);
                    while let Some(&(j, _)) = it.peek() {
                        if j < i + n {
                            it.next();
                        } else {
                            break;
                        }
                    }
                    continue;
                }
            }
        }
        f(c, i, i + c.len_utf8());
    }
}

/// Escapes text for element content (`&`, `<`, `>`); characters XML 1.0 does
/// not allow are dropped.
pub fn escape_into(out: &mut Vec<u8>, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.extend_from_slice(b"&amp;"),
            '<' => out.extend_from_slice(b"&lt;"),
            '>' => out.extend_from_slice(b"&gt;"),
            c if !is_xml_char(c) => {}
            c => {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
        }
    }
}

/// Escapes text for a double-quoted attribute value.
pub fn escape_attr_into(out: &mut Vec<u8>, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.extend_from_slice(b"&amp;"),
            '<' => out.extend_from_slice(b"&lt;"),
            '>' => out.extend_from_slice(b"&gt;"),
            '"' => out.extend_from_slice(b"&quot;"),
            '\t' => out.extend_from_slice(b"&#9;"),
            '\n' => out.extend_from_slice(b"&#10;"),
            '\r' => out.extend_from_slice(b"&#13;"),
            c if !is_xml_char(c) => {}
            c => {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            }
        }
    }
}

/// For every start tag, the index of its end tag (and for every other token, itself).
pub fn match_ends(toks: &[Token]) -> Vec<u32> {
    let mut m: Vec<u32> = (0..toks.len() as u32).collect();
    let mut st: Vec<u32> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            Kind::Start => st.push(i as u32),
            Kind::End => {
                if let Some(o) = st.pop() {
                    m[o as usize] = i as u32;
                }
            }
            _ => {}
        }
    }
    m
}

/// Namespace prefixes declared anywhere in a part, by URI.
#[derive(Clone, Debug, Default)]
pub struct Prefixes {
    map: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Prefixes {
    /// Collects every `xmlns` / `xmlns:p` declaration (scoping is ignored:
    /// office files bind each prefix once).
    pub fn collect(src: &[u8], toks: &[Token]) -> Prefixes {
        let mut map: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for t in toks {
            if !t.is_open() {
                continue;
            }
            let end = if t.kind == Kind::Empty { t.end as usize - 2 } else { t.end as usize - 1 };
            let _ = for_attrs(src, t.name_end as usize, end, |n, a, b| {
                let p: &[u8] = if n == b"xmlns" {
                    b""
                } else if let Some(p) = n.strip_prefix(b"xmlns:") {
                    p
                } else {
                    return;
                };
                if !map.iter().any(|(k, _)| k == p) {
                    map.push((p.to_vec(), src[a as usize..b as usize].to_vec()));
                }
            });
        }
        Prefixes { map }
    }

    /// The prefix bound to the first of `uris` that is declared.
    pub fn find(&self, uris: &[&[u8]], fallback: &[u8]) -> Vec<u8> {
        for u in uris {
            if let Some((p, _)) = self.map.iter().find(|(_, v)| v == u) {
                return p.clone();
            }
        }
        fallback.to_vec()
    }
}

/// A qualified name to compare against: prefix and local part.
#[derive(Clone, Debug)]
pub struct QName {
    full: Vec<u8>,
}

impl QName {
    /// `prefix:local` (or `local` when the prefix is empty).
    pub fn new(prefix: &[u8], local: &str) -> QName {
        let mut full = Vec::with_capacity(prefix.len() + 1 + local.len());
        if !prefix.is_empty() {
            full.extend_from_slice(prefix);
            full.push(b':');
        }
        full.extend_from_slice(local.as_bytes());
        QName { full }
    }

    /// Whether `name` is this name.
    pub fn is(&self, name: &[u8]) -> bool {
        self.full == name
    }

    /// The name as bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.full
    }
}
