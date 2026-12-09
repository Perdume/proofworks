//! Zero-dependency [RFC 6902](https://www.rfc-editor.org/rfc/rfc6902) **JSON
//! Patch** and [RFC 7386](https://www.rfc-editor.org/rfc/rfc7386) **JSON Merge
//! Patch** engine with [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)
//! **JSON Pointer** resolution, over a self-contained
//! [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259) JSON parser.
//!
//! JSON Patch is the standard way to express a sequence of changes to a JSON
//! document — used by configuration tooling, Kubernetes, and HTTP `PATCH`
//! APIs. This crate parses a document and a patch, applies the six operations
//! (`add`, `remove`, `replace`, `move`, `copy`, `test`), and returns the
//! patched document or a well-defined error. A patch is applied in order and
//! fails atomically: if any operation fails, the call returns `Err` (callers
//! that need the original keep their own copy). [`merge_patch`] additionally
//! implements the simpler RFC 7386 overlay (`application/merge-patch+json`).
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies. Every build runs
//! the official `json-patch/json-patch-tests` suite.
//!
//! # Example
//! ```
//! use jsonpatch::{parse, patch_str};
//!
//! let doc = r#"{"foo":["bar","baz"]}"#;
//! let p = r#"[{"op":"add","path":"/foo/1","value":"qux"}]"#;
//! let out = patch_str(doc, p).unwrap();
//! assert_eq!(out, parse(r#"{"foo":["bar","qux","baz"]}"#).unwrap());
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// JSON value model (RFC 8259)
// ---------------------------------------------------------------------------

/// A JSON value. Object members keep insertion order; equality
/// ([`Json::deep_eq`]) is order-independent for objects.
#[derive(Clone, Debug)]
pub enum Json {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// A number. Stored as `f64` (the RFC 8259 interop range); integer and
    /// fractional literals both land here.
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object, in insertion order.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Deep structural equality: objects compare as unordered key→value maps,
    /// arrays elementwise, numbers by value.
    pub fn deep_eq(&self, other: &Json) -> bool {
        match (self, other) {
            (Json::Null, Json::Null) => true,
            (Json::Bool(a), Json::Bool(b)) => a == b,
            (Json::Number(a), Json::Number(b)) => a == b,
            (Json::String(a), Json::String(b)) => a == b,
            (Json::Array(a), Json::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.deep_eq(y))
            }
            (Json::Object(a), Json::Object(b)) => {
                if a.len() != b.len() {
                    return false;
                }
                for (k, v) in a {
                    match b.iter().find(|(k2, _)| k2 == k) {
                        Some((_, v2)) if v.deep_eq(v2) => {}
                        _ => return false,
                    }
                }
                true
            }
            _ => false,
        }
    }
}

impl PartialEq for Json {
    fn eq(&self, other: &Json) -> bool {
        self.deep_eq(other)
    }
}

/// Serialize a value to compact JSON text (no insignificant whitespace).
pub fn to_string(v: &Json) -> String {
    let mut s = String::new();
    ser(v, &mut s);
    s
}

fn ser(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(n) => {
            // Integer-valued and in i64 range (so the cast round-trips exactly):
            // print without a fractional part. `as i64` is saturating/zeroing
            // for infinities and NaN, which the round-trip check then rejects.
            let as_i = *n as i64;
            if (as_i as f64) == *n {
                out.push_str(&itoa(as_i));
            } else {
                use core::fmt::Write as _;
                let _ = write!(out, "{n}");
            }
        }
        Json::String(s) => ser_string(s, out),
        Json::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                ser(x, out);
            }
            out.push(']');
        }
        Json::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                ser_string(k, out);
                out.push(':');
                ser(x, out);
            }
            out.push('}');
        }
    }
}

fn ser_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                use core::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn itoa(n: i64) -> String {
    if n == 0 {
        return String::from("0");
    }
    let neg = n < 0;
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    // Work in i128 to handle i64::MIN without overflow on negation.
    let mut m = (n as i128).unsigned_abs();
    while m > 0 {
        i -= 1;
        digits[i] = b'0' + (m % 10) as u8;
        m /= 10;
    }
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    for &d in &digits[i..] {
        s.push(d as char);
    }
    s
}

