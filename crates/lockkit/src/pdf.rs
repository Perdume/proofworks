//! PDF standard security handler (ISO 32000-2 §7.6.4), revisions 2 to 6:
//! RC4 40-bit and 128-bit, AES-128 (`/AESV2`) and AES-256 (`/AESV3`).
//!
//! This module derives the file key from a password the user knows and
//! encrypts or decrypts one string or stream at a time. Walking the
//! objects of a file is not its job: `pdfpages` takes the functions here
//! as its encryption hooks (`Doc::open_with`, `assemble_with`).
//!
//! Opening a file needs its user ("open") password, or its owner password.
//! A file with an empty user password opens with `""`, and its permission
//! flags then still apply: [`FileKey::can_drop_protection`] is false unless
//! the owner password was given or the flags allow everything, and a
//! product must not save such a file without its restrictions.

use crate::aes::Aes;
use crate::hash::{Digest, Md5, Sha256, Sha384, Sha512};
use crate::mac::{Rc4, Rng, ct_eq};
use crate::{Error, R};
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

// ------------------------------------------------------------ objects

/// A PDF object, enough to carry an `/Encrypt` dictionary (same shape as
/// `pdfpages::Obj`, so a product maps one to the other in a few lines).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// integer
    Int(i64),
    /// real number
    Real(f64),
    /// name, without the slash, `#xx` decoded
    Name(Vec<u8>),
    /// string bytes, escapes decoded
    Str(Vec<u8>),
    /// array
    Array(Vec<Value>),
    /// dictionary, in file order
    Dict(Vec<(Vec<u8>, Value)>),
    /// indirect reference
    Ref(u32, u16),
}

impl Value {
    fn get(&self, k: &[u8]) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Real(r) if (*r as i64) as f64 == *r => Some(*r as i64),
            _ => None,
        }
    }
    fn name(&self) -> Option<&[u8]> {
        match self {
            Value::Name(n) => Some(n),
            _ => None,
        }
    }
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

fn is_ws(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Reads PDF object syntax.
pub struct Parser<'a> {
    s: &'a [u8],
    /// Current offset.
    pub pos: usize,
}

const MAX_DEPTH: usize = 32;

