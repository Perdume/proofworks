//! The parser: one recursive-descent pass over the bytes, written from the
//! TOML 1.0.0 and 1.1.0 ABNF.
//!
//! Version pinning works by construction. The parser always follows the 1.1.0
//! grammar, and every construct 1.1.0 added goes through [`Parser::feature`],
//! the only place that looks at the version: pinned to 1.0.0 it turns the
//! construct into an error, otherwise it records where the construct was
//! used. So a 1.0.0 parse succeeds exactly when the 1.1.0 parse succeeds
//! without recording a feature, and then both build the same value
//! (`tests/properties.rs` checks this on every corpus document and on
//! hundreds of thousands of mutants).

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, ErrorKind as E};
use crate::value::{Array, Date, Datetime, Offset, Origin, Table, Time, Value};
use crate::{Feature, Version};

/// Documents nested deeper than this are rejected with [`E::TooDeep`] instead
/// of exhausting the stack. A value's depth counts the parts of its table
/// header, the parts of its dotted key, and every enclosing array and inline
/// table (with the parts of the dotted keys inside it). The spec sets no
/// limit; no real document comes close.
pub const MAX_NESTING: u32 = 256;

/// Something the parser saw, with its byte span: a 1.1 feature, or (when
/// observing for the lint) a construct parsers are known to disagree about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub kind: MarkKind,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkKind {
    Feature(Feature),
    /// Integer with magnitude above 2^53 - 1.
    BigInteger(i64),
    /// A finite float literal that rounds to infinity.
    FloatOverflow,
    /// `-0.0` / `-0` style negative zero float.
    NegativeZeroFloat,
    /// Fractional seconds with this many digits (capped at 255).
    Fraction(u8),
    /// Seconds field 60.
    LeapSecond,
    /// Lowercase `t` or `z` in a date-time.
    LowercaseDelim,
    /// An array whose elements are not all of one TOML type.
    MixedArray,
    /// An empty quoted key (`""` or `''`).
    EmptyKey,
    /// A dotted key added keys to a table that a `[a.b.c]` header had created
    /// implicitly (spec text is unclear; parsers disagree).
    ImplicitByDotted,
    /// A UTF-8 byte order mark at the start.
    Bom,
    /// Year 0000 (valid RFC 3339; outside many date libraries).
    YearZero,
}

struct Key {
    name: String,
    start: usize,
}

pub(crate) struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    version: Version,
    observe: bool,
    pub(crate) marks: Vec<Mark>,
    next_section: u32,
}

type R<T> = Result<T, Error>;

#[inline]
fn is_bare(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

#[inline]
fn hex_val(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'a'..=b'f' => Some((c - b'a' + 10) as u32),
        b'A'..=b'F' => Some((c - b'A' + 10) as u32),
        _ => None,
    }
}