/// A JSON or JSON Patch error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The document or patch was not well-formed JSON.
    Json,
    /// An operation object was malformed (bad/missing `op`, `path`, `value`,
    /// or `from`, or a pointer that does not start with `/`).
    BadOperation,
    /// A pointer referenced a location that does not exist.
    MissingLocation,
    /// An array index was out of range for the operation.
    OutOfBounds,
    /// An array index token was not a valid index (non-numeric, leading zero…).
    BadIndex,
    /// A token addressed a member of a scalar, or an object/array mismatch.
    NotAContainer,
    /// A `test` operation's value did not match.
    TestFailed,
    /// A `move` whose `from` is a proper prefix of `path`.
    MoveIntoSelf,
}

// ---------------------------------------------------------------------------
// JSON parser (RFC 8259)
// ---------------------------------------------------------------------------

/// Parse a JSON document, requiring that it consumes all of `input`.
pub fn parse(input: &str) -> Result<Json, Error> {
    let mut p = JsonParser { b: input.as_bytes(), i: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(Error::Json);
    }
    Ok(v)
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<Json, Error> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => self.literal(b"true", Json::Bool(true)),
            Some(b'f') => self.literal(b"false", Json::Bool(false)),
            Some(b'n') => self.literal(b"null", Json::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            _ => Err(Error::Json),
        }
    }

    fn literal(&mut self, word: &[u8], v: Json) -> Result<Json, Error> {
        if self.b[self.i..].starts_with(word) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(Error::Json)
        }
    }

    fn object(&mut self) -> Result<Json, Error> {
        self.i += 1; // '{'
        let mut out: Vec<(String, Json)> = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Object(out));
        }
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return Err(Error::Json);
            }
            let key = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err(Error::Json);
            }
            self.i += 1;
            self.ws();
            let val = self.value()?;
            // Last duplicate key wins (keep position of first occurrence).
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 = val,
                None => out.push((key, val)),
            }
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Object(out));
                }
                _ => return Err(Error::Json),
            }
        }
    }

    fn array(&mut self) -> Result<Json, Error> {
        self.i += 1; // '['
        let mut out = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Array(out));
        }
        loop {
            self.ws();
            out.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Array(out));
                }
                _ => return Err(Error::Json),
            }
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.i += 1; // opening quote
        let mut s = String::new();
        loop {
            let c = *self.b.get(self.i).ok_or(Error::Json)?;
            self.i += 1;
            match c {
                b'"' => return Ok(s),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or(Error::Json)?;
                    self.i += 1;
                    match e {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'/' => s.push('/'),
                        b'b' => s.push('\u{08}'),
                        b'f' => s.push('\u{0c}'),
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'u' => {
                            let cp = self.hex4()?;
                            if (0xd800..=0xdbff).contains(&cp) {
                                // high surrogate: require a low surrogate
                                if self.b.get(self.i) != Some(&b'\\')
                                    || self.b.get(self.i + 1) != Some(&b'u')
                                {
                                    return Err(Error::Json);
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(Error::Json);
                                }
                                let c = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                                s.push(char::from_u32(c).ok_or(Error::Json)?);
                            } else if (0xdc00..=0xdfff).contains(&cp) {
                                return Err(Error::Json); // lone low surrogate
                            } else {
                                s.push(char::from_u32(cp).ok_or(Error::Json)?);
                            }
                        }
                        _ => return Err(Error::Json),
                    }
                }
                0x00..=0x1f => return Err(Error::Json), // control chars must be escaped
                _ => {
                    // Copy a (possibly multi-byte) UTF-8 scalar verbatim.
                    let start = self.i - 1;
                    let len = utf8_len(c).ok_or(Error::Json)?;
                    let end = start + len;
                    if end > self.b.len() {
                        return Err(Error::Json);
                    }
                    let chunk = core::str::from_utf8(&self.b[start..end]).map_err(|_| Error::Json)?;
                    s.push_str(chunk);
                    self.i = end;
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let mut v = 0u32;
        for _ in 0..4 {
            let c = *self.b.get(self.i).ok_or(Error::Json)?;
            self.i += 1;
            let d = match c {
                b'0'..=b'9' => (c - b'0') as u32,
                b'a'..=b'f' => (c - b'a' + 10) as u32,
                b'A'..=b'F' => (c - b'A' + 10) as u32,
                _ => return Err(Error::Json),
            };
            v = (v << 4) | d;
        }
        Ok(v)
    }

    fn number(&mut self) -> Result<Json, Error> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        // int part
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            _ => return Err(Error::Json),
        }
        // frac
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                return Err(Error::Json);
            }
            while matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                self.i += 1;
            }
        }
        // exp
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                return Err(Error::Json);
            }
            while matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = core::str::from_utf8(&self.b[start..self.i]).map_err(|_| Error::Json)?;
        let n = text.parse::<f64>().map_err(|_| Error::Json)?;
        // Reject magnitudes that overflow to infinity (Rust's parser yields
        // Ok(inf)); JSON numbers are finite. Exponent all-ones marks inf/nan.
        if n.to_bits() & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000 {
            return Err(Error::Json);
        }
        Ok(Json::Number(n))
    }
}

