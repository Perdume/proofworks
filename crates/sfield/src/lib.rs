//! Zero-dependency HTTP Structured Field Values parser and serializer.
//!
//! Implements [RFC 8941](https://www.rfc-editor.org/rfc/rfc8941) — the data
//! model behind modern HTTP headers such as `Cache-Status`, `Priority`,
//! `Accept-CH`, `Client-Hint` headers and `Signature`/`Signature-Input`.
//! A field value is parsed into one of three top-level types — an [`Item`], a
//! [`List`], or a [`Dictionary`] — and any parsed value re-serializes to the
//! canonical form defined by the RFC.
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies. It passes the
//! official `httpwg/structured-field-tests` conformance suite with no
//! mismatch (parse and serialize checked together: every accepted input
//! re-serializes to the suite's canonical string, every rejected input fails).
//!
//! # Example
//! ```
//! use sfield::{parse_dictionary, serialize_dictionary, BareItem, Member};
//!
//! let d = parse_dictionary("a=1,  b=?0, c; x=:aGk=:").unwrap();
//! assert_eq!(d.entries.len(), 3);
//! // Canonical form collapses whitespace and applies the boolean shorthand.
//! assert_eq!(serialize_dictionary(&d).unwrap(), "a=1, b=?0, c;x=:aGk=:");
//!
//! match &d.entries[0].1 {
//!     Member::Item(it) => assert_eq!(it.value, BareItem::Integer(1)),
//!     _ => panic!(),
//! }
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

// ---------------------------------------------------------------------------
// Data model (RFC 8941 §3)
// ---------------------------------------------------------------------------

/// A fixed-point decimal with at most 12 integer digits and 3 fractional
/// digits, stored as an exact count of thousandths (`value * 1000`). This
/// avoids binary floating point entirely, so values round-trip exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal {
    millis: i64,
}

impl Decimal {
    /// Build a decimal from an exact count of thousandths (`value * 1000`).
    pub const fn from_millis(millis: i64) -> Self {
        Decimal { millis }
    }

    /// Build a decimal with no fractional part.
    pub const fn from_integer(value: i64) -> Self {
        Decimal { millis: value * 1000 }
    }

    /// The value as an exact count of thousandths (`value * 1000`).
    pub const fn millis(self) -> i64 {
        self.millis
    }
}

/// A bare item: the leaf value under an [`Item`], an inner-list member, or a
/// parameter (RFC 8941 §3.3).
#[derive(Clone, Debug, PartialEq)]
pub enum BareItem {
    /// An integer in `-999_999_999_999_999..=999_999_999_999_999`.
    Integer(i64),
    /// A fixed-point decimal.
    Decimal(Decimal),
    /// A string of printable ASCII (`0x20..=0x7E`).
    String(String),
    /// A token (`sh-token`): starts with ALPHA or `*`.
    Token(String),
    /// A byte sequence, carried as raw bytes (serialized as base64).
    ByteSeq(Vec<u8>),
    /// A boolean.
    Boolean(bool),
}

/// An ordered list of parameters attached to an item or inner list
/// (RFC 8941 §3.1.2). Keys are unique; a later duplicate overwrites the value
/// in place.
pub type Parameters = Vec<(String, BareItem)>;

/// A bare item together with its parameters (RFC 8941 §3.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The bare value.
    pub value: BareItem,
    /// The attached parameters.
    pub params: Parameters,
}

impl Item {
    /// An item with no parameters.
    pub fn new(value: BareItem) -> Self {
        Item { value, params: Parameters::new() }
    }
}

/// An inner list: a parenthesised sequence of items, plus its own parameters
/// (RFC 8941 §3.1.1).
#[derive(Clone, Debug, PartialEq)]
pub struct InnerList {
    /// The member items.
    pub items: Vec<Item>,
    /// Parameters attached to the inner list itself.
    pub params: Parameters,
}

/// A member of a [`List`] or value of a [`Dictionary`] entry: either a single
/// item or an inner list.
#[derive(Clone, Debug, PartialEq)]
pub enum Member {
    /// A single item.
    Item(Item),
    /// An inner list.
    InnerList(InnerList),
}

/// A list of members (RFC 8941 §3.1).
pub type List = Vec<Member>;

/// An ordered map of keys to members (RFC 8941 §3.2). Keys are unique and keep
/// their first-seen position; a later duplicate overwrites the value.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dictionary {
    /// The entries, in order.
    pub entries: Vec<(String, Member)>,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A reason a field value could not be parsed, or a value could not be