impl<'a> Parser<'a> {
    /// A parser at offset `pos` of `s`.
    pub fn new(s: &'a [u8], pos: usize) -> Self {
        Parser { s, pos }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    /// Skips white space and comments.
    pub fn ws(&mut self) {
        while let Some(c) = self.peek() {
            if is_ws(c) {
                self.pos += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\r' || c == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    /// A regular token (keyword or number) at the current offset.
    pub fn word(&mut self) -> &'a [u8] {
        let st = self.pos;
        while let Some(c) = self.peek() {
            if is_ws(c) || is_delim(c) {
                break;
            }
            self.pos += 1;
        }
        &self.s[st..self.pos]
    }

    fn uint_at(&self, i: usize) -> Option<(u64, usize)> {
        let mut j = i;
        let mut n: u64 = 0;
        while let Some(&c) = self.s.get(j) {
            if !c.is_ascii_digit() {
                break;
            }
            n = n.checked_mul(10)?.checked_add((c - b'0') as u64)?;
            j += 1;
        }
        if j == i { None } else { Some((n, j)) }
    }

    /// One object.
    pub fn value(&mut self) -> R<Value> {
        self.value_at(0)
    }

    fn value_at(&mut self, depth: usize) -> R<Value> {
        const BAD: Error = Error::Malformed("bad PDF object syntax");
        if depth > MAX_DEPTH {
            return Err(Error::Malformed("PDF object nested too deep"));
        }
        self.ws();
        let c = self.peek().ok_or(BAD)?;
        match c {
            b'/' => {
                self.pos += 1;
                let w = self.word();
                let mut n = Vec::with_capacity(w.len());
                let mut i = 0;
                while i < w.len() {
                    if w[i] == b'#' && i + 2 < w.len() {
                        if let (Some(h), Some(l)) = (hexval(w[i + 1]), hexval(w[i + 2])) {
                            n.push(h << 4 | l);
                            i += 3;
                            continue;
                        }
                    }
                    n.push(w[i]);
                    i += 1;
                }
                Ok(Value::Name(n))
            }
            b'(' => self.literal().map(Value::Str),
            b'<' if self.s.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;
                let mut d = Vec::new();
                loop {
                    self.ws();
                    match self.peek() {
                        Some(b'>') if self.s.get(self.pos + 1) == Some(&b'>') => {
                            self.pos += 2;
                            return Ok(Value::Dict(d));
                        }
                        Some(b'/') => {
                            let k = match self.value_at(depth + 1)? {
                                Value::Name(n) => n,
                                _ => return Err(BAD),
                            };
                            let v = self.value_at(depth + 1)?;
                            d.push((k, v));
                        }
                        _ => return Err(BAD),
                    }
                }
            }
            b'<' => {
                self.pos += 1;
                let mut out = Vec::new();
                let mut hi: Option<u8> = None;
                loop {
                    let c = self.peek().ok_or(BAD)?;
                    self.pos += 1;
                    if c == b'>' {
                        break;
                    }
                    if is_ws(c) {
                        continue;
                    }
                    let v = hexval(c).ok_or(BAD)?;
                    match hi.take() {
                        None => hi = Some(v),
                        Some(h) => out.push(h << 4 | v),
                    }
                }
                if let Some(h) = hi {
                    out.push(h << 4);
                }
                Ok(Value::Str(out))
            }
            b'[' => {
                self.pos += 1;
                let mut a = Vec::new();
                loop {
                    self.ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        return Ok(Value::Array(a));
                    }
                    if self.peek().is_none() {
                        return Err(BAD);
                    }
                    a.push(self.value_at(depth + 1)?);
                }
            }
            _ => {
                // `num generation R` is a reference.
                if let Some((n, j)) = self.uint_at(self.pos) {
                    let mut k = j;
                    while k < self.s.len() && is_ws(self.s[k]) {
                        k += 1;
                    }
                    if k > j {
                        if let Some((g, k2)) = self.uint_at(k) {
                            let mut m = k2;
                            while m < self.s.len() && is_ws(self.s[m]) {
                                m += 1;
                            }
                            let after = self.s.get(m + 1).copied();
                            if m > k2
                                && self.s.get(m) == Some(&b'R')
                                && after.is_none_or(|c| is_ws(c) || is_delim(c))
                                && n <= u32::MAX as u64
                                && g <= u16::MAX as u64
                            {
                                self.pos = m + 1;
                                return Ok(Value::Ref(n as u32, g as u16));
                            }
                        }
                    }
                }
                let w = self.word();
                match w {
                    b"true" => Ok(Value::Bool(true)),
                    b"false" => Ok(Value::Bool(false)),
                    b"null" => Ok(Value::Null),
                    _ => {
                        let t = core::str::from_utf8(w).map_err(|_| BAD)?;
                        if let Ok(i) = t.parse::<i64>() {
                            Ok(Value::Int(i))
                        } else if let Ok(r) = t.parse::<f64>() {
                            Ok(Value::Real(r))
                        } else {
                            Err(BAD)
                        }
                    }
                }
            }
        }
    }

    fn literal(&mut self) -> R<Vec<u8>> {
        const BAD: Error = Error::Malformed("unterminated PDF string");
        self.pos += 1;
        let mut out = Vec::new();
        let mut depth = 0usize;
        loop {
            let c = self.peek().ok_or(BAD)?;
            self.pos += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    if depth == 0 {
                        return Ok(out);
                    }
                    depth -= 1;
                    out.push(c);
                }
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.pos += 1;
                    }
                    out.push(b'\n');
                }
                b'\\' => {
                    let e = self.peek().ok_or(BAD)?;
                    self.pos += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
    }
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Writes `v` as PDF syntax (strings as hex, which survives any bytes).
pub fn write_value(v: &Value, out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    match v {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Value::Int(i) => out.extend_from_slice(alloc::format!("{i}").as_bytes()),
        Value::Real(r) => {
            let mut s = alloc::format!("{r:.6}");
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
            out.extend_from_slice(s.as_bytes());
        }
        Value::Name(n) => {
            out.push(b'/');
            for &c in n {
                if c <= b' ' || c >= 0x7f || c == b'#' || is_delim(c) {
                    out.extend_from_slice(&[b'#', HEX[(c >> 4) as usize], HEX[(c & 15) as usize]]);
                } else {
                    out.push(c);
                }
            }
        }
        Value::Str(s) => {
            out.push(b'<');
            for &c in s {
                out.extend_from_slice(&[HEX[(c >> 4) as usize], HEX[(c & 15) as usize]]);
            }
            out.push(b'>');
        }
        Value::Array(a) => {
            out.push(b'[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_value(x, out);
            }
            out.push(b']');
        }
        Value::Dict(d) => {
            out.extend_from_slice(b"<<");
            for (k, x) in d {
                write_value(&Value::Name(k.clone()), out);
                out.push(b' ');
                write_value(x, out);
            }
            out.extend_from_slice(b">>");
        }
        Value::Ref(n, g) => out.extend_from_slice(alloc::format!("{n} {g} R").as_bytes()),
    }
}

// ------------------------------------------------------- the dictionary

/// How strings or streams are encrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Not encrypted (`/Identity`).
    Identity,
    /// RC4 with a per-object key (`/V2`, or `/V` 1 and 2).
    Rc4,
    /// AES-128-CBC with a per-object key (`/AESV2`).
    AesV2,
    /// AES-256-CBC with the file key (`/AESV3`).
    AesV3,
}

