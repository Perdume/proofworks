//! The public PDF object model and its serializer.

use alloc::vec::Vec;
use core::fmt::Write as _;

/// A PDF object as read from a file (ISO 32000-1 §7.3).
///
/// Streams appear as [`Obj::Stream`] with their dictionary only; their bytes
/// are read with [`crate::Doc::stream_raw`] and [`crate::Doc::stream_decoded`]
/// by object number, because a stream is always an indirect object.
#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    /// `null` (also what a reference to a missing object resolves to).
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A real number.
    Real(f64),
    /// A name, without the slash, `#xx` escapes decoded.
    Name(Vec<u8>),
    /// A string (literal or hexadecimal), as bytes, escapes decoded.
    Str(Vec<u8>),
    /// An array.
    Array(Vec<Obj>),
    /// A dictionary.
    Dict(Dict),
    /// An indirect reference: object number and generation.
    Ref(u32, u16),
    /// A stream's dictionary (its data is fetched by object number).
    Stream(Dict),
}

impl Obj {
    /// The integer value (a real with no fractional part counts).
    pub fn as_int(&self) -> Option<i64> {
        match *self {
            Obj::Int(i) => Some(i),
            Obj::Real(r) if r.is_finite() && r == (r as i64) as f64 && r.abs_() < 9.0e15 => {
                Some(r as i64)
            }
            _ => None,
        }
    }

    /// The numeric value of an integer or real.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Obj::Int(i) => Some(i as f64),
            Obj::Real(r) if r.is_finite() => Some(r),
            _ => None,
        }
    }

    /// The bytes of a name.
    pub fn as_name(&self) -> Option<&[u8]> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }

    /// The bytes of a string.
    pub fn as_str(&self) -> Option<&[u8]> {
        match self {
            Obj::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The items of an array.
    pub fn as_array(&self) -> Option<&[Obj]> {
        match self {
            Obj::Array(a) => Some(a),
            _ => None,
        }
    }

    /// The dictionary of a dictionary or a stream.
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Obj::Dict(d) | Obj::Stream(d) => Some(d),
            _ => None,
        }
    }

    /// The object number and generation of a reference.
    pub fn as_ref(&self) -> Option<(u32, u16)> {
        match *self {
            Obj::Ref(n, g) => Some((n, g)),
            _ => None,
        }
    }

    /// True for the name `n` (given without the slash).
    pub fn is_name(&self, n: &[u8]) -> bool {
        matches!(self, Obj::Name(x) if x == n)
    }
}

/// `f64::abs` without `std`.
pub(crate) trait Abs {
    fn abs_(self) -> Self;
}
impl Abs for f64 {
    fn abs_(self) -> f64 {
        if self < 0.0 { -self } else { self }
    }
}

/// A dictionary: keys (names without the slash) in file order. A key read
/// twice keeps its last value, as pypdf does.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dict(Vec<(Vec<u8>, Obj)>);

impl Dict {
    /// An empty dictionary.
    pub fn new() -> Dict {
        Dict(Vec::new())
    }

    /// The value of key `k` (without the slash).
    pub fn get(&self, k: &[u8]) -> Option<&Obj> {
        self.0.iter().find(|(x, _)| x == k).map(|(_, v)| v)
    }

    /// A mutable reference to the value of `k`.
    pub fn get_mut(&mut self, k: &[u8]) -> Option<&mut Obj> {
        self.0.iter_mut().find(|(x, _)| x == k).map(|(_, v)| v)
    }

    /// True when `k` is present.
    pub fn contains_key(&self, k: &[u8]) -> bool {
        self.get(k).is_some()
    }

    /// Sets `k` to `v`, keeping the key's place when it is already there.
    pub fn insert(&mut self, k: &[u8], v: Obj) {
        match self.get_mut(k) {
            Some(x) => *x = v,
            None => self.0.push((k.to_vec(), v)),
        }
    }

    /// Removes `k`, returning its value.
    pub fn remove(&mut self, k: &[u8]) -> Option<Obj> {
        let i = self.0.iter().position(|(x, _)| x == k)?;
        Some(self.0.remove(i).1)
    }

    /// Entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&[u8], &Obj)> {
        self.0.iter().map(|(k, v)| (k.as_slice(), v))
    }

    /// Mutable values in order.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Obj> {
        self.0.iter_mut().map(|(_, v)| v)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when there are no entries.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(Vec<u8>, Obj)> for Dict {
    fn from_iter<I: IntoIterator<Item = (Vec<u8>, Obj)>>(it: I) -> Dict {
        let mut d = Dict::new();
        for (k, v) in it {
            d.insert(&k, v);
        }
        d
    }
}

// ---------------------------------------------------------------- writing

fn regular(c: u8) -> bool {
    (0x21..=0x7e).contains(&c)
        && !matches!(
            c,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%' | b'#'
        )
}

/// Appends `/name`, escaping bytes that are not regular characters as `#xx`.
pub(crate) fn write_name(out: &mut Vec<u8>, n: &[u8]) {
    out.push(b'/');
    for &c in n {
        if regular(c) {
            out.push(c);
        } else {
            out.push(b'#');
            out.push(HEX[(c >> 4) as usize]);
            out.push(HEX[(c & 15) as usize]);
        }
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Appends a literal string. Parentheses and backslashes are escaped, and so
/// are CR and LF (a reader turns a bare end of line into LF).
pub(crate) fn write_str(out: &mut Vec<u8>, s: &[u8]) {
    out.push(b'(');
    for &c in s {
        match c {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(c);
            }
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\n' => out.extend_from_slice(b"\\n"),
            _ => out.push(c),
        }
    }
    out.push(b')');
}

/// Appends a real number: shortest round-trip digits, never an exponent.
pub(crate) fn write_real(out: &mut Vec<u8>, r: f64) {
    if !r.is_finite() {
        out.push(b'0');
        return;
    }
    let mut s = alloc::string::String::new();
    let _ = write!(s, "{r}");
    out.extend_from_slice(s.as_bytes());
}

/// Appends an integer.
pub(crate) fn write_int(out: &mut Vec<u8>, i: i64) {
    let mut s = alloc::string::String::new();
    let _ = write!(s, "{i}");
    out.extend_from_slice(s.as_bytes());
}

/// Serializes `o` (a stream is written as its dictionary).
pub(crate) fn write_obj(out: &mut Vec<u8>, o: &Obj) {
    match o {
        Obj::Null => out.extend_from_slice(b"null"),
        Obj::Bool(true) => out.extend_from_slice(b"true"),
        Obj::Bool(false) => out.extend_from_slice(b"false"),
        Obj::Int(i) => write_int(out, *i),
        Obj::Real(r) => write_real(out, *r),
        Obj::Name(n) => write_name(out, n),
        Obj::Str(s) => write_str(out, s),
        Obj::Array(a) => {
            out.push(b'[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_obj(out, x);
            }
            out.push(b']');
        }
        Obj::Dict(d) | Obj::Stream(d) => write_dict(out, d),
        Obj::Ref(n, g) => {
            write_int(out, *n as i64);
            out.push(b' ');
            write_int(out, *g as i64);
            out.extend_from_slice(b" R");
        }
    }
}

/// Serializes a dictionary as `<< /K v ... >>`.
pub(crate) fn write_dict(out: &mut Vec<u8>, d: &Dict) {
    out.extend_from_slice(b"<<");
    for (k, v) in d.iter() {
        out.push(b' ');
        write_name(out, k);
        out.push(b' ');
        write_obj(out, v);
    }
    out.extend_from_slice(b" >>");
}
