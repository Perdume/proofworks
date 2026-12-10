//! Zero-dependency [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) **JSON
//! Canonicalization Scheme (JCS)**.
//!
//! JCS turns a JSON value into a single, canonical byte sequence, so that two
//! parties that start from the same data produce identical output and can sign
//! or hash it (it underpins signed JSON such as JWS/COSE-adjacent schemes and
//! verifiable credentials). Canonicalization means: parse JSON into the IEEE-754
//! double / string / boolean / null model, then re-serialize with no
//! whitespace, object keys sorted by their UTF-16 code units, numbers formatted
//! by the ECMAScript `Number` rule, and strings with the minimal JSON escaping.
//!
//! A document outside I-JSON, which RFC 8785 takes as its input, has no
//! canonical form: [`canonicalize`] answers [`Error::DuplicateName`] for an
//! object that names a member twice, [`Error::NotADouble`] for a number
//! outside the doubles and [`Error::LoneSurrogate`] for a surrogate without
//! its pair. Past [`MAX_DEPTH`] levels of nesting it answers
//! [`Error::TooDeep`].
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies. Every build checks
//! the official `cyberphone/json-canonicalization` test vectors and a large
//! number-formatting differential against ECMAScript `JSON.stringify`.
//!
//! # Example
//! ```
//! use jcs::canonicalize;
//! let out = canonicalize(r#"{ "b": 1, "a": [2e-3, 4.50] }"#).unwrap();
//! assert_eq!(out, r#"{"a":[0.002,4.5],"b":1}"#);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// A JSON value in the RFC 8785 data model (numbers are IEEE-754 doubles).
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// A number (double).
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object, in parse order (canonicalization re-sorts the keys).
    Object(Vec<(String, Json)>),
}

/// A parse error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The input was not well-formed JSON.
    Json,
    /// A number that no double holds (`1e999`). The numbers of I-JSON, and of
    /// [`Json`], are IEEE 754 doubles; RFC 8785 (section 3.2.2.3) has an
    /// implementation end with an error where one would be infinite.
    NotADouble,
    /// A `\u` escape for a surrogate without its pair (`"\ud800"`). An I-JSON
    /// string is Unicode text, which this is not; RFC 8785 (section 3.2.2.2)
    /// has an implementation end with an error on it.
    LoneSurrogate,
    /// Arrays and objects nested deeper than [`MAX_DEPTH`]. The input may be
    /// well-formed JSON all the same: it was read up to the bracket that goes
    /// one level too deep and no further.
    TooDeep,
    /// An object names a member more than once. RFC 8785 (section 3.1) takes
    /// I-JSON, where the names in an object are unique, so such a document
    /// has no canonical form and [`canonicalize`] refuses it. [`parse`] reads
    /// it, keeping the last value, and never returns this.
    DuplicateName,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Json => f.write_str("not well-formed JSON"),
            Error::NotADouble => f.write_str("a number outside the range of doubles (I-JSON numbers are IEEE 754 doubles)"),
            Error::LoneSurrogate => f.write_str("a \\u escape for a surrogate without its pair (I-JSON strings are Unicode text)"),
            Error::TooDeep => write!(f, "nested deeper than {MAX_DEPTH} levels"),
            Error::DuplicateName => f.write_str("an object names a member more than once (RFC 8785 takes I-JSON, where names are unique)"),
        }
    }
}

/// How many arrays and objects may be open at once for [`parse`] to read a
/// document.
///
/// RFC 8259 (section 9) lets an implementation limit the depth of nesting,
/// and this one has to: the parser, [`canonicalize_value`] and the destructor
/// of [`Json`] each go one level down the call stack for every level of the
/// value, so without a limit one line of `[[[[...` would exhaust the stack.
/// 128 is the number serde_json has as its default recursion limit (it reads
/// 127 levels and refuses the 128th bracket) and `jsonguard::parse` as its
/// depth cap.
///
/// A [`Json`] built by hand can be deeper than what [`parse`] returns; its
/// depth is then the caller's to bound.
pub const MAX_DEPTH: usize = 128;