/// The parts of a standard security handler `/Encrypt` dictionary that
/// key derivation needs.
#[derive(Clone, Debug, PartialEq)]
pub struct EncryptDict {
    /// `/V`: 1, 2, 4 or 5.
    pub v: u32,
    /// `/R`: 2 to 6.
    pub r: u32,
    /// Key length in bytes (5 to 16 for RC4 and AES-128, 32 for AES-256).
    pub key_len: usize,
    /// `/O`
    pub o: Vec<u8>,
    /// `/U`
    pub u: Vec<u8>,
    /// `/OE` (revisions 5 and 6)
    pub oe: Vec<u8>,
    /// `/UE` (revisions 5 and 6)
    pub ue: Vec<u8>,
    /// `/Perms` (revisions 5 and 6)
    pub perms: Vec<u8>,
    /// `/P`, the permission flags.
    pub p: i32,
    /// `/EncryptMetadata` (true when absent).
    pub encrypt_metadata: bool,
    /// Method for streams (`/StmF`).
    pub stm: Method,
    /// Method for strings (`/StrF`).
    pub str: Method,
}

fn cf_method(enc: &Value, name: Option<&[u8]>) -> R<Method> {
    let Some(name) = name else {
        return Ok(Method::Identity);
    };
    if name == b"Identity" {
        return Ok(Method::Identity);
    }
    let cf = enc
        .get(b"CF")
        .and_then(|c| c.get(name))
        .ok_or(Error::Malformed(
            "/Encrypt names a crypt filter it does not define",
        ))?;
    match cf.get(b"CFM").and_then(Value::name) {
        Some(b"V2") => Ok(Method::Rc4),
        Some(b"AESV2") => Ok(Method::AesV2),
        Some(b"AESV3") => Ok(Method::AesV3),
        Some(b"None") | None => Err(Error::Unsupported(
            "PDF crypt filter with application-defined decryption",
        )),
        _ => Err(Error::Unsupported("PDF crypt filter method")),
    }
}

impl EncryptDict {
    /// Reads an `/Encrypt` dictionary given as a [`Value`] (indirect values
    /// already resolved). Security handlers other than `/Standard`
    /// (certificates, DRM plug-ins) are [`Error::Unsupported`].
    pub fn from_value(d: &Value) -> R<EncryptDict> {
        if !matches!(d, Value::Dict(_)) {
            return Err(Error::Malformed("/Encrypt is not a dictionary"));
        }
        match d.get(b"Filter").and_then(Value::name) {
            Some(b"Standard") => {}
            _ => {
                return Err(Error::Unsupported(
                    "PDF security handler other than the standard (password) one",
                ));
            }
        }
        let num = |k: &[u8]| d.get(k).and_then(Value::int);
        let bytes = |k: &[u8]| {
            d.get(k)
                .and_then(Value::bytes)
                .map(<[u8]>::to_vec)
                .unwrap_or_default()
        };
        let v = num(b"V").unwrap_or(0);
        let r = num(b"R").ok_or(Error::Malformed("/Encrypt lacks /R"))?;
        let p = num(b"P").ok_or(Error::Malformed("/Encrypt lacks /P"))?;
        let encrypt_metadata = !matches!(d.get(b"EncryptMetadata"), Some(Value::Bool(false)));
        let (stm, str) = match v {
            1 | 2 => (Method::Rc4, Method::Rc4),
            4 | 5 => (
                cf_method(d, d.get(b"StmF").and_then(Value::name))?,
                cf_method(d, d.get(b"StrF").and_then(Value::name))?,
            ),
            _ => {
                return Err(Error::Unsupported(
                    "PDF encryption /V other than 1, 2, 4 or 5",
                ));
            }
        };
        if !(2..=6).contains(&r) {
            return Err(Error::Unsupported(
                "PDF standard security handler revision other than 2 to 6",
            ));
        }
        if (v == 5) != (r >= 5) {
            return Err(Error::Malformed(
                "/V and /R do not match (AES-256 is /V 5 with /R 5 or 6)",
            ));
        }
        let key_len = match v {
            1 => 5,
            5 => 32,
            _ => {
                let bits = num(b"Length").or_else(|| {
                    let name = d.get(b"StmF").and_then(Value::name)?;
                    let l = d.get(b"CF")?.get(name)?.get(b"Length")?.int()?;
                    Some(if l <= 32 { l * 8 } else { l })
                });
                let bits = match (v, bits) {
                    (4, None) => 128,
                    (_, None) => 40,
                    (_, Some(b)) => b,
                };
                if !(40..=128).contains(&bits) || bits % 8 != 0 {
                    return Err(Error::Malformed(
                        "PDF key /Length is not 40 to 128 bits in steps of 8",
                    ));
                }
                bits as usize / 8
            }
        };
        for m in [stm, str] {
            if (m == Method::AesV3) != (v == 5) && m != Method::Identity {
                return Err(Error::Unsupported(
                    "AESV3 outside /V 5, or another method inside it",
                ));
            }
        }
        Ok(EncryptDict {
            v: v as u32,
            r: r as u32,
            key_len,
            o: bytes(b"O"),
            u: bytes(b"U"),
            oe: bytes(b"OE"),
            ue: bytes(b"UE"),
            perms: bytes(b"Perms"),
            p: p as i32,
            encrypt_metadata,
            stm,
            str,
        })
    }