fn is_leap(y: u32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

pub(crate) fn days_in_month(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

impl<'a> Parser<'a> {
    pub(crate) fn new(s: &'a str, version: Version, observe: bool) -> Parser<'a> {
        Parser { s, b: s.as_bytes(), pos: 0, version, observe, marks: Vec::new(), next_section: 1 }
    }

    // ---- small helpers -------------------------------------------------

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }
    #[inline]
    fn peek_at(&self, k: usize) -> Option<u8> {
        self.b.get(self.pos + k).copied()
    }
    #[inline]
    fn err<T>(&self, kind: E, at: usize) -> R<T> {
        Err(Error::at(kind, self.b, at))
    }
    #[inline]
    fn observe(&mut self, kind: MarkKind, start: usize, end: usize) {
        if self.observe {
            self.marks.push(Mark { kind, start, end });
        }
    }
    /// The single version gate (see the module docs).
    fn feature(&mut self, f: Feature, start: usize, end: usize) -> R<()> {
        if self.version < f.since() {
            return self.err(E::RequiresVersion(f), start);
        }
        self.marks.push(Mark { kind: MarkKind::Feature(f), start, end });
        Ok(())
    }
    fn expect(&mut self, c: u8) -> R<()> {
        match self.peek() {
            Some(x) if x == c => {
                self.pos += 1;
                Ok(())
            }
            Some(_) => self.err(E::Unexpected, self.pos),
            None => self.err(E::UnexpectedEof, self.pos),
        }
    }
    fn skip_ws(&mut self) {
        while let Some(b' ' | b'\t') = self.peek() {
            self.pos += 1;
        }
    }
    /// After `#`: the rest of the line must be tab, printable ASCII or
    /// non-ASCII. Stops before the newline.
    fn comment(&mut self) -> R<()> {
        debug_assert_eq!(self.peek(), Some(b'#'));
        self.pos += 1;
        while let Some(c) = self.peek() {
            match c {
                b'\n' | b'\r' => break,
                b'\t' | 0x20..=0x7E | 0x80..=0xFF => self.pos += 1,
                _ => return self.err(E::ControlCharacter, self.pos),
            }
        }
        Ok(())
    }
    /// A newline at the current position (LF or CRLF), if any.
    fn newline_len(&self) -> R<usize> {
        match self.peek() {
            Some(b'\n') => Ok(1),
            Some(b'\r') if self.peek_at(1) == Some(b'\n') => Ok(2),
            Some(b'\r') => self.err(E::ControlCharacter, self.pos),
            _ => Ok(0),
        }
    }
    /// ws [comment] (newline | EOF), after an expression.
    fn end_of_line(&mut self) -> R<()> {
        self.skip_ws();
        if self.peek() == Some(b'#') {
            self.comment()?;
        }
        if self.pos == self.b.len() {
            return Ok(());
        }
        match self.newline_len()? {
            0 => self.err(E::ExpectedNewline, self.pos),
            n => {
                self.pos += n;
                Ok(())
            }
        }
    }
    /// ws-comment-newline, as inside arrays.
    fn ws_comment_newline(&mut self) -> R<()> {
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'#') => {
                    self.comment()?;
                    match self.newline_len()? {
                        0 => return Ok(()), // EOF: the caller reports it
                        n => self.pos += n,
                    }
                }
                Some(b'\n' | b'\r') => self.pos += self.newline_len()?,
                _ => return Ok(()),
            }
        }
    }
    /// ws-comment-newline inside an inline table: 1.1 only, so every newline
    /// and comment goes through the gate.
    fn inline_ws(&mut self) -> R<()> {
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'#') => {
                    let s = self.pos;
                    self.comment()?;
                    self.feature(Feature::InlineTableComment, s, self.pos)?;
                }
                Some(b'\n' | b'\r') => {
                    let n = self.newline_len()?;
                    self.feature(Feature::InlineTableNewline, self.pos, self.pos + n)?;
                    self.pos += n;
                }
                _ => return Ok(()),
            }
        }
    }

    // ---- document ------------------------------------------------------

    pub(crate) fn document(&mut self) -> R<Table> {
        let mut root = Table::new();
        if self.b.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.observe(MarkKind::Bom, 0, 3);
            self.pos = 3;
        }
        // Where keyvals go: entry indices from the root (an index that lands
        // on an array of tables means its last element).
        let mut path: Vec<usize> = Vec::new();
        let mut header_depth: u32 = 0;
        let mut section: u32 = 0;
        loop {
            self.skip_ws();
            match self.peek() {
                None => break,
                Some(b'#' | b'\n' | b'\r') => {}
                Some(b'[') => {
                    let array = self.peek_at(1) == Some(b'[');
                    self.pos += if array { 2 } else { 1 };
                    self.skip_ws();
                    let keys = self.key()?;
                    self.skip_ws();
                    self.expect(b']')?;
                    if array {
                        self.expect(b']')?;
                    }
                    path = self.open_header(&mut root, &keys, array)?;
                    header_depth = keys.len() as u32;
                    section = self.next_section;
                    self.next_section += 1;
                }
                Some(_) => {
                    let keys = self.key()?;
                    let depth = self.key_depth(header_depth, &keys)?;
                    self.skip_ws();
                    self.expect(b'=')?;
                    self.skip_ws();
                    let value = self.value(depth)?;
                    let table = navigate(&mut root, &path);
                    self.insert_keyval(table, keys, value, section)?;
                }
            }
            self.end_of_line()?;
        }
        Ok(root)
    }

    /// The depth of a value under `depth` levels and the dotted key `keys`.
    fn key_depth(&self, depth: u32, keys: &[Key]) -> R<u32> {
        let d = depth + keys.len() as u32;
        if d > MAX_NESTING {
            return self.err(E::TooDeep, keys[0].start);
        }
        Ok(d)
    }

    /// `[a.b.c]` or `[[a.b.c]]`: find or create the table, return its path.
    fn open_header(&mut self, root: &mut Table, keys: &[Key], array: bool) -> R<Vec<usize>> {
        let mut path = Vec::with_capacity(keys.len());
        let (last, parents) = keys.split_last().expect("key() returns at least one key");
        let mut t = root;
        for k in parents {
            let i = match t.position(&k.name) {
                Some(i) => i,
                None => t.push_new(k.name.clone(), Value::Table(Table::with_origin(Origin::Implicit))),
            };
            path.push(i);
            t = match t.entry_mut(i) {
                Value::Table(sub) => {
                    if sub.origin == Origin::Inline {
                        return self.err(E::NotExtensible, k.start);
                    }
                    sub
                }
                Value::Array(arr) if arr.of_tables => match arr.last_mut() {
                    Some(Value::Table(sub)) => sub,
                    _ => unreachable!("arrays of tables hold tables"),
                },
                _ => return self.err(E::NotExtensible, k.start),
            };
        }
        match t.position(&last.name) {
            None => {
                let v = if array {
                    let mut a = Array::tables();
                    a.push(Value::Table(Table::with_origin(Origin::Header)));
                    Value::Array(a)
                } else {
                    Value::Table(Table::with_origin(Origin::Header))
                };
                path.push(t.push_new(last.name.clone(), v));
            }
            Some(i) => {
                match t.entry_mut(i) {
                    Value::Table(sub) if !array && sub.origin == Origin::Implicit => sub.origin = Origin::Header,
                    Value::Array(arr) if array && arr.of_tables => arr.push(Value::Table(Table::with_origin(Origin::Header))),
                    _ => return self.err(E::TableRedefined, last.start),
                }
                path.push(i);
            }
        }
        Ok(path)
    }

    /// `a.b.c = v` inside table `t`, in section (or inline table) `section`.
    fn insert_keyval(&mut self, t: &mut Table, keys: Vec<Key>, value: Value, section: u32) -> R<()> {
        let mut keys = keys;
        let last = keys.pop().expect("key() returns at least one key");
        let mut t = t;
        for k in keys {
            let i = match t.position(&k.name) {
                Some(i) => i,
                None => t.push_new(k.name, Value::Table(Table::with_origin(Origin::Dotted(section)))),
            };
            t = match t.entry_mut(i) {
                Value::Table(sub) => match sub.origin {
                    Origin::Dotted(s) if s == section => sub,
                    Origin::Implicit => {
                        if self.observe {
                            self.marks.push(Mark { kind: MarkKind::ImplicitByDotted, start: k.start, end: k.start });
                        }
                        sub.origin = Origin::Dotted(section);
                        sub
                    }
                    _ => return self.err(E::NotExtensible, k.start),
                },
                Value::Array(_) => return self.err(E::NotExtensible, k.start),
                _ => return self.err(E::DuplicateKey, k.start),
            };
        }
        if t.position(&last.name).is_some() {
            return self.err(E::DuplicateKey, last.start);
        }
        t.push_new(last.name, value);
        Ok(())
    }

    // ---- keys ----------------------------------------------------------

    fn key(&mut self) -> R<Vec<Key>> {
        let mut keys = Vec::new();
        loop {
            let start = self.pos;
            let name = match self.peek() {
                Some(b'"') => {
                    if self.b[self.pos..].starts_with(b"\"\"\"") {
                        return self.err(E::Unexpected, start);
                    }
                    self.basic_string()?
                }
                Some(b'\'') => {
                    if self.b[self.pos..].starts_with(b"'''") {
                        return self.err(E::Unexpected, start);
                    }
                    self.literal_string()?
                }
                Some(c) if is_bare(c) => {
                    while let Some(c) = self.peek() {
                        if !is_bare(c) {
                            break;
                        }
                        self.pos += 1;
                    }
                    String::from(&self.s[start..self.pos])
                }
                Some(_) => return self.err(E::Unexpected, start),
                None => return self.err(E::UnexpectedEof, start),
            };
            if name.is_empty() {
                self.observe(MarkKind::EmptyKey, start, self.pos);
            }
            if keys.len() as u32 >= MAX_NESTING {
                return self.err(E::TooDeep, start);
            }
            keys.push(Key { name, start });
            let save = self.pos;
            self.skip_ws();
            if self.peek() == Some(b'.') {
                self.pos += 1;
                self.skip_ws();
            } else {
                self.pos = save;
                return Ok(keys);
            }
        }
    }

    // ---- values --------------------------------------------------------

    fn value(&mut self, depth: u32) -> R<Value> {
        let start = self.pos;
        match self.peek() {
            None => self.err(E::UnexpectedEof, start),
            Some(b'"') => {
                let s = if self.b[start..].starts_with(b"\"\"\"") { self.ml_basic_string()? } else { self.basic_string()? };
                Ok(Value::String(s))
            }
            Some(b'\'') => {
                let s = if self.b[start..].starts_with(b"'''") { self.ml_literal_string()? } else { self.literal_string()? };
                Ok(Value::String(s))
            }
            Some(b't') => self.word(b"true", Value::Boolean(true)),
            Some(b'f') => self.word(b"false", Value::Boolean(false)),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.inline_table(depth),
            Some(c) if c.is_ascii_digit() => {
                let b = &self.b[start..];
                let date = b.len() >= 5 && b[..4].iter().all(u8::is_ascii_digit) && b[4] == b'-';
                let time = b.len() >= 3 && b[..2].iter().all(u8::is_ascii_digit) && b[2] == b':';
                if date || time { self.datetime() } else { self.number() }
            }
            Some(b'+' | b'-' | b'i' | b'n') => self.number(),
            Some(_) => self.err(E::Unexpected, start),
        }
    }

    fn word(&mut self, w: &[u8], v: Value) -> R<Value> {
        if self.b[self.pos..].starts_with(w) {
            self.pos += w.len();
            Ok(v)
        } else {
            self.err(E::Unexpected, self.pos)
        }
    }

    fn array(&mut self, depth: u32) -> R<Value> {
        let open = self.pos;
        if depth >= MAX_NESTING {
            return self.err(E::TooDeep, open);
        }
        self.pos += 1;
        let mut arr = Array::new();
        let mut first_type: Option<&'static str> = None;
        let mut mixed = false;
        loop {
            self.ws_comment_newline()?;
            match self.peek() {
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                None => return self.err(E::UnexpectedEof, self.pos),
                _ => {}
            }
            let v = self.value(depth + 1)?;
            if self.observe {
                let ty = v.type_name();
                match first_type {
                    None => first_type = Some(ty),
                    Some(t) if t != ty => mixed = true,
                    _ => {}
                }
            }
            arr.push(v);
            self.ws_comment_newline()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                None => return self.err(E::UnexpectedEof, self.pos),
                Some(_) => return self.err(E::Unexpected, self.pos),
            }
        }
        if mixed {
            self.observe(MarkKind::MixedArray, open, self.pos);
        }
        Ok(Value::Array(arr))
    }

    fn inline_table(&mut self, depth: u32) -> R<Value> {
        let open = self.pos;
        if depth >= MAX_NESTING {
            return self.err(E::TooDeep, open);
        }
        self.pos += 1;
        let id = self.next_section;
        self.next_section += 1;
        let mut t = Table::with_origin(Origin::Inline);
        self.inline_ws()?;
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Table(t));
        }
        loop {
            let keys = self.key()?;
            let inner = self.key_depth(depth, &keys)?;
            self.skip_ws();
            self.expect(b'=')?;
            self.skip_ws();
            let v = self.value(inner)?;
            self.insert_keyval(&mut t, keys, v, id)?;
            self.inline_ws()?;
            match self.peek() {
                Some(b',') => {
                    let comma = self.pos;
                    self.pos += 1;
                    self.inline_ws()?;
                    if self.peek() == Some(b'}') {
                        self.feature(Feature::InlineTableTrailingComma, comma, comma + 1)?;
                        self.pos += 1;
                        break;
                    }
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                None => return self.err(E::UnexpectedEof, self.pos),
                Some(_) => return self.err(E::Unexpected, self.pos),
            }
        }
        t.origin = Origin::Inline;
        Ok(Value::Table(t))
    }

    // ---- strings -------------------------------------------------------

    /// One byte of string content that needs no special handling: tab,
    /// printable ASCII or part of a non-ASCII character.
    #[inline]
    fn plain(&mut self, c: u8) -> R<()> {
        match c {
            b'\t' | 0x20..=0x7E | 0x80..=0xFF => {
                self.pos += 1;
                Ok(())
            }
            _ => self.err(E::ControlCharacter, self.pos),
        }
    }

    fn basic_string(&mut self) -> R<String> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        let mut run = self.pos;
        loop {
            match self.peek() {
                None | Some(b'\n') => return self.err(E::UnterminatedString, start),
                Some(b'"') => {
                    out.push_str(&self.s[run..self.pos]);
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    out.push_str(&self.s[run..self.pos]);
                    self.escape(&mut out)?;
                    run = self.pos;
                }
                Some(c) => self.plain(c)?,
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> R<()> {
        let start = self.pos;
        let c = match self.peek_at(1) {
            Some(c) => c,
            None => return self.err(E::UnexpectedEof, start + 1),
        };
        self.pos += 2;
        let ch = match c {
            b'b' => '\u{8}',
            b't' => '\t',
            b'n' => '\n',
            b'f' => '\u{c}',
            b'r' => '\r',
            b'"' => '"',
            b'\\' => '\\',
            b'e' => {
                self.feature(Feature::EscapeE, start, self.pos)?;
                '\u{1b}'
            }
            b'x' | b'u' | b'U' => {
                let n = match c {
                    b'x' => 2,
                    b'u' => 4,
                    _ => 8,
                };
                let mut code: u32 = 0;
                for k in 0..n {
                    match self.peek_at(k).and_then(hex_val) {
                        Some(d) => code = code * 16 + d,
                        None => return self.err(E::InvalidEscape, start),
                    }
                }
                self.pos += n;
                let ch = match char::from_u32(code) {
                    Some(ch) => ch,
                    None => return self.err(E::InvalidEscape, start),
                };
                if c == b'x' {
                    self.feature(Feature::EscapeX, start, self.pos)?;
                }
                ch
            }
            _ => return self.err(E::InvalidEscape, start),
        };
        out.push(ch);
        Ok(())
    }

    /// At a run of `q` quotes inside a multi-line string body. Returns true
    /// if the string ends here (after appending 0-2 content quotes).
    fn ml_quotes(&mut self, q: u8, out: &mut String, run: &mut usize) -> bool {
        let mut k = 0;
        while self.peek_at(k) == Some(q) {
            k += 1;
        }
        if k < 3 {
            self.pos += k;
            return false;
        }
        // Up to two quotes before the closing delimiter belong to the body;
        // a sixth quote is left for the caller to reject.
        let content = (k - 3).min(2);
        out.push_str(&self.s[*run..self.pos + content]);
        self.pos += content + 3;
        *run = self.pos;
        true
    }

    fn skip_first_newline(&mut self) {
        if self.peek() == Some(b'\n') {
            self.pos += 1;
        } else if self.peek() == Some(b'\r') && self.peek_at(1) == Some(b'\n') {
            self.pos += 2;
        }
    }

    fn ml_basic_string(&mut self) -> R<String> {
        let start = self.pos;
        self.pos += 3;
        self.skip_first_newline();
        let mut out = String::new();
        let mut run = self.pos;
        loop {
            match self.peek() {
                None => return self.err(E::UnterminatedString, start),
                Some(b'"') => {
                    if self.ml_quotes(b'"', &mut out, &mut run) {
                        return Ok(out);
                    }
                }
                Some(b'\\') => {
                    out.push_str(&self.s[run..self.pos]);
                    let mut j = self.pos + 1;
                    while let Some(b' ' | b'\t') = self.b.get(j) {
                        j += 1;
                    }
                    let nl = match self.b.get(j) {
                        Some(b'\n') => true,
                        Some(b'\r') => self.b.get(j + 1) == Some(&b'\n'),
                        _ => false,
                    };
                    if nl {
                        // Line-ending backslash: drop it, the newline and all
                        // whitespace and newlines that follow.
                        self.pos = j;
                        loop {
                            match self.peek() {
                                Some(b' ' | b'\t' | b'\n') => self.pos += 1,
                                Some(b'\r') if self.peek_at(1) == Some(b'\n') => self.pos += 2,
                                _ => break,
                            }
                        }
                    } else {
                        self.escape(&mut out)?;
                    }
                    run = self.pos;
                }
                Some(b'\n') => self.pos += 1,
                Some(b'\r') => {
                    if self.peek_at(1) != Some(b'\n') {
                        return self.err(E::ControlCharacter, self.pos);
                    }
                    out.push_str(&self.s[run..self.pos]);
                    out.push('\n');
                    self.pos += 2;
                    run = self.pos;
                }
                Some(c) => self.plain(c)?,
            }
        }
    }

    fn literal_string(&mut self) -> R<String> {
        let start = self.pos;
        self.pos += 1;
        loop {
            match self.peek() {
                None | Some(b'\n') => return self.err(E::UnterminatedString, start),
                Some(b'\'') => {
                    let s = String::from(&self.s[start + 1..self.pos]);
                    self.pos += 1;
                    return Ok(s);
                }
                Some(c) => self.plain(c)?,
            }
        }
    }

    fn ml_literal_string(&mut self) -> R<String> {
        let start = self.pos;
        self.pos += 3;
        self.skip_first_newline();
        let mut out = String::new();
        let mut run = self.pos;
        loop {
            match self.peek() {
                None => return self.err(E::UnterminatedString, start),
                Some(b'\'') => {
                    if self.ml_quotes(b'\'', &mut out, &mut run) {
                        return Ok(out);
                    }
                }
                Some(b'\n') => self.pos += 1,
                Some(b'\r') => {
                    if self.peek_at(1) != Some(b'\n') {
                        return self.err(E::ControlCharacter, self.pos);
                    }
                    out.push_str(&self.s[run..self.pos]);
                    out.push('\n');
                    self.pos += 2;
                    run = self.pos;
                }
                Some(c) => self.plain(c)?,
            }
        }
    }

    // ---- numbers -------------------------------------------------------

    fn number(&mut self) -> R<Value> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'+' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let tok = &self.b[start..self.pos];
        let bad = |p: &Self| p.err(E::InvalidNumber, start);
        if tok.is_empty() {
            return self.err(E::Unexpected, start);
        }
        let (neg, signed, body) = match tok[0] {
            b'+' => (false, true, &tok[1..]),
            b'-' => (true, true, &tok[1..]),
            _ => (false, false, tok),
        };
        if body == b"inf" || body == b"nan" {
            let v = if body == b"inf" { f64::INFINITY } else { f64::NAN };
            return Ok(Value::Float(if neg { -v } else { v }));
        }
        // 0x / 0o / 0b: unsigned, lowercase prefix.
        if body.len() >= 2 && body[0] == b'0' && matches!(body[1], b'x' | b'o' | b'b') {
            if signed {
                return bad(self);
            }
            let radix: u64 = match body[1] {
                b'x' => 16,
                b'o' => 8,
                _ => 2,
            };
            let digits = &body[2..];
            let mut v: u64 = 0;
            let mut prev_digit = false;
            for &c in digits {
                if c == b'_' {
                    if !prev_digit {
                        return bad(self);
                    }
                    prev_digit = false;
                    continue;
                }
                let d = match hex_val(c) {
                    Some(d) if (d as u64) < radix => d as u64,
                    _ => return bad(self),
                };
                prev_digit = true;
                v = match v.checked_mul(radix).and_then(|v| v.checked_add(d)) {
                    Some(v) if v <= i64::MAX as u64 => v,
                    _ => return self.err(E::IntegerOutOfRange, start),
                };
            }
            if !prev_digit {
                return bad(self);
            }
            let v = v as i64;
            if v > (1i64 << 53) - 1 {
                self.observe(MarkKind::BigInteger(v), start, self.pos);
            }
            return Ok(Value::Integer(v));
        }
        // dec-int: "0" or [1-9] (DIGIT / "_" DIGIT)*
        let mut i = 0;
        let int_ok = |i: &mut usize| -> bool {
            match body.get(*i) {
                Some(b'0') => {
                    *i += 1;
                    true
                }
                Some(b'1'..=b'9') => {
                    *i += 1;
                    digits_tail(body, i)
                }
                _ => false,
            }
        };
        if !int_ok(&mut i) {
            return bad(self);
        }
        let int_end = i;
        let mut is_float = false;
        if body.get(i) == Some(&b'.') {
            i += 1;
            if !zero_prefixable(body, &mut i) {
                return bad(self);
            }
            is_float = true;
        }
        if matches!(body.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(body.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            if !zero_prefixable(body, &mut i) {
                return bad(self);
            }
            is_float = true;
        }
        if i != body.len() {
            return bad(self);
        }
        if is_float {
            let mut buf = String::with_capacity(tok.len());
            for &c in tok {
                if c != b'_' {
                    buf.push(c as char);
                }
            }
            let f: f64 = match buf.parse() {
                Ok(f) => f,
                Err(_) => return bad(self),
            };
            if f.is_infinite() {
                self.observe(MarkKind::FloatOverflow, start, self.pos);
            } else if f == 0.0 && f.is_sign_negative() {
                self.observe(MarkKind::NegativeZeroFloat, start, self.pos);
            }
            return Ok(Value::Float(f));
        }
        // Integer: accumulate the magnitude, allowing 2^63 only when negative.
        let limit: u64 = if neg { 1u64 << 63 } else { i64::MAX as u64 };
        let mut m: u64 = 0;
        for &c in &body[..int_end] {
            if c == b'_' {
                continue;
            }
            m = match m.checked_mul(10).and_then(|m| m.checked_add((c - b'0') as u64)) {
                Some(m) if m <= limit => m,
                _ => return self.err(E::IntegerOutOfRange, start),
            };
        }
        let v = if neg { (m as i64).wrapping_neg() } else { m as i64 };
        if m > (1u64 << 53) - 1 {
            self.observe(MarkKind::BigInteger(v), start, self.pos);
        }
        Ok(Value::Integer(v))
    }

    // ---- dates and times -----------------------------------------------

    fn digits(&mut self, n: usize) -> R<u32> {
        let mut v = 0;
        for k in 0..n {
            match self.peek_at(k) {
                Some(c) if c.is_ascii_digit() => v = v * 10 + (c - b'0') as u32,
                _ => return self.err(E::InvalidDatetime, self.pos + k),
            }
        }
        self.pos += n;
        Ok(v)
    }

    fn expect_dt(&mut self, c: u8) -> R<()> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            self.err(E::InvalidDatetime, self.pos)
        }
    }

    fn datetime(&mut self) -> R<Value> {
        let start = self.pos;
        let mut dt = Datetime { date: None, time: None, offset: None, neg_zero: false };
        let b = &self.b[start..];
        if b.len() >= 5 && b[4] == b'-' {
            let year = self.digits(4)?;
            self.expect_dt(b'-')?;
            let month = self.digits(2)?;
            self.expect_dt(b'-')?;
            let day = self.digits(2)?;
            if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
                return self.err(E::InvalidDatetime, start);
            }
            if year == 0 {
                self.observe(MarkKind::YearZero, start, start + 4);
            }
            dt.date = Some(Date { year: year as u16, month: month as u8, day: day as u8 });
            match self.peek() {
                Some(b'T') => self.pos += 1,
                Some(b't') => {
                    self.observe(MarkKind::LowercaseDelim, self.pos, self.pos + 1);
                    self.pos += 1;
                }
                Some(b' ') if matches!(self.peek_at(1), Some(b'0'..=b'9')) && matches!(self.peek_at(2), Some(b'0'..=b'9')) && self.peek_at(3) == Some(b':') => {
                    self.pos += 1;
                }
                _ => return Ok(Value::Datetime(dt)),
            }
        }
        let tstart = self.pos;
        let hour = self.digits(2)?;
        self.expect_dt(b':')?;
        let minute = self.digits(2)?;
        let mut second = 0;
        let mut nanosecond = 0;
        if self.peek() == Some(b':') {
            self.pos += 1;
            second = self.digits(2)?;
            if self.peek() == Some(b'.') {
                self.pos += 1;
                let f0 = self.pos;
                while let Some(b'0'..=b'9') = self.peek() {
                    self.pos += 1;
                }
                let nd = self.pos - f0;
                if nd == 0 {
                    return self.err(E::InvalidDatetime, f0);
                }
                for k in 0..9 {
                    let d = if k < nd { (self.b[f0 + k] - b'0') as u32 } else { 0 };
                    nanosecond = nanosecond * 10 + d;
                }
                self.observe(MarkKind::Fraction(nd.min(255) as u8), f0, self.pos);
            }
        } else {
            self.feature(Feature::TimeWithoutSeconds, self.pos, self.pos)?;
        }
        if hour > 23 || minute > 59 || second > 60 {
            return self.err(E::InvalidDatetime, tstart);
        }
        if second == 60 {
            self.observe(MarkKind::LeapSecond, tstart, self.pos);
        }
        dt.time = Some(Time { hour: hour as u8, minute: minute as u8, second: second as u8, nanosecond });
        if dt.date.is_some() {
            match self.peek() {
                Some(b'Z') => {
                    self.pos += 1;
                    dt.offset = Some(Offset::Z);
                }
                Some(b'z') => {
                    self.observe(MarkKind::LowercaseDelim, self.pos, self.pos + 1);
                    self.pos += 1;
                    dt.offset = Some(Offset::Z);
                }
                Some(sign @ (b'+' | b'-')) => {
                    let ostart = self.pos;
                    self.pos += 1;
                    let oh = self.digits(2)?;
                    self.expect_dt(b':')?;
                    let om = self.digits(2)?;
                    if oh > 23 || om > 59 {
                        return self.err(E::InvalidDatetime, ostart);
                    }
                    let m = (oh * 60 + om) as i16;
                    if sign == b'-' && m == 0 {
                        dt.neg_zero = true;
                    }
                    dt.offset = Some(Offset::Minutes(if sign == b'-' { -m } else { m }));
                }
                _ => {}
            }
        }
        Ok(Value::Datetime(dt))
    }
}

/// After a leading digit: (DIGIT / "_" DIGIT)*.
fn digits_tail(b: &[u8], i: &mut usize) -> bool {
    loop {
        match b.get(*i) {
            Some(b'0'..=b'9') => *i += 1,
            Some(b'_') => match b.get(*i + 1) {
                Some(b'0'..=b'9') => *i += 2,
                _ => return false,
            },
            _ => return true,
        }
    }
}

/// DIGIT *( DIGIT / "_" DIGIT )
fn zero_prefixable(b: &[u8], i: &mut usize) -> bool {
    match b.get(*i) {
        Some(b'0'..=b'9') => {
            *i += 1;
            digits_tail(b, i)
        }
        _ => false,
    }
}

fn navigate<'t>(mut t: &'t mut Table, path: &[usize]) -> &'t mut Table {
    for &i in path {
        t = match t.entry_mut(i) {
            Value::Table(sub) => sub,
            Value::Array(arr) => match arr.last_mut() {
                Some(Value::Table(sub)) => sub,
                _ => unreachable!("header paths only cross arrays of tables"),
            },
            _ => unreachable!("header paths only cross tables"),
        };
    }
    t
}