/// Parse `input` and return its RFC 8785 canonical form.
///
/// [`Error::TooDeep`] for a document nested deeper than [`MAX_DEPTH`], and
/// [`Error::DuplicateName`] for one in which an object names a member more
/// than once: which of the values is meant is not something a canonical form
/// may decide, and a signature over the choice would cover a document the
/// signer did not write. (To canonicalize such a document as ECMAScript's
/// `JSON.parse` reads it, with the last value: [`parse`], then
/// [`canonicalize_value`].)
pub fn canonicalize(input: &str) -> Result<String, Error> {
    let mut p = Parser { b: input.as_bytes(), i: 0, open: 0, repeated: false };
    let v = p.document()?;
    if p.repeated {
        return Err(Error::DuplicateName);
    }
    Ok(canonicalize_value(&v))
}

/// Return the RFC 8785 canonical form of an already-parsed value.
pub fn canonicalize_value(v: &Json) -> String {
    let mut out = String::new();
    write_canonical(v, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Canonical serialization (RFC 8785 §3.2)
// ---------------------------------------------------------------------------

fn write_canonical(v: &Json, out: &mut String) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(n) => out.push_str(&format_number(*n)),
        Json::String(s) => write_string(s, out),
        Json::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(x, out);
            }
            out.push(']');
        }
        Json::Object(m) => {
            // Sort members by the UTF-16 code-unit sequence of their keys.
            let mut idx: Vec<usize> = (0..m.len()).collect();
            let keys16: Vec<Vec<u16>> = m.iter().map(|(k, _)| k.encode_utf16().collect()).collect();
            idx.sort_by(|&a, &b| keys16[a].cmp(&keys16[b]));
            out.push('{');
            for (i, &j) in idx.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(&m[j].0, out);
                out.push(':');
                write_canonical(&m[j].1, out);
            }
            out.push('}');
        }
    }
}

/// RFC 8785 §3.2.2.2 string serialization: the minimal JSON escaping used by
/// ECMAScript `JSON.stringify`.
fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{09}' => out.push_str("\\t"),
            '\u{0a}' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\u{0d}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Format a double as ECMAScript `Number::toString` would (RFC 8785 §3.2.2.3),
/// which is also what `JSON.stringify` emits for a number.
///
/// The shortest round-tripping decimal digits come from the core float
/// formatter (`{:e}`); this reshapes them into the ECMAScript fixed/exponential
/// choice.
pub fn format_number(x: f64) -> String {
    // Non-finite values are not valid JSON numbers; ECMAScript JSON.stringify
    // emits `null`. JCS inputs never contain them. (Exponent all-ones = inf/nan;
    // bit test keeps the crate off std's `is_finite`.)
    if x.to_bits() & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000 {
        return String::from("null");
    }
    if x == 0.0 {
        return String::from("0"); // also covers -0.0
    }
    let neg = x < 0.0;
    let a = if neg { -x } else { x };

    // Shortest round-tripping mantissa + base-10 exponent via core formatting.
    let mut sci = String::new();
    let _ = write!(sci, "{a:e}");
    let (mant, exp_s) = sci.split_once('e').expect("{:e} always has an 'e'");
    let exp: i32 = exp_s.parse().expect("exponent is an integer");

    let mut dbuf = String::with_capacity(mant.len());
    for c in mant.chars() {
        if c != '.' {
            dbuf.push(c);
        }
    }
    // Significand as an integer and its base-10 scale: value = s * 10^p.
    let mut s: u64 = dbuf.parse().expect("digits are a non-negative integer");
    let mut p: i32 = exp - (dbuf.len() as i32 - 1);

    // ECMAScript rounds a halfway case to the decimal with the EVEN last digit;
    // Rust's shortest formatter can pick the odd one. Detect an exact tie
    // (`a` is exactly midway between s*10^p and a neighbour) and fix it.
    if let Some(partner) = halfway_partner(a, s, p) {
        // `partner` is s-1 or s+1; keep whichever of {s, partner} is even.
        if s % 2 != 0 && partner != 0 {
            s = partner;
        }
    }
    // Normalise away any trailing zeros (keeps the significand shortest).
    while s != 0 && s % 10 == 0 {
        s /= 10;
        p += 1;
    }

    let digits = {
        let mut d = String::new();
        let _ = write!(d, "{s}");
        d
    };
    let k = digits.len() as i32; // number of significant digits
    let n = p + k; // ECMAScript decimal-point position

    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        let e = n - 1;
        out.push(if e >= 0 { '+' } else { '-' });
        let mut mag = String::new();
        let _ = write!(mag, "{}", e.unsigned_abs());
        out.push_str(&mag);
    }
    out
}