    /// Reads an `/Encrypt` dictionary from PDF syntax (`<< /Filter ... >>`).
    pub fn parse(src: &[u8]) -> R<EncryptDict> {
        EncryptDict::from_value(&Parser::new(src, 0).value()?)
    }

    /// The dictionary to write into a file.
    pub fn to_value(&self) -> Value {
        let name = |s: &[u8]| Value::Name(s.to_vec());
        let mut d = alloc::vec![
            (b"Filter".to_vec(), name(b"Standard")),
            (b"V".to_vec(), Value::Int(self.v as i64)),
            (b"R".to_vec(), Value::Int(self.r as i64)),
            (b"Length".to_vec(), Value::Int(self.key_len as i64 * 8)),
        ];
        if self.v >= 4 {
            let (cfm, len) = match self.stm {
                Method::AesV3 => (&b"AESV3"[..], 32),
                Method::AesV2 => (&b"AESV2"[..], 16),
                _ => (&b"V2"[..], self.key_len as i64),
            };
            let cf = Value::Dict(alloc::vec![
                (b"Type".to_vec(), name(b"CryptFilter")),
                (b"CFM".to_vec(), name(cfm)),
                (b"AuthEvent".to_vec(), name(b"DocOpen")),
                (b"Length".to_vec(), Value::Int(len)),
            ]);
            d.push((
                b"CF".to_vec(),
                Value::Dict(alloc::vec![(b"StdCF".to_vec(), cf)]),
            ));
            d.push((b"StmF".to_vec(), name(b"StdCF")));
            d.push((b"StrF".to_vec(), name(b"StdCF")));
        }
        d.push((b"O".to_vec(), Value::Str(self.o.clone())));
        d.push((b"U".to_vec(), Value::Str(self.u.clone())));
        if self.r >= 5 {
            d.push((b"OE".to_vec(), Value::Str(self.oe.clone())));
            d.push((b"UE".to_vec(), Value::Str(self.ue.clone())));
            d.push((b"Perms".to_vec(), Value::Str(self.perms.clone())));
        }
        d.push((b"P".to_vec(), Value::Int(self.p as i64)));
        if !self.encrypt_metadata {
            d.push((b"EncryptMetadata".to_vec(), Value::Bool(false)));
        }
        Value::Dict(d)
    }

    /// [`EncryptDict::to_value`] as PDF syntax.
    pub fn to_pdf(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_value(&self.to_value(), &mut out);
        out
    }
}

// ---------------------------------------------------------- permissions

/// User access permissions (`/P` bits 3 to 12, ISO 32000-2 Table 22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permissions(pub u32);

impl Permissions {
    /// Print (bit 3).
    pub const PRINT: u32 = 1 << 2;
    /// Modify contents (bit 4).
    pub const MODIFY: u32 = 1 << 3;
    /// Copy or extract text and graphics (bit 5).
    pub const COPY: u32 = 1 << 4;
    /// Add or modify annotations, fill forms (bit 6).
    pub const ANNOTATE: u32 = 1 << 5;
    /// Fill existing form fields (bit 9).
    pub const FILL_FORMS: u32 = 1 << 8;
    /// Extract for accessibility (bit 10).
    pub const ACCESSIBILITY: u32 = 1 << 9;
    /// Assemble: insert, rotate, delete pages (bit 11).
    pub const ASSEMBLE: u32 = 1 << 10;
    /// Print at full quality (bit 12).
    pub const PRINT_HIGH: u32 = 1 << 11;
    /// Every permission.
    pub const ALL: Permissions = Permissions(0xf3c);

    /// From a `/P` value.
    pub fn from_p(p: i32) -> Permissions {
        Permissions(p as u32 & 0xf3c)
    }

    /// The `/P` value to write: these bits, reserved bits 7, 8 and 13-32 set.
    pub fn to_p(self) -> i32 {
        (0xffff_f0c0 | (self.0 & 0xf3c)) as i32
    }

    /// Whether every permission is granted.
    pub fn all(self) -> bool {
        self.0 & 0xf3c == 0xf3c
    }
}

// ------------------------------------------------------------- the key

/// Which password opened the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    /// The user (open) password, possibly empty.
    User,
    /// The owner (permissions) password.
    Owner,
}