/// serialized to canonical form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Input remained after the value was parsed.
    TrailingData,
    /// A list/dictionary member was not followed by a comma.
    ExpectedComma,
    /// A list/dictionary ended with a trailing comma.
    TrailingComma,
    /// A bare item did not start with a recognised type.
    BareItem,
    /// An integer or decimal was malformed or out of range.
    Number,
    /// A string contained a disallowed character or escape.
    StringSyntax,
    /// A string was not terminated by a closing quote.
    StringUnterminated,
    /// A token could not be serialized (invalid characters).
    Token,
    /// A byte sequence was not terminated by a closing colon.
    ByteSeqUnterminated,
    /// A byte sequence held a non-base64 character or invalid base64.
    Base64,
    /// A boolean was not `?0` or `?1`.
    Boolean,
    /// A key did not match the key grammar.
    Key,
    /// An inner list was not terminated by `)`.
    InnerListUnterminated,
    /// An inner-list member was not separated by a space.
    InnerListSeparator,
}

// ---------------------------------------------------------------------------
// Parsing (RFC 8941 §4.2)
// ---------------------------------------------------------------------------

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(b: &'a [u8]) -> Self {
        Parser { b, i: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.b.get(self.i).copied();
        if c.is_some() {
            self.i += 1;
        }
        c
    }

    fn eof(&self) -> bool {
        self.i >= self.b.len()
    }

    /// Discard leading SP (0x20) only — the top-level wrapper (§4.2).
    fn skip_sp(&mut self) {
        while self.peek() == Some(b' ') {
            self.i += 1;
        }
    }

    /// Discard leading OWS (SP / HTAB) — list and dictionary separators.
    fn skip_ows(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t')) {
            self.i += 1;
        }
    }

    // §4.2.1
    fn list(&mut self) -> Result<List, Error> {
        let mut members = List::new();
        while !self.eof() {
            members.push(self.item_or_inner_list()?);
            self.skip_ows();
            if self.eof() {
                return Ok(members);
            }
            if self.bump() != Some(b',') {
                return Err(Error::ExpectedComma);
            }
            self.skip_ows();
            if self.eof() {
                return Err(Error::TrailingComma);
            }
        }
        Ok(members)
    }

    // §4.2.1.1
    fn item_or_inner_list(&mut self) -> Result<Member, Error> {
        if self.peek() == Some(b'(') {
            Ok(Member::InnerList(self.inner_list()?))
        } else {
            Ok(Member::Item(self.item()?))
        }
    }

    // §4.2.1.2
    fn inner_list(&mut self) -> Result<InnerList, Error> {
        self.bump(); // consume '('
        let mut items = Vec::new();
        loop {
            self.skip_sp();
            if self.eof() {
                return Err(Error::InnerListUnterminated);
            }
            if self.peek() == Some(b')') {
                self.bump();
                let params = self.params()?;
                return Ok(InnerList { items, params });
            }
            items.push(self.item()?);
            match self.peek() {
                Some(b' ') | Some(b')') => {}
                _ => return Err(Error::InnerListSeparator),
            }
        }
    }

    // §4.2.2
    fn dict(&mut self) -> Result<Dictionary, Error> {
        let mut entries: Vec<(String, Member)> = Vec::new();
        while !self.eof() {
            let key = self.key()?;
            let member = if self.peek() == Some(b'=') {
                self.bump();
                self.item_or_inner_list()?
            } else {
                Member::Item(Item { value: BareItem::Boolean(true), params: self.params()? })
            };
            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 = member,
                None => entries.push((key, member)),
            }
            self.skip_ows();
            if self.eof() {
                return Ok(Dictionary { entries });
            }
            if self.bump() != Some(b',') {
                return Err(Error::ExpectedComma);
            }
            self.skip_ows();
            if self.eof() {
                return Err(Error::TrailingComma);
            }
        }
        Ok(Dictionary { entries })
    }

    // §4.2.3
    fn item(&mut self) -> Result<Item, Error> {
        let value = self.bare_item()?;
        let params = self.params()?;
        Ok(Item { value, params })
    }

    // §4.2.3.1
    fn bare_item(&mut self) -> Result<BareItem, Error> {
        match self.peek() {
            Some(b'-') => self.number(),
            Some(c) if c.is_ascii_digit() => self.number(),
            Some(b'"') => self.string(),
            Some(b':') => self.byte_seq(),
            Some(b'?') => self.boolean(),
            Some(b'*') => self.token(),
            Some(c) if c.is_ascii_alphabetic() => self.token(),
            _ => Err(Error::BareItem),
        }
    }

    // §4.2.3.2
    fn params(&mut self) -> Result<Parameters, Error> {
        let mut out: Parameters = Vec::new();
        while self.peek() == Some(b';') {
            self.bump();
            self.skip_sp();
            let key = self.key()?;
            let value = if self.peek() == Some(b'=') {
                self.bump();
                self.bare_item()?
            } else {
                BareItem::Boolean(true)
            };
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some(e) => e.1 = value,
                None => out.push((key, value)),
            }
        }
        Ok(out)
    }

    // §4.2.3.3
    fn key(&mut self) -> Result<String, Error> {
        match self.peek() {
            Some(c) if c.is_ascii_lowercase() || c == b'*' => {}
            _ => return Err(Error::Key),
        }
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'.' | b'*') {
                s.push(c as char);
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(s)
    }

    // §4.2.4
    fn number(&mut self) -> Result<BareItem, Error> {
        let neg = if self.peek() == Some(b'-') {
            self.bump();
            true
        } else {
            false
        };
        match self.peek() {
            Some(c) if c.is_ascii_digit() => {}
            _ => return Err(Error::Number),
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut is_decimal = false;
        let mut dot_at = 0usize;
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_digit() => {
                    self.bump();
                    buf.push(c);
                }
                Some(b'.') if !is_decimal => {
                    if buf.len() > 12 {
                        return Err(Error::Number);
                    }
                    self.bump();
                    dot_at = buf.len();
                    buf.push(b'.');
                    is_decimal = true;
                }
                _ => break,
            }
            if !is_decimal && buf.len() > 15 {
                return Err(Error::Number);
            }
            if is_decimal && buf.len() > 16 {
                return Err(Error::Number);
            }
        }
        if !is_decimal {
            let mut v: i64 = 0;
            for &c in &buf {
                v = v * 10 + (c - b'0') as i64;
            }
            Ok(BareItem::Integer(if neg { -v } else { v }))
        } else {
            if *buf.last().unwrap() == b'.' {
                return Err(Error::Number);
            }
            let frac_len = buf.len() - dot_at - 1;
            if frac_len > 3 {
                return Err(Error::Number);
            }
            let mut int_v: i64 = 0;
            for &c in &buf[..dot_at] {
                int_v = int_v * 10 + (c - b'0') as i64;
            }
            let mut frac_v: i64 = 0;
            for &c in &buf[dot_at + 1..] {
                frac_v = frac_v * 10 + (c - b'0') as i64;
            }
            let scale = match frac_len {
                1 => 100,
                2 => 10,
                _ => 1,
            };
            let millis = int_v * 1000 + frac_v * scale;
            Ok(BareItem::Decimal(Decimal { millis: if neg { -millis } else { millis } }))
        }
    }

    // §4.2.5
    fn string(&mut self) -> Result<BareItem, Error> {
        self.bump(); // opening quote
        let mut s = String::new();
        while let Some(c) = self.bump() {
            if c == b'\\' {
                match self.bump() {
                    Some(b'"') => s.push('"'),
                    Some(b'\\') => s.push('\\'),
                    _ => return Err(Error::StringSyntax),
                }
            } else if c == b'"' {
                return Ok(BareItem::String(s));
            } else if c <= 0x1f || c >= 0x7f {
                return Err(Error::StringSyntax);
            } else {
                s.push(c as char);
            }
        }
        Err(Error::StringUnterminated)
    }

    // §4.2.6
    fn token(&mut self) -> Result<BareItem, Error> {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if is_tchar(c) || c == b':' || c == b'/' {
                s.push(c as char);
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(BareItem::Token(s))
    }

    // §4.2.7
    fn byte_seq(&mut self) -> Result<BareItem, Error> {
        self.bump(); // opening ':'
        let start = self.i;
        while let Some(c) = self.peek() {
            if c == b':' {
                break;
            }
            self.i += 1;
        }
        if self.peek() != Some(b':') {
            return Err(Error::ByteSeqUnterminated);
        }
        let raw = &self.b[start..self.i];
        self.bump(); // closing ':'
        for &c in raw {
            if !(c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=') {
                return Err(Error::Base64);
            }
        }
        Ok(BareItem::ByteSeq(b64_decode(raw)?))
    }

    // §4.2.8
    fn boolean(&mut self) -> Result<BareItem, Error> {
        self.bump(); // '?'
        match self.bump() {
            Some(b'1') => Ok(BareItem::Boolean(true)),
            Some(b'0') => Ok(BareItem::Boolean(false)),
            _ => Err(Error::Boolean),
        }
    }
}