// ---------------------------------------------------------------------------
// Exact halfway detection for ECMAScript tie-to-even (RFC 8785 §3.2.2.3)
// ---------------------------------------------------------------------------

/// If `a` (a finite positive double) lies exactly halfway between `s * 10^p`
/// and a neighbouring shortest decimal, return that neighbour's significand
/// (`s-1` or `s+1`). Exact big-integer arithmetic, so no false positives.
fn halfway_partner(a: f64, s: u64, p: i32) -> Option<u64> {
    let bits = a.to_bits();
    let biased = (bits >> 52) & 0x7ff;
    let frac = bits & 0x000f_ffff_ffff_ffff;
    let (mabs, edbl): (u64, i64) = if biased == 0 {
        (frac, -1074) // subnormal
    } else {
        (frac | 0x0010_0000_0000_0000, biased as i64 - 1075) // normal
    };
    // 2*a == C * 10^p  with C = 2s-1 (neighbour s-1) or 2s+1 (neighbour s+1).
    if s >= 1 && eq_scaled(mabs, edbl + 1, 2 * s - 1, p) {
        return Some(s - 1);
    }
    if eq_scaled(mabs, edbl + 1, 2 * s + 1, p) {
        return Some(s + 1);
    }
    None
}

/// Test `mabs * 2^e2 == c * 10^p` exactly (e2, p may be negative).
fn eq_scaled(mabs: u64, e2: i64, c: u64, p: i32) -> bool {
    let mut left = Big::from_u64(mabs);
    let mut right = Big::from_u64(c);
    if e2 >= 0 {
        left.shl_bits(e2 as u32);
    } else {
        right.shl_bits((-e2) as u32);
    }
    if p >= 0 {
        right.mul_pow10(p as u32);
    } else {
        left.mul_pow10((-p) as u32);
    }
    left.0 == right.0
}

/// A minimal big natural (base 2^32, little-endian, no trailing zero words).
struct Big(Vec<u32>);

impl Big {
    fn from_u64(mut v: u64) -> Big {
        let mut w = Vec::new();
        while v > 0 {
            w.push((v & 0xffff_ffff) as u32);
            v >>= 32;
        }
        Big(w)
    }

    fn mul_small(&mut self, m: u32) {
        if self.0.is_empty() {
            return;
        }
        let mut carry: u64 = 0;
        for d in self.0.iter_mut() {
            let cur = *d as u64 * m as u64 + carry;
            *d = (cur & 0xffff_ffff) as u32;
            carry = cur >> 32;
        }
        while carry > 0 {
            self.0.push((carry & 0xffff_ffff) as u32);
            carry >>= 32;
        }
    }

    fn mul_pow10(&mut self, mut e: u32) {
        while e >= 9 {
            self.mul_small(1_000_000_000);
            e -= 9;
        }
        let mut m = 1u32;
        for _ in 0..e {
            m *= 10;
        }
        if m > 1 {
            self.mul_small(m);
        }
    }

    fn shl_bits(&mut self, bits: u32) {
        if self.0.is_empty() {
            return;
        }
        let sh = bits % 32;
        if sh != 0 {
            let mut carry: u32 = 0;
            for d in self.0.iter_mut() {
                let cur = ((*d as u64) << sh) | carry as u64;
                *d = (cur & 0xffff_ffff) as u32;
                carry = (cur >> 32) as u32;
            }
            if carry > 0 {
                self.0.push(carry);
            }
        }
        let words = (bits / 32) as usize;
        if words > 0 {
            let mut v = Vec::with_capacity(words + self.0.len());
            v.resize(words, 0);
            v.extend_from_slice(&self.0);
            self.0 = v;
        }
    }
}