/// A file key, derived from a password the caller knew.
#[derive(Clone)]
pub struct FileKey {
    key: Vec<u8>,
    /// `/R`.
    pub revision: u32,
    /// Method for streams.
    pub stm: Method,
    /// Method for strings.
    pub str: Method,
    /// Which password matched.
    pub auth: Auth,
    /// The permission flags of the file.
    pub permissions: Permissions,
    /// `/EncryptMetadata`.
    pub encrypt_metadata: bool,
    /// Revisions 5 and 6: whether `/Perms` decrypts to the same `/P` and
    /// `/EncryptMetadata` (`None` before revision 5 or when absent). A
    /// `false` means the dictionary was edited after encryption.
    pub perms_ok: Option<bool>,
}

impl core::fmt::Debug for FileKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileKey")
            .field("revision", &self.revision)
            .field("stm", &self.stm)
            .field("str", &self.str)
            .field("auth", &self.auth)
            .field("permissions", &self.permissions)
            .finish_non_exhaustive()
    }
}

impl FileKey {
    /// Whether a product may save this file without encryption: only when
    /// the owner password was given or the file grants every permission.
    /// Opening a restricted file with the user password (or the empty one)
    /// is reading it, not lifting its restrictions.
    pub fn can_drop_protection(&self) -> bool {
        self.auth == Auth::Owner || self.permissions.all()
    }

    /// Key length in bytes.
    pub fn len(&self) -> usize {
        self.key.len()
    }

    /// Always false: a key has at least 5 bytes.
    pub fn is_empty(&self) -> bool {
        self.key.is_empty()
    }
}

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

fn pad32(pw: &[u8]) -> [u8; 32] {
    let mut p = PAD;
    let n = pw.len().min(32);
    p[..n].copy_from_slice(&pw[..n]);
    p[n..].copy_from_slice(&PAD[..32 - n]);
    p
}

/// PDFDocEncoding of a password when every character has a code there that
/// matches Latin-1 (printable ASCII and U+00A1..U+00FF but U+00AD).
fn pdfdoc(pw: &str) -> Option<Vec<u8>> {
    pw.chars()
        .map(|c| match c as u32 {
            0x20..=0x7e | 0xa1..=0xac | 0xae..=0xff => Some(c as u32 as u8),
            _ => None,
        })
        .collect()
}

/// Byte forms of a password for revisions 2 to 4, which predate Unicode
/// passwords: PDFDocEncoding when possible, then UTF-8.
fn legacy_forms(pw: &str) -> Vec<Vec<u8>> {
    let mut v = Vec::new();
    if let Some(d) = pdfdoc(pw) {
        v.push(d);
    }
    let u = pw.as_bytes().to_vec();
    if !v.contains(&u) {
        v.push(u);
    }
    v
}

/// Revisions 5 and 6: UTF-8, at most 127 bytes (SASLprep is not applied;
/// Hangul syllables and ASCII are unchanged by it).
fn utf8_127(pw: &str) -> &[u8] {
    let b = pw.as_bytes();
    &b[..b.len().min(127)]
}

/// Algorithm 2: the file key from a padded user password.
fn legacy_key(d: &EncryptDict, id0: &[u8], padded: &[u8; 32]) -> Vec<u8> {
    let mut m = Md5::new();
    m.update(padded);
    m.update(&d.o[..d.o.len().min(32)]);
    m.update(&d.p.to_le_bytes());
    m.update(id0);
    if d.r >= 4 && !d.encrypt_metadata {
        m.update(&[0xff; 4]);
    }
    let mut h = m.finish();
    let n = d.key_len;
    if d.r >= 3 {
        for _ in 0..50 {
            h = Md5::digest(&[&h[..n]]);
        }
    }
    h.truncate(n);
    h
}

fn xor_key(key: &[u8], i: u8) -> Vec<u8> {
    key.iter().map(|k| k ^ i).collect()
}

/// Algorithms 4 and 5: the `/U` value a key produces (first 16 bytes
/// meaningful from revision 3).
fn legacy_u(d: &EncryptDict, key: &[u8], id0: &[u8]) -> Vec<u8> {
    if d.r == 2 {
        return Rc4::crypt(key, &PAD);
    }
    let mut x = Rc4::crypt(key, &Md5::digest(&[&PAD, id0]));
    for i in 1..=19u8 {
        x = Rc4::crypt(&xor_key(key, i), &x);
    }
    x
}

fn legacy_user(d: &EncryptDict, id0: &[u8], padded: &[u8; 32]) -> Option<Vec<u8>> {
    let key = legacy_key(d, id0, padded);
    let u = legacy_u(d, &key, id0);
    let n = if d.r == 2 { 32 } else { 16 };
    if d.u.len() >= n && ct_eq(&u[..n], &d.u[..n]) {
        Some(key)
    } else {
        None
    }
}

/// Algorithm 3 steps a-d: the RC4 key that encrypts `/O`.
fn owner_rc4_key(r: u32, n: usize, owner: &[u8]) -> Vec<u8> {
    let mut h = Md5::digest(&[&pad32(owner)]);
    if r >= 3 {
        for _ in 0..50 {
            h = Md5::digest(&[&h]);
        }
    }
    h.truncate(n);
    h
}

