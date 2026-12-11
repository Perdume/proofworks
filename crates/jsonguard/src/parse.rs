//! Strict RFC 8259 recursive-descent parser producing a lossless [`Value`],
//! and [`validate`], the same judgement without a value and without a limit
//! on depth.
//!
//! Numbers keep their exact source token (never pre-rounded to `f64`). Strings
//! decode to UTF-16 code units so that `\uXXXX` escapes — including unpaired
//! surrogates — round-trip losslessly; [`crate::hazards`] is what warns about
//! them. `NaN`/`Infinity` are rejected (they are not JSON). At most
//! [`MAX_DEPTH`] arrays and objects may be open at once, which keeps
//! adversarial nesting from overflowing the stack.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{classify_number, NumberKind};

/// How many arrays and objects may be open at once for [`parse`] to read a
/// document. The bracket that would open one more is
/// [`ErrorKind::DepthLimit`], whatever follows it. RFC 8259 (section 9) lets
/// an implementation set such a limit; [`crate::hazards`] has none.
pub const MAX_DEPTH: usize = 128;

/// A parsed JSON value. Objects preserve key order and duplicates.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Number),
    /// UTF-16 code units (lossless; may contain unpaired surrogates).
    String(Vec<u16>),
    Array(Vec<Value>),
    Object(Vec<(Vec<u16>, Value)>),
}

/// A numeric value kept as its exact source token plus a cross-parser class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number {
    pub raw: String,
    pub kind: NumberKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorKind {
    UnexpectedChar,
    UnexpectedEnd,
    InvalidNumber,
    InvalidString,
    InvalidEscape,
    ControlChar,
    InvalidUtf8,
    TrailingData,
    DepthLimit,
    InvalidLiteral,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Error {
    pub kind: ErrorKind,
    pub pos: usize,
}

/// Parse a complete JSON document (strict RFC 8259). Rejects trailing data,
/// leading zeros, `NaN`/`Infinity`, bare control characters and invalid UTF-8.
pub fn parse(doc: &[u8]) -> Result<Value, Error> {
    let mut p = Parser { d: doc, i: 0 };
    p.skip_ws();
    let v = p.value(0)?;
    p.skip_ws();
    if p.i != doc.len() {
        return Err(p.err(ErrorKind::TrailingData));
    }
    Ok(v)
}

/// Whether `doc` is a complete JSON document (strict RFC 8259), however
/// deeply it nests: [`parse`] without the value and without its limit of
/// [`MAX_DEPTH`] levels.
///
/// The arrays and objects that are open are kept in a list, one byte each,
/// not on the call stack, so a document of any depth is read in time and
/// memory in proportion to its length; nothing it holds is copied. Scalars
/// are read by the code [`parse`] reads them with, in the same order, so the
/// two agree on every document but one that [`parse`] refuses for its depth:
///
/// - a document [`parse`] reads is `Ok`;
/// - a document [`parse`] refuses for any other reason gets the same
///   [`Error`], the same kind at the same byte;
/// - a document [`parse`] refuses with [`ErrorKind::DepthLimit`] is read on,
///   and gets the answer of a parser without that limit. This function never
///   returns [`ErrorKind::DepthLimit`].
///
/// RFC 8259 sets no limit on nesting (section 9 lets each parser set its
/// own), so a document past [`MAX_DEPTH`] levels is still JSON; whether the
/// parsers that will read it go that deep is [`crate::Hazard::DeepNesting`].
pub fn validate(doc: &[u8]) -> Result<(), Error> {
    let mut p = Parser { d: doc, i: 0 };
    // The closing bracket of each array and object that is open.
    let mut open: Vec<u8> = Vec::new();
    p.skip_ws();
    'value: loop {
        // One value, as `Parser::value` reads it at any depth.
        p.skip_ws();
        match p.peek()? {
            b'{' => {
                p.i += 1;
                p.skip_ws();
                if p.peek()? == b'}' {
                    p.i += 1;
                } else {
                    open.push(b'}');
                    p.member_name(|_| {})?;
                    continue 'value;
                }
            }
            b'[' => {
                p.i += 1;
                p.skip_ws();
                if p.peek()? == b']' {
                    p.i += 1;
                } else {
                    open.push(b']');
                    continue 'value;
                }
            }
            b'"' => p.string_units(|_| {})?,
            b't' => p.literal_text(b"true")?,
            b'f' => p.literal_text(b"false")?,
            b'n' => p.literal_text(b"null")?,
            b'-' | b'0'..=b'9' => {
                p.number_token()?;
            }
            _ => return Err(p.err(ErrorKind::UnexpectedChar)),
        }
        // The value has ended: go on in the containers around it, as
        // `Parser::object` and `Parser::array` do after a member or an element.
        while let Some(&close) = open.last() {
            p.skip_ws();
            match p.peek()? {
                b',' => {
                    p.i += 1;
                    if close == b'}' {
                        p.member_name(|_| {})?;
                    }
                    continue 'value;
                }
                c if c == close => {
                    p.i += 1;
                    open.pop();
                }
                _ => return Err(p.err(ErrorKind::UnexpectedChar)),
            }
        }
        break;
    }
    p.skip_ws();
    if p.i != doc.len() {
        return Err(p.err(ErrorKind::TrailingData));
    }
    Ok(())
}