// ---------------------------------------------------------------------------
// JSON parser (RFC 8259)
// ---------------------------------------------------------------------------

/// Parse a JSON document into a [`Json`] value (numbers become doubles).
///
/// At most [`MAX_DEPTH`] arrays and objects may be open at once; a document
/// that goes deeper is [`Error::TooDeep`], whatever follows.
///
/// A name that comes again in an object keeps its first place and takes the
/// last value, as in ECMAScript's `JSON.parse`. ([`canonicalize`] refuses
/// such a document.)
pub fn parse(input: &str) -> Result<Json, Error> {
    Parser { b: input.as_bytes(), i: 0, open: 0, repeated: false }.document()
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    /// Arrays and objects open around the current position.
    open: usize,
    /// Some object named a member more than once.
    repeated: bool,
}

impl<'a> Parser<'a> {
    /// One value and nothing after it.
    fn document(&mut self) -> Result<Json, Error> {
        self.ws();
        let v = self.value()?;
        self.ws();
        if self.i != self.b.len() {
            return Err(Error::Json);
        }
        Ok(v)
    }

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
            Some(c @ (b'{' | b'[')) => {
                if self.open == MAX_DEPTH {
                    return Err(Error::TooDeep);
                }
                self.open += 1;
                let v = if c == b'{' { self.object() } else { self.array() };
                self.open -= 1;
                v
            }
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
        /// Up to this many members a new key is compared with each of them.
        const SMALL: usize = 32;
        self.i += 1;
        let mut out: Vec<(String, Json)> = Vec::new();
        // Where each key is in `out`, once there are more than `SMALL`.
        let mut places: Option<BTreeMap<String, usize>> = None;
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
            // A key that was there already keeps its place and takes the new
            // value. Looking through the members is the fastest way to find it
            // in a small object, and takes time in the square of their number
            // in a big one, so past `SMALL` members the places are indexed.
            let seen = match &mut places {
                Some(places) => places.get(&key).copied(),
                None if out.len() < SMALL => out.iter().position(|(k, _)| *k == key),
                None => {
                    let index: BTreeMap<String, usize> =
                        out.iter().enumerate().map(|(at, (k, _))| (k.clone(), at)).collect();
                    let seen = index.get(&key).copied();
                    places = Some(index);
                    seen
                }
            };
            match seen {
                Some(at) => {
                    self.repeated = true;
                    out[at].1 = val;
                }
                None => {
                    if let Some(places) = &mut places {
                        places.insert(key.clone(), out.len());
                    }
                    out.push((key, val));
                }
            }
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Object(out));
                }
                _ => return Err(Error::Json),
            }
        }
    }

    fn array(&mut self) -> Result<Json, Error> {
        self.i += 1;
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
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Array(out));
                }
                _ => return Err(Error::Json),
            }
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        self.i += 1;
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
                                if self.b.get(self.i) != Some(&b'\\') || self.b.get(self.i + 1) != Some(&b'u') {
                                    return Err(Error::LoneSurrogate);
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(Error::LoneSurrogate);
                                }
                                let c = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                                s.push(char::from_u32(c).ok_or(Error::Json)?);
                            } else if (0xdc00..=0xdfff).contains(&cp) {
                                return Err(Error::LoneSurrogate);
                            } else {
                                s.push(char::from_u32(cp).ok_or(Error::Json)?);
                            }
                        }
                        _ => return Err(Error::Json),
                    }
                }
                0x00..=0x1f => return Err(Error::Json),
                _ => {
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
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(c) if c.is_ascii_digit() => {
                while matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                    self.i += 1;
                }
            }
            _ => return Err(Error::Json),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                return Err(Error::Json);
            }
            while matches!(self.peek(), Some(d) if d.is_ascii_digit()) {
                self.i += 1;
            }
        }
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
        if n.to_bits() & 0x7ff0_0000_0000_0000 == 0x7ff0_0000_0000_0000 {
            return Err(Error::NotADouble); // overflowed to infinity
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