fn legacy_owner(d: &EncryptDict, id0: &[u8], owner: &[u8]) -> Option<Vec<u8>> {
    if d.o.len() < 32 {
        return None;
    }
    let rk = owner_rc4_key(d.r, d.key_len, owner);
    let mut x = d.o[..32].to_vec();
    if d.r == 2 {
        x = Rc4::crypt(&rk, &x);
    } else {
        for i in (0..=19u8).rev() {
            x = Rc4::crypt(&xor_key(&rk, i), &x);
        }
    }
    legacy_user(d, id0, &x.try_into().ok()?)
}

/// Algorithm 2.B (revision 6) or plain SHA-256 (revision 5).
fn hash_v5(r: u32, pw: &[u8], salt: &[u8], udata: &[u8]) -> [u8; 32] {
    let mut k: Vec<u8> = Sha256::digest(&[pw, salt, udata]);
    if r == 6 {
        let mut round = 0u32;
        let mut k1 = Vec::with_capacity(64 * (pw.len() + 64 + udata.len()));
        loop {
            k1.clear();
            for _ in 0..64 {
                k1.extend_from_slice(pw);
                k1.extend_from_slice(&k);
                k1.extend_from_slice(udata);
            }
            let aes = Aes::new(&k[..16]).expect("16-byte key");
            aes.cbc_encrypt(&k[16..32].try_into().unwrap(), &mut k1);
            let e = &k1;
            let sum: u32 = e[..16].iter().map(|&b| b as u32).sum();
            k = match sum % 3 {
                0 => Sha256::digest(&[e]),
                1 => Sha384::digest(&[e]),
                _ => Sha512::digest(&[e]),
            };
            round += 1;
            if round >= 64 && (*e.last().unwrap() as u32) + 32 <= round {
                break;
            }
        }
    }
    k[..32].try_into().unwrap()
}

fn aes256_unwrap(ik: &[u8; 32], wrapped: &[u8]) -> Option<Vec<u8>> {
    let mut k = wrapped.get(..32)?.to_vec();
    Aes::new(ik).unwrap().cbc_decrypt(&[0; 16], &mut k);
    Some(k)
}

fn perms_check(d: &EncryptDict, key: &[u8]) -> Option<bool> {
    let mut b: [u8; 16] = d.perms.get(..16)?.try_into().ok()?;
    Aes::new(key)?.decrypt_block(&mut b);
    let p_ok = b[..4] == d.p.to_le_bytes();
    let m_ok = b[8] == if d.encrypt_metadata { b'T' } else { b'F' };
    Some(&b[9..12] == b"adb" && p_ok && m_ok)
}

/// Derives the file key from a password: the owner password is tried
/// first, then the user password. [`Error::WrongPassword`] when neither
/// matches. `id0` is the first string of the trailer's `/ID` (needed up to
/// revision 4; may be empty for revisions 5 and 6).
pub fn open_key(d: &EncryptDict, id0: &[u8], pw: &str) -> R<FileKey> {
    let mk = |key: Vec<u8>, auth: Auth, perms_ok: Option<bool>| FileKey {
        key,
        revision: d.r,
        stm: d.stm,
        str: d.str,
        auth,
        permissions: Permissions::from_p(d.p),
        encrypt_metadata: d.encrypt_metadata,
        perms_ok,
    };
    if d.r >= 5 {
        if d.u.len() < 48 || d.o.len() < 48 || d.ue.len() < 32 || d.oe.len() < 32 {
            return Err(Error::Malformed("/U, /O, /UE or /OE too short for AES-256"));
        }
        let p = utf8_127(pw);
        let u48 = &d.u[..48];
        if ct_eq(&hash_v5(d.r, p, &d.o[32..40], u48), &d.o[..32]) {
            let key = aes256_unwrap(&hash_v5(d.r, p, &d.o[40..48], u48), &d.oe).unwrap();
            let ok = perms_check(d, &key);
            return Ok(mk(key, Auth::Owner, ok));
        }
        if ct_eq(&hash_v5(d.r, p, &d.u[32..40], &[]), &d.u[..32]) {
            let key = aes256_unwrap(&hash_v5(d.r, p, &d.u[40..48], &[]), &d.ue).unwrap();
            let ok = perms_check(d, &key);
            return Ok(mk(key, Auth::User, ok));
        }
        return Err(Error::WrongPassword);
    }
    if d.o.len() < 32 || d.u.len() < 32 {
        return Err(Error::Malformed("/O or /U shorter than 32 bytes"));
    }
    if !(5..=16).contains(&d.key_len) {
        return Err(Error::Malformed("RC4 and AES-128 keys are 5 to 16 bytes"));
    }
    let forms = legacy_forms(pw);
    for f in &forms {
        if let Some(k) = legacy_owner(d, id0, f) {
            return Ok(mk(k, Auth::Owner, None));
        }
    }
    for f in &forms {
        if let Some(k) = legacy_user(d, id0, &pad32(f)) {
            return Ok(mk(k, Auth::User, None));
        }
    }
    Err(Error::WrongPassword)
}