struct Parser<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, kind: ErrorKind) -> Error {
        Error { kind, pos: self.i }
    }

    fn skip_ws(&mut self) {
        while self.i < self.d.len() && matches!(self.d[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Result<u8, Error> {
        self.d.get(self.i).copied().ok_or(self.err(ErrorKind::UnexpectedEnd))
    }

    /// `depth`: how many arrays and objects are open around this value.
    fn value(&mut self, depth: usize) -> Result<Value, Error> {
        self.skip_ws();
        match self.peek()? {
            b'{' | b'[' if depth == MAX_DEPTH => Err(self.err(ErrorKind::DepthLimit)),
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => Ok(Value::String(self.string()?)),
            b't' => self.literal_text(b"true").map(|()| Value::Bool(true)),
            b'f' => self.literal_text(b"false").map(|()| Value::Bool(false)),
            b'n' => self.literal_text(b"null").map(|()| Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.err(ErrorKind::UnexpectedChar)),
        }
    }

    /// `true`, `false` or `null`, spelled out in full.
    fn literal_text(&mut self, lit: &[u8]) -> Result<(), Error> {
        if self.d[self.i..].starts_with(lit) {
            self.i += lit.len();
            Ok(())
        } else {
            Err(self.err(ErrorKind::InvalidLiteral))
        }
    }

    /// A member's name and the colon after it, up to where its value starts,
    /// with each UTF-16 code unit of the name handed to `push`.
    fn member_name(&mut self, push: impl FnMut(u16)) -> Result<(), Error> {
        self.skip_ws();
        if self.peek()? != b'"' {
            return Err(self.err(ErrorKind::UnexpectedChar));
        }
        self.string_units(push)?;
        self.skip_ws();
        if self.peek()? != b':' {
            return Err(self.err(ErrorKind::UnexpectedChar));
        }
        self.i += 1;
        Ok(())
    }

    fn object(&mut self, depth: usize) -> Result<Value, Error> {
        self.i += 1; // {
        let mut members = Vec::new();
        self.skip_ws();
        if self.peek()? == b'}' {
            self.i += 1;
            return Ok(Value::Object(members));
        }
        loop {
            let mut key = Vec::new();
            self.member_name(|unit| key.push(unit))?;
            let val = self.value(depth + 1)?;
            members.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                }
                b'}' => {
                    self.i += 1;
                    return Ok(Value::Object(members));
                }
                _ => return Err(self.err(ErrorKind::UnexpectedChar)),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, Error> {
        self.i += 1; // [
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek()? == b']' {
            self.i += 1;
            return Ok(Value::Array(items));
        }
        loop {
            let val = self.value(depth + 1)?;
            items.push(val);
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.i += 1;
                }
                b']' => {
                    self.i += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.err(ErrorKind::UnexpectedChar)),
            }
        }
    }

    fn string(&mut self) -> Result<Vec<u16>, Error> {
        let mut out: Vec<u16> = Vec::new();
        self.string_units(|unit| out.push(unit))?;
        Ok(out)
    }

    /// A string, from its opening quote to past its closing one, with each
    /// UTF-16 code unit it holds handed to `push`.
    fn string_units(&mut self, mut push: impl FnMut(u16)) -> Result<(), Error> {
        self.i += 1; // opening "
        loop {
            let b = self.peek()?;
            match b {
                b'"' => {
                    self.i += 1;
                    return Ok(());
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.peek()?;
                    match e {
                        b'"' => push(b'"' as u16),
                        b'\\' => push(b'\\' as u16),
                        b'/' => push(b'/' as u16),
                        b'b' => push(0x08),
                        b'f' => push(0x0C),
                        b'n' => push(0x0A),
                        b'r' => push(0x0D),
                        b't' => push(0x09),
                        b'u' => {
                            let cu = self.hex4()?;
                            push(cu);
                            continue; // hex4 advanced past the 4 digits
                        }
                        _ => return Err(self.err(ErrorKind::InvalidEscape)),
                    }
                    self.i += 1;
                }
                0x00..=0x1F => return Err(self.err(ErrorKind::ControlChar)),
                0x00..=0x7F => {
                    push(b as u16);
                    self.i += 1;
                }
                _ => {
                    // multibyte UTF-8: decode one code point, encode to UTF-16
                    let (cp, len) = decode_utf8(&self.d[self.i..]).ok_or(self.err(ErrorKind::InvalidUtf8))?;
                    self.i += len;
                    encode_utf16(cp, &mut push);
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, Error> {
        self.i += 1; // past 'u'
        if self.i + 4 > self.d.len() {
            return Err(self.err(ErrorKind::InvalidEscape));
        }
        let mut v: u16 = 0;
        for _ in 0..4 {
            let n = match self.d[self.i] {
                b'0'..=b'9' => self.d[self.i] - b'0',
                b'a'..=b'f' => self.d[self.i] - b'a' + 10,
                b'A'..=b'F' => self.d[self.i] - b'A' + 10,
                _ => return Err(self.err(ErrorKind::InvalidEscape)),
            };
            v = (v << 4) | n as u16;
            self.i += 1;
        }
        Ok(v)
    }

    fn number(&mut self) -> Result<Value, Error> {
        let tok = self.number_token()?;
        let raw = core::str::from_utf8(tok).map_err(|_| self.err(ErrorKind::InvalidNumber))?;
        let kind = classify_number(tok);
        Ok(Value::Number(Number { raw: String::from(raw), kind }))
    }

    /// A number, as the bytes of its token.
    fn number_token(&mut self) -> Result<&'a [u8], Error> {
        let start = self.i;
        if self.peek()? == b'-' {
            self.i += 1;
        }
        // int: 0 | [1-9][0-9]*
        match self.peek()? {
            b'0' => {
                self.i += 1;
            }
            b'1'..=b'9' => {
                while self.i < self.d.len() && self.d[self.i].is_ascii_digit() {
                    self.i += 1;
                }
            }
            _ => return Err(self.err(ErrorKind::InvalidNumber)),
        }
        // frac
        if self.i < self.d.len() && self.d[self.i] == b'.' {
            self.i += 1;
            let f0 = self.i;
            while self.i < self.d.len() && self.d[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == f0 {
                return Err(self.err(ErrorKind::InvalidNumber));
            }
        }
        // exp
        if self.i < self.d.len() && (self.d[self.i] == b'e' || self.d[self.i] == b'E') {
            self.i += 1;
            if self.i < self.d.len() && (self.d[self.i] == b'+' || self.d[self.i] == b'-') {
                self.i += 1;
            }
            let e0 = self.i;
            while self.i < self.d.len() && self.d[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == e0 {
                return Err(self.err(ErrorKind::InvalidNumber));
            }
        }
        Ok(&self.d[start..self.i])
    }
}

/// Decode one UTF-8 scalar from the front of `d`; returns `(codepoint, bytes)`.
fn decode_utf8(d: &[u8]) -> Option<(u32, usize)> {
    let b0 = *d.first()?;
    if b0 < 0x80 {
        return Some((b0 as u32, 1));
    }
    // The lead bytes of RFC 3629. A continuation byte cannot start a
    // character, and neither can F5 to FF: F8 to FD led the five- and
    // six-byte forms of the old UTF-8, and with only three bits taken from
    // F8 to FC (`b0 & 0x07`) they would decode to a scalar in range.
    let (len, init) = match b0 {
        0xC0..=0xDF => (2, (b0 & 0x1F) as u32),
        0xE0..=0xEF => (3, (b0 & 0x0F) as u32),
        0xF0..=0xF4 => (4, (b0 & 0x07) as u32),
        _ => return None,
    };
    if d.len() < len {
        return None;
    }
    let mut cp = init;
    for &b in &d[1..len] {
        if b & 0xC0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | (b & 0x3F) as u32;
    }
    // reject overlong / out-of-range / surrogate scalars
    let min = match len {
        2 => 0x80,
        3 => 0x800,
        _ => 0x10000,
    };
    if cp < min || cp > 0x10FFFF || (0xD800..=0xDFFF).contains(&cp) {
        return None;
    }
    Some((cp, len))
}

fn encode_utf16(cp: u32, push: &mut impl FnMut(u16)) {
    if cp <= 0xFFFF {
        push(cp as u16);
    } else {
        let c = cp - 0x10000;
        push(0xD800 + (c >> 10) as u16);
        push(0xDC00 + (c & 0x3FF) as u16);
    }
}