fn utf8_len(first: u8) -> Option<usize> {
    match first {
        0x00..=0x7f => Some(1),
        0xc0..=0xdf => Some(2),
        0xe0..=0xef => Some(3),
        0xf0..=0xf7 => Some(4),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// JSON Pointer (RFC 6901)
// ---------------------------------------------------------------------------

/// Parse a JSON Pointer into its decoded reference tokens. `""` yields an empty
/// token list (the whole document); any non-empty pointer must start with `/`.
pub fn parse_pointer(pointer: &str) -> Result<Vec<String>, Error> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(Error::BadOperation);
    }
    let mut tokens = Vec::new();
    for raw in pointer[1..].split('/') {
        tokens.push(unescape_token(raw));
    }
    Ok(tokens)
}

fn unescape_token(t: &str) -> String {
    // RFC 6901 §4: replace ~1 with /, then ~0 with ~.
    t.replace("~1", "/").replace("~0", "~")
}

/// Resolve a pointer to a shared reference, or `Err(MissingLocation)`.
pub fn resolve<'a>(root: &'a Json, pointer: &str) -> Result<&'a Json, Error> {
    let tokens = parse_pointer(pointer)?;
    let mut cur = root;
    for tok in &tokens {
        cur = match cur {
            Json::Object(m) => m.iter().find(|(k, _)| k == tok).map(|(_, v)| v).ok_or(Error::MissingLocation)?,
            Json::Array(a) => {
                let idx = array_index(tok, a.len(), false)?;
                a.get(idx).ok_or(Error::MissingLocation)?
            }
            _ => return Err(Error::MissingLocation),
        };
    }
    Ok(cur)
}

/// Parse an array index token. `allow_end` permits the one-past-the-end
/// position (`-`, or `len`) used by `add`.
fn array_index(tok: &str, len: usize, allow_end: bool) -> Result<usize, Error> {
    if tok == "-" {
        return if allow_end { Ok(len) } else { Err(Error::OutOfBounds) };
    }
    let b = tok.as_bytes();
    if b.is_empty() || !b.iter().all(|c| c.is_ascii_digit()) {
        return Err(Error::BadIndex);
    }
    if b.len() > 1 && b[0] == b'0' {
        return Err(Error::BadIndex); // leading zero
    }
    let n: usize = tok.parse().map_err(|_| Error::BadIndex)?;
    let limit = if allow_end { len } else { len.saturating_sub(1) };
    if allow_end {
        if n > len {
            return Err(Error::OutOfBounds);
        }
    } else if n >= len {
        let _ = limit;
        return Err(Error::OutOfBounds);
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// JSON Patch (RFC 6902)
// ---------------------------------------------------------------------------

/// Apply a JSON Patch (as a parsed [`Json`] array of operations) to a document.
pub fn patch(mut doc: Json, patch: &Json) -> Result<Json, Error> {
    let ops = match patch {
        Json::Array(a) => a,
        _ => return Err(Error::BadOperation),
    };
    for op in ops {
        doc = apply_one(doc, op)?;
    }
    Ok(doc)
}

/// Convenience: parse `doc` and `patch` from JSON text and apply.
pub fn patch_str(doc: &str, patch_text: &str) -> Result<Json, Error> {
    let d = parse(doc)?;
    let p = parse(patch_text)?;
    patch(d, &p)
}

fn member<'a>(op: &'a Json, name: &str) -> Option<&'a Json> {
    match op {
        Json::Object(m) => m.iter().find(|(k, _)| k == name).map(|(_, v)| v),
        _ => None,
    }
}