// ------------------------------------------------------ strings, streams

/// What a hook is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A string inside an object.
    String,
    /// A stream's data.
    Stream,
}

fn object_key(fk: &FileKey, num: u32, generation: u16, aes: bool) -> Vec<u8> {
    let mut m = Md5::new();
    m.update(&fk.key);
    m.update(&num.to_le_bytes()[..3]);
    m.update(&generation.to_le_bytes());
    if aes {
        m.update(b"sAlT");
    }
    let mut h = m.finish();
    h.truncate((fk.key.len() + 5).min(16));
    h
}

fn aes_cbc_open(key: &[u8], data: &[u8]) -> Vec<u8> {
    if data.len() < 16 {
        return Vec::new();
    }
    let iv: [u8; 16] = data[..16].try_into().unwrap();
    let body = &data[16..];
    let mut v = body[..body.len() / 16 * 16].to_vec();
    Aes::new(key).unwrap().cbc_decrypt(&iv, &mut v);
    if let Some(&n) = v.last() {
        let n = n as usize;
        if (1..=16).contains(&n)
            && n <= v.len()
            && v[v.len() - n..].iter().all(|&b| b as usize == n)
        {
            v.truncate(v.len() - n);
        }
    }
    v
}

fn aes_cbc_seal(key: &[u8], iv: [u8; 16], data: &[u8]) -> Vec<u8> {
    let n = 16 - data.len() % 16;
    let mut v = Vec::with_capacity(16 + data.len() + n);
    v.extend_from_slice(&iv);
    v.extend_from_slice(data);
    v.resize(16 + data.len() + n, n as u8);
    Aes::new(key).unwrap().cbc_encrypt(&iv, &mut v[16..]);
    v
}

/// Decrypts one string or stream of object `num` generation `generation`.
/// Lenient like viewers: AES data cut short loses its partial block, and
/// bad padding is kept rather than refused.
pub fn decrypt_object(fk: &FileKey, num: u32, generation: u16, kind: Kind, data: &[u8]) -> Vec<u8> {
    let m = if kind == Kind::String { fk.str } else { fk.stm };
    match m {
        Method::Identity => data.to_vec(),
        Method::Rc4 => Rc4::crypt(&object_key(fk, num, generation, false), data),
        Method::AesV2 => aes_cbc_open(&object_key(fk, num, generation, true), data),
        Method::AesV3 => aes_cbc_open(&fk.key, data),
    }
}

/// [`decrypt_object`] as a closure for `pdfpages::Doc::open_with` (the
/// product maps `pdfpages::Kind` to [`Kind`]).
pub fn object_decryptor(fk: &FileKey) -> impl Fn(u32, u16, Kind, &[u8]) -> Vec<u8> + '_ {
    move |num, generation, kind, data| decrypt_object(fk, num, generation, kind, data)
}

/// Encrypts strings and streams for a new file; AES IVs come from the
/// caller's [`Rng`].
pub struct Encryptor {
    key: FileKey,
    rng: RefCell<Rng>,
}

impl Encryptor {
    /// Encrypts one string or stream of object `num` generation `generation`.
    pub fn encrypt(&self, num: u32, generation: u16, kind: Kind, data: &[u8]) -> Vec<u8> {
        let fk = &self.key;
        let m = if kind == Kind::String { fk.str } else { fk.stm };
        let mut iv = [0u8; 16];
        if matches!(m, Method::AesV2 | Method::AesV3) {
            self.rng.borrow_mut().fill(&mut iv);
        }
        match m {
            Method::Identity => data.to_vec(),
            Method::Rc4 => Rc4::crypt(&object_key(fk, num, generation, false), data),
            Method::AesV2 => aes_cbc_seal(&object_key(fk, num, generation, true), iv, data),
            Method::AesV3 => aes_cbc_seal(&fk.key, iv, data),
        }
    }

    /// [`Encryptor::encrypt`] as a closure for `pdfpages::assemble_with`.
    pub fn hook(&self) -> impl Fn(u32, u16, Kind, &[u8]) -> Vec<u8> + '_ {
        move |num, generation, kind, data| self.encrypt(num, generation, kind, data)
    }

    /// The file key (to check the result opens).
    pub fn key(&self) -> &FileKey {
        &self.key
    }
}

/// Encryption strength of a new file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// AES-256, revision 6 (PDF 2.0, Acrobat X and later; the default).
    Aes256,
    /// AES-128, revision 4 (PDF 1.6, Acrobat 7 and later), for old
    /// readers. Passwords must be printable Latin-1.
    Aes128,
}