/// Parse a field value as an [`Item`] (RFC 8941 §4.2, field type "item").
pub fn parse_item(input: &str) -> Result<Item, Error> {
    let mut p = Parser::new(input.as_bytes());
    p.skip_sp();
    let it = p.item()?;
    p.skip_sp();
    if !p.eof() {
        return Err(Error::TrailingData);
    }
    Ok(it)
}

/// Parse a field value as a [`List`] (RFC 8941 §4.2, field type "list").
pub fn parse_list(input: &str) -> Result<List, Error> {
    let mut p = Parser::new(input.as_bytes());
    p.skip_sp();
    let l = p.list()?;
    p.skip_sp();
    if !p.eof() {
        return Err(Error::TrailingData);
    }
    Ok(l)
}

/// Parse a field value as a [`Dictionary`] (RFC 8941 §4.2, field type
/// "dictionary").
pub fn parse_dictionary(input: &str) -> Result<Dictionary, Error> {
    let mut p = Parser::new(input.as_bytes());
    p.skip_sp();
    let d = p.dict()?;
    p.skip_sp();
    if !p.eof() {
        return Err(Error::TrailingData);
    }
    Ok(d)
}

// ---------------------------------------------------------------------------
// Serialization (RFC 8941 §4.1)
// ---------------------------------------------------------------------------