fn str_member<'a>(op: &'a Json, name: &str) -> Result<&'a str, Error> {
    match member(op, name) {
        Some(Json::String(s)) => Ok(s),
        _ => Err(Error::BadOperation),
    }
}

fn apply_one(doc: Json, op: &Json) -> Result<Json, Error> {
    let kind = str_member(op, "op")?;
    let path = str_member(op, "path")?;
    match kind {
        "add" => {
            let value = member(op, "value").ok_or(Error::BadOperation)?.clone();
            add(doc, &parse_pointer(path)?, value)
        }
        "remove" => {
            let (doc, _) = remove(doc, &parse_pointer(path)?)?;
            Ok(doc)
        }
        "replace" => {
            let value = member(op, "value").ok_or(Error::BadOperation)?.clone();
            replace(doc, &parse_pointer(path)?, value)
        }
        "move" => {
            let from = str_member(op, "from")?;
            let from_toks = parse_pointer(from)?;
            let path_toks = parse_pointer(path)?;
            if is_prefix(&from_toks, &path_toks) {
                return Err(Error::MoveIntoSelf);
            }
            let (doc, value) = remove(doc, &from_toks)?;
            add(doc, &path_toks, value)
        }
        "copy" => {
            let from = str_member(op, "from")?;
            let value = resolve_tokens(&doc, &parse_pointer(from)?)?.clone();
            add(doc, &parse_pointer(path)?, value)
        }
        "test" => {
            let value = member(op, "value").ok_or(Error::BadOperation)?;
            let found = resolve_tokens(&doc, &parse_pointer(path)?)?;
            if found.deep_eq(value) {
                Ok(doc)
            } else {
                Err(Error::TestFailed)
            }
        }
        _ => Err(Error::BadOperation),
    }
}

fn is_prefix(from: &[String], path: &[String]) -> bool {
    from.len() < path.len() && path[..from.len()] == *from
}

fn resolve_tokens<'a>(root: &'a Json, tokens: &[String]) -> Result<&'a Json, Error> {
    let mut cur = root;
    for tok in tokens {
        cur = match cur {
            Json::Object(m) => m.iter().find(|(k, _)| k == tok).map(|(_, v)| v).ok_or(Error::MissingLocation)?,
            Json::Array(a) => {
                let idx = array_index(tok, a.len(), false)?;
                a.get(idx).ok_or(Error::MissingLocation)?
            }
            _ => return Err(Error::MissingLocation),
        };
    }
    Ok(cur)
}

/// Mutable walk to the container named by `tokens`, returning it.
fn walk_mut<'a>(root: &'a mut Json, tokens: &[String]) -> Result<&'a mut Json, Error> {
    let mut cur = root;
    for tok in tokens {
        cur = match cur {
            Json::Object(m) => {
                m.iter_mut().find(|(k, _)| k == tok).map(|(_, v)| v).ok_or(Error::MissingLocation)?
            }
            Json::Array(a) => {
                let idx = array_index(tok, a.len(), false)?;
                a.get_mut(idx).ok_or(Error::MissingLocation)?
            }
            _ => return Err(Error::MissingLocation),
        };
    }
    Ok(cur)
}