/// What [`new_encryption`] returns.
pub struct NewEncryption {
    /// The `/Encrypt` dictionary to write.
    pub dict: EncryptDict,
    /// The trailer `/ID` to write (two equal 16-byte strings; revision 4
    /// keys depend on the first).
    pub id: [Vec<u8>; 2],
    /// Encrypts each string and stream.
    pub encryptor: Encryptor,
}

/// New AES-256 (revision 6) encryption. `user_pw` opens the file (may be
/// empty for a file that opens freely but keeps `perms`); `owner_pw` lifts
/// the restrictions (empty means the same as `user_pw`). Both empty is a
/// usage error. `rng` supplies the key, salts and IVs.
pub fn new_encryption(
    user_pw: &str,
    owner_pw: &str,
    perms: Permissions,
    rng: &mut Rng,
) -> R<NewEncryption> {
    new_encryption_with(Level::Aes256, user_pw, owner_pw, perms, rng)
}

/// [`new_encryption`] at a chosen [`Level`].
pub fn new_encryption_with(
    level: Level,
    user_pw: &str,
    owner_pw: &str,
    perms: Permissions,
    rng: &mut Rng,
) -> R<NewEncryption> {
    if user_pw.is_empty() && owner_pw.is_empty() {
        return Err(Error::Usage("empty password"));
    }
    let owner_pw = if owner_pw.is_empty() {
        user_pw
    } else {
        owner_pw
    };
    let p = perms.to_p();
    let id = rng.bytes(16);
    let dict = match level {
        Level::Aes256 => {
            let (up, op) = (utf8_127(user_pw), utf8_127(owner_pw));
            let key = rng.bytes(32);
            let salts = rng.bytes(32);
            let mut u = hash_v5(6, up, &salts[0..8], &[]).to_vec();
            u.extend_from_slice(&salts[0..16]);
            let mut ue = key.clone();
            Aes::new(&hash_v5(6, up, &salts[8..16], &[]))
                .unwrap()
                .cbc_encrypt(&[0; 16], &mut ue);
            let mut o = hash_v5(6, op, &salts[16..24], &u).to_vec();
            o.extend_from_slice(&salts[16..32]);
            let mut oe = key.clone();
            Aes::new(&hash_v5(6, op, &salts[24..32], &u))
                .unwrap()
                .cbc_encrypt(&[0; 16], &mut oe);
            let mut pb = [0u8; 16];
            pb[..4].copy_from_slice(&p.to_le_bytes());
            pb[4..8].copy_from_slice(&[0xff; 4]);
            pb[8] = b'T';
            pb[9..12].copy_from_slice(b"adb");
            rng.fill(&mut pb[12..16]);
            Aes::new(&key).unwrap().encrypt_block(&mut pb);
            EncryptDict {
                v: 5,
                r: 6,
                key_len: 32,
                o,
                u,
                oe,
                ue,
                perms: pb.to_vec(),
                p,
                encrypt_metadata: true,
                stm: Method::AesV3,
                str: Method::AesV3,
            }
        }
        Level::Aes128 => {
            let (Some(up), Some(op)) = (pdfdoc(user_pw), pdfdoc(owner_pw)) else {
                return Err(Error::Usage(
                    "AES-128 passwords must be printable Latin-1 (use AES-256 for others)",
                ));
            };
            let rk = owner_rc4_key(4, 16, &op);
            let mut o = Rc4::crypt(&rk, &pad32(&up));
            for i in 1..=19u8 {
                o = Rc4::crypt(&xor_key(&rk, i), &o);
            }
            let mut d = EncryptDict {
                v: 4,
                r: 4,
                key_len: 16,
                o,
                u: Vec::new(),
                oe: Vec::new(),
                ue: Vec::new(),
                perms: Vec::new(),
                p,
                encrypt_metadata: true,
                stm: Method::AesV2,
                str: Method::AesV2,
            };
            let key = legacy_key(&d, &id, &pad32(&up));
            let mut u = legacy_u(&d, &key, &id);
            u.extend_from_slice(&rng.bytes(16));
            d.u = u;
            d
        }
    };
    let key = open_key(&dict, &id, owner_pw)?;
    // The encryptor gets its own generator, seeded from the caller's, so the
    // two never repeat each other's output.
    let rng = Rng::new(&rng.bytes(64)).expect("64-byte seed");
    let encryptor = Encryptor {
        key,
        rng: RefCell::new(rng),
    };
    Ok(NewEncryption {
        dict,
        id: [id.clone(), id],
        encryptor,
    })
}

/// The password form [`open_key`] tries first, for messages: `None` when
/// the password is ASCII (every reader encodes it the same way).
pub fn encoding_note(pw: &str, revision: u32) -> Option<String> {
    if pw.is_ascii() {
        return None;
    }
    Some(String::from(if revision >= 5 {
        "UTF-8 (SASLprep not applied)"
    } else if pdfdoc(pw).is_some() {
        "PDFDocEncoding, then UTF-8"
    } else {
        "UTF-8 (revisions 2-4 have no standard for this password)"
    }))
}