/// Serialize an [`Item`] to its canonical form.
pub fn serialize_item(it: &Item) -> Result<String, Error> {
    let mut out = String::new();
    ser_bare(&it.value, &mut out)?;
    ser_params(&it.params, &mut out)?;
    Ok(out)
}

/// Serialize a [`List`] to its canonical form.
pub fn serialize_list(l: &List) -> Result<String, Error> {
    let mut out = String::new();
    for (idx, m) in l.iter().enumerate() {
        ser_member(m, &mut out)?;
        if idx + 1 < l.len() {
            out.push_str(", ");
        }
    }
    Ok(out)
}

/// Serialize a [`Dictionary`] to its canonical form.
pub fn serialize_dictionary(d: &Dictionary) -> Result<String, Error> {
    let mut out = String::new();
    for (idx, (k, m)) in d.entries.iter().enumerate() {
        ser_key(k, &mut out)?;
        match m {
            Member::Item(it) if it.value == BareItem::Boolean(true) => {
                ser_params(&it.params, &mut out)?;
            }
            _ => {
                out.push('=');
                ser_member(m, &mut out)?;
            }
        }
        if idx + 1 < d.entries.len() {
            out.push_str(", ");
        }
    }
    Ok(out)
}

fn ser_member(m: &Member, out: &mut String) -> Result<(), Error> {
    match m {
        Member::Item(it) => {
            ser_bare(&it.value, out)?;
            ser_params(&it.params, out)
        }
        Member::InnerList(il) => {
            out.push('(');
            for (idx, it) in il.items.iter().enumerate() {
                ser_bare(&it.value, out)?;
                ser_params(&it.params, out)?;
                if idx + 1 < il.items.len() {
                    out.push(' ');
                }
            }
            out.push(')');
            ser_params(&il.params, out)
        }
    }
}

fn ser_params(p: &Parameters, out: &mut String) -> Result<(), Error> {
    for (k, v) in p {
        out.push(';');
        ser_key(k, out)?;
        if *v != BareItem::Boolean(true) {
            out.push('=');
            ser_bare(v, out)?;
        }
    }
    Ok(())
}

fn ser_key(k: &str, out: &mut String) -> Result<(), Error> {
    let b = k.as_bytes();
    match b.first() {
        Some(&c) if c.is_ascii_lowercase() || c == b'*' => {}
        _ => return Err(Error::Key),
    }
    for &c in b {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'.' | b'*')) {
            return Err(Error::Key);
        }
    }
    out.push_str(k);
    Ok(())
}