fn add(mut doc: Json, tokens: &[String], value: Json) -> Result<Json, Error> {
    if tokens.is_empty() {
        return Ok(value); // replace whole document
    }
    let (parent_toks, last) = tokens.split_at(tokens.len() - 1);
    let last = &last[0];
    let parent = walk_mut(&mut doc, parent_toks)?;
    match parent {
        Json::Object(m) => {
            match m.iter_mut().find(|(k, _)| k == last) {
                Some(e) => e.1 = value,
                None => m.push((last.clone(), value)),
            }
            Ok(doc)
        }
        Json::Array(a) => {
            let idx = array_index(last, a.len(), true)?;
            a.insert(idx, value);
            Ok(doc)
        }
        _ => Err(Error::NotAContainer),
    }
}

fn remove(mut doc: Json, tokens: &[String]) -> Result<(Json, Json), Error> {
    if tokens.is_empty() {
        return Err(Error::BadOperation); // removing the whole document is undefined
    }
    let (parent_toks, last) = tokens.split_at(tokens.len() - 1);
    let last = &last[0];
    let parent = walk_mut(&mut doc, parent_toks)?;
    match parent {
        Json::Object(m) => match m.iter().position(|(k, _)| k == last) {
            Some(pos) => {
                let (_, v) = m.remove(pos);
                Ok((doc, v))
            }
            None => Err(Error::MissingLocation),
        },
        Json::Array(a) => {
            let idx = array_index(last, a.len(), false)?;
            if idx >= a.len() {
                return Err(Error::OutOfBounds);
            }
            let v = a.remove(idx);
            Ok((doc, v))
        }
        _ => Err(Error::MissingLocation),
    }
}

// ---------------------------------------------------------------------------
// JSON Merge Patch (RFC 7386)
// ---------------------------------------------------------------------------

/// Apply an [RFC 7386](https://www.rfc-editor.org/rfc/rfc7386) JSON Merge Patch.
///
/// A merge patch that is an object is applied recursively: a `null` member
/// removes the corresponding key, any other member replaces or (for nested
/// objects) merges it. A merge patch that is anything else replaces the target
/// wholesale (so arrays are replaced, never merged). Merge Patch never fails.
pub fn merge_patch(target: Json, patch: &Json) -> Json {
    match patch {
        Json::Object(members) => {
            // If the target is not an object, its contents are discarded.
            let mut obj = match target {
                Json::Object(o) => o,
                _ => Vec::new(),
            };
            for (name, pval) in members {
                if matches!(pval, Json::Null) {
                    if let Some(pos) = obj.iter().position(|(k, _)| k == name) {
                        obj.remove(pos);
                    }
                } else {
                    match obj.iter().position(|(k, _)| k == name) {
                        Some(pos) => {
                            let existing = core::mem::replace(&mut obj[pos].1, Json::Null);
                            obj[pos].1 = merge_patch(existing, pval);
                        }
                        None => obj.push((name.clone(), merge_patch(Json::Null, pval))),
                    }
                }
            }
            Json::Object(obj)
        }
        _ => patch.clone(),
    }
}

/// Convenience: parse `doc` and `patch` from JSON text and apply a merge patch.
pub fn merge_patch_str(doc: &str, patch_text: &str) -> Result<Json, Error> {
    Ok(merge_patch(parse(doc)?, &parse(patch_text)?))
}

fn replace(mut doc: Json, tokens: &[String], value: Json) -> Result<Json, Error> {
    if tokens.is_empty() {
        return Ok(value);
    }
    let (parent_toks, last) = tokens.split_at(tokens.len() - 1);
    let last = &last[0];
    let parent = walk_mut(&mut doc, parent_toks)?;
    match parent {
        Json::Object(m) => match m.iter_mut().find(|(k, _)| k == last) {
            Some(e) => {
                e.1 = value;
                Ok(doc)
            }
            None => Err(Error::MissingLocation), // replace requires an existing target
        },
        Json::Array(a) => {
            let idx = array_index(last, a.len(), false)?;
            if idx >= a.len() {
                return Err(Error::OutOfBounds);
            }
            a[idx] = value;
            Ok(doc)
        }
        _ => Err(Error::MissingLocation),
    }
}