fn ser_bare(v: &BareItem, out: &mut String) -> Result<(), Error> {
    match v {
        BareItem::Integer(n) => {
            if *n < -999_999_999_999_999 || *n > 999_999_999_999_999 {
                return Err(Error::Number);
            }
            let _ = write!(out, "{n}");
            Ok(())
        }
        BareItem::Decimal(d) => ser_decimal(*d, out),
        BareItem::String(s) => {
            let b = s.as_bytes();
            out.push('"');
            for &c in b {
                if c <= 0x1f || c >= 0x7f {
                    return Err(Error::StringSyntax);
                }
                if c == b'"' || c == b'\\' {
                    out.push('\\');
                }
                out.push(c as char);
            }
            out.push('"');
            Ok(())
        }
        BareItem::Token(t) => {
            let b = t.as_bytes();
            match b.first() {
                Some(&c) if c.is_ascii_alphabetic() || c == b'*' => {}
                _ => return Err(Error::Token),
            }
            for &c in b {
                if !(is_tchar(c) || c == b':' || c == b'/') {
                    return Err(Error::Token);
                }
            }
            out.push_str(t);
            Ok(())
        }
        BareItem::ByteSeq(bytes) => {
            out.push(':');
            b64_encode(bytes, out);
            out.push(':');
            Ok(())
        }
        BareItem::Boolean(b) => {
            out.push_str(if *b { "?1" } else { "?0" });
            Ok(())
        }
    }
}

// §4.1.5
fn ser_decimal(d: Decimal, out: &mut String) -> Result<(), Error> {
    let neg = d.millis < 0;
    let m = d.millis.unsigned_abs();
    let int_part = m / 1000;
    if int_part > 999_999_999_999 {
        return Err(Error::Number);
    }
    let frac = (m % 1000) as u32;
    let digits = [
        b'0' + (frac / 100) as u8,
        b'0' + (frac / 10 % 10) as u8,
        b'0' + (frac % 10) as u8,
    ];
    let mut flen = 3usize;
    while flen > 1 && digits[flen - 1] == b'0' {
        flen -= 1;
    }
    if neg {
        out.push('-');
    }
    let _ = write!(out, "{int_part}");
    out.push('.');
    for &c in &digits[..flen] {
        out.push(c as char);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn is_tchar(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8], out: &mut String) {
    let mut chunks = data.chunks_exact(3);
    for ch in chunks.by_ref() {
        let n = (ch[0] as u32) << 16 | (ch[1] as u32) << 8 | ch[2] as u32;
        out.push(B64[(n >> 18 & 63) as usize] as char);
        out.push(B64[(n >> 12 & 63) as usize] as char);
        out.push(B64[(n >> 6 & 63) as usize] as char);
        out.push(B64[(n & 63) as usize] as char);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(B64[(n >> 18 & 63) as usize] as char);
            out.push(B64[(n >> 12 & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = (rem[0] as u32) << 16 | (rem[1] as u32) << 8;
            out.push(B64[(n >> 18 & 63) as usize] as char);
            out.push(B64[(n >> 12 & 63) as usize] as char);
            out.push(B64[(n >> 6 & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
}

/// Strict standard-alphabet base64 decode: length must be a multiple of 4,
/// padding only at the very end, and padding bits must be zero.
fn b64_decode(s: &[u8]) -> Result<Vec<u8>, Error> {
    if s.len() % 4 != 0 {
        return Err(Error::Base64);
    }
    let val = |c: u8| -> i32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as i32,
            b'a'..=b'z' => (c - b'a' + 26) as i32,
            b'0'..=b'9' => (c - b'0' + 52) as i32,
            b'+' => 62,
            b'/' => 63,
            _ => -1,
        }
    };
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut i = 0;
    while i < s.len() {
        let chunk = [s[i], s[i + 1], s[i + 2], s[i + 3]];
        i += 4;
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        if pad > 0 {
            if i != s.len() || pad > 2 {
                return Err(Error::Base64);
            }
            // Padding must be a trailing run; data chars must not be '='.
            for k in (4 - pad)..4 {
                if chunk[k] != b'=' {
                    return Err(Error::Base64);
                }
            }
            for k in 0..(4 - pad) {
                if chunk[k] == b'=' {
                    return Err(Error::Base64);
                }
            }
        }
        let n = 4 - pad;
        let mut acc: u32 = 0;
        for k in 0..n {
            let d = val(chunk[k]);
            if d < 0 {
                return Err(Error::Base64);
            }
            acc |= (d as u32) << (18 - 6 * k);
        }
        match pad {
            0 => {
                out.push((acc >> 16) as u8);
                out.push((acc >> 8) as u8);
                out.push(acc as u8);
            }
            1 => {
                if acc & 0xff != 0 {
                    return Err(Error::Base64);
                }
                out.push((acc >> 16) as u8);
                out.push((acc >> 8) as u8);
            }
            _ => {
                if acc & 0xffff != 0 {
                    return Err(Error::Base64);
                }
                out.push((acc >> 16) as u8);
            }
        }
    }
    Ok(out)
}
