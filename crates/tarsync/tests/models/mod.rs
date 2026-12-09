//! Executable models of the six tar readers behind tarsync's agreement claim.
//!
//! Each model transcribes, from the pinned reader's source, the code path the
//! differential oracle (`research/tarsync/oracles/`) drives: how the reader
//! walks the blocks, decodes header fields, applies pax and GNU extensions,
//! and when it stops or fails. Each returns the oracle's normalized member
//! list (see `research/tarsync/oracles/README.md`), so a model's digest can
//! be compared with the digest the real reader produced.
//!
//! | model | reader | source |
//! |---|---|---|
//! | `gnu` | GNU tar 1.35, `tar -xvvO` | `src/list.c`, `src/xheader.c`, `src/extract.c`, `src/names.c` |
//! | `python` | CPython 3.13 `tarfile` | `Lib/tarfile.py` |
//! | `go` | Go 1.24.7 `archive/tar` | `src/archive/tar/reader.go`, `strconv.go`, `format.go` |
//! | `tarrs` | tar-rs 0.4.46 | `src/archive.rs`, `src/header.rs`, `src/entry.rs`, `src/pax.rs` |
//! | `node7` | node-tar 7.5.24 (non-strict `Parser`) | `dist/commonjs/parse.js`, `header.js`, `pax.js`, `read-entry.js`, `large-numbers.js` |
//! | `node8` | node-tar 8.1.5 (non-strict `entriesSync`) | `dist/commonjs/parser.js`, `entries.js`, `header.js`, `pax.js`, `read-entry.js` |
//!
//! The models are test code: they are checked against the recorded verdicts
//! of the real readers (`tests/models_fidelity.rs`) and used by the
//! bounded-exhaustive check (`tests/bounded.rs`).
#![allow(dead_code)]

pub mod gnu;
pub mod go;
pub mod node;
pub mod python;
pub mod tarrs;

use super::common::sha256;

pub const BLOCK: usize = 512;

/// One member as an oracle reports it (mtime left out, as in the digest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    /// `F D S H C B P` or `?x` with the raw typeflag (latin-1)
    pub kind: String,
    /// path bytes, trailing `/` stripped
    pub name: Vec<u8>,
    pub link: Vec<u8>,
    /// content actually delivered, for `F` only
    pub data: Vec<u8>,
    pub mode: i64,
    /// as record.py prints the oracle's JSON value (`None` for JSON null)
    pub uid: String,
    pub gid: String,
    /// `"major,minor"` for `C`/`B`, else empty
    pub dev: String,
}

impl Rec {
    pub fn new(kind: String, name: &[u8], link: &[u8], mode: i64, uid: i64, gid: i64) -> Rec {
        let mut n = name.to_vec();
        while n.last() == Some(&b'/') {
            n.pop();
        }
        Rec {
            kind,
            name: n,
            link: link.to_vec(),
            data: Vec::new(),
            mode: mode & 0o7777,
            uid: uid.to_string(),
            gid: gid.to_string(),
            dev: String::new(),
        }
    }
}

/// What one reader made of one archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub m: Vec<Rec>,
    pub err: Option<String>,
}

impl Listing {
    pub fn fail(mut self, e: impl Into<String>) -> Listing {
        self.err = Some(e.into());
        self
    }
    pub fn ok(&self) -> bool {
        self.err.is_none()
    }
}

/// Same serialization as `research/tarsync/record.py` `digest_text`.
pub fn listing_text(l: &Listing) -> String {
    let mut s = String::new();
    for r in &l.m {
        let (size, sha) = if r.kind == "F" {
            (r.data.len() as u64, sha256::hex(&sha256::sha256(&r.data))[..16].to_string())
        } else {
            (0, String::new())
        };
        s.push_str(&format!(
            "{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1e",
            r.kind,
            sha256::hex(&r.name),
            sha256::hex(&r.link),
            size,
            r.mode,
            sha,
            r.uid,
            r.gid,
            r.dev
        ));
    }
    s
}

/// The 12-hex digest record.py stores, or `None` if the reader failed.
pub fn digest(l: &Listing) -> Option<String> {
    if l.err.is_some() {
        return None;
    }
    Some(sha256::hex(&sha256::sha256(listing_text(l).as_bytes()))[..12].to_string())
}

/// Oracle letters in record order, and the models behind them.
pub const READERS: [(char, &str); 6] =
    [('g', "GNU tar 1.35"), ('p', "CPython 3.13"), ('o', "Go 1.24.7"), ('r', "tar-rs 0.4.46"), ('7', "node-tar 7.5.24"), ('8', "node-tar 8.1.5")];

pub fn run(letter: char, a: &[u8]) -> Listing {
    match letter {
        'g' => gnu::read(a),
        'p' => python::read(a),
        'o' => go::read(a),
        'r' => tarrs::read(a),
        '7' => node::read(a, 7),
        '8' => node::read(a, 8),
        _ => unreachable!(),
    }
}

pub fn run_all(a: &[u8]) -> [Listing; 6] {
    [gnu::read(a), python::read(a), go::read(a), tarrs::read(a), node::read(a, 7), node::read(a, 8)]
}

// ------------------------------------------------------------------ helpers

pub fn block_at(a: &[u8], pos: usize) -> Option<&[u8; BLOCK]> {
    a.get(pos..pos.checked_add(BLOCK)?).map(|b| b.try_into().unwrap())
}

pub fn is_zero(b: &[u8]) -> bool {
    b.iter().all(|&c| c == 0)
}

/// Bytes up to the first NUL.
pub fn cstr(b: &[u8]) -> &[u8] {
    match b.iter().position(|&c| c == 0) {
        Some(i) => &b[..i],
        None => b,
    }
}

pub fn round_up(n: u64) -> u64 {
    n.div_ceil(BLOCK as u64) * BLOCK as u64
}

/// Unsigned and signed header sums with the checksum field read as spaces.
pub fn sums(h: &[u8; BLOCK]) -> (i64, i64) {
    let (mut u, mut s) = (0i64, 0i64);
    for (i, &c) in h.iter().enumerate() {
        let c = if (148..156).contains(&i) { b' ' } else { c };
        u += i64::from(c);
        s += i64::from(c as i8);
    }
    (u, s)
}

pub fn kind_letter(t: u8) -> Option<&'static str> {
    Some(match t {
        b'0' | 0 | b'7' => "F",
        b'1' => "H",
        b'2' => "S",
        b'3' => "C",
        b'4' => "B",
        b'5' => "D",
        b'6' => "P",
        _ => return None,
    })
}

pub fn other_kind(t: u8) -> String {
    format!("?{}", t as char)
}

/// Rust's `u64::from_str_radix` / `str::parse::<u64>`: an optional `+`, then
/// at least one digit of the radix, nothing else.
pub fn rust_parse_u64(s: &[u8], radix: u32) -> Option<u64> {
    let d = s.strip_prefix(b"+").unwrap_or(s);
    if d.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for &c in d {
        let x = (c as char).to_digit(radix)?;
        v = v.checked_mul(u64::from(radix))?.checked_add(u64::from(x))?;
    }
    Some(v)
}

/// Rust `str::trim` on a byte string that is valid UTF-8 (ASCII whitespace
/// is all that can occur next to ASCII digits; multibyte whitespace such as
/// U+00A0 or U+3000 is handled too).
pub fn rust_trim(s: &str) -> &str {
    s.trim()
}

/// Go `strconv.ParseInt(s, 10, 64)`: optional sign, decimal digits, no
/// underscores (base 10), range-checked.
pub fn go_parse_int(s: &[u8]) -> Option<i64> {
    let (neg, d) = match s.first() {
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    if d.is_empty() || !d.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut v: u128 = 0;
    for &c in d {
        v = v * 10 + u128::from(c - b'0');
        if v > (1u128 << 64) {
            return None;
        }
    }
    if neg {
        if v > (1u128 << 63) { None } else { Some((v as i128).wrapping_neg() as i64) }
    } else if v > i64::MAX as u128 {
        None
    } else {
        Some(v as i64)
    }
}

/// Python `int(s, base)` for base 8 or 10 on an already-decoded ASCII string:
/// surrounding whitespace, optional sign, optional `0o` prefix for base 8,
/// single underscores between digits.
pub fn py_int(s: &str, base: u32) -> Option<i128> {
    let t = s.trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c));
    let (neg, mut d) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    if base == 8 && (d.starts_with("0o") || d.starts_with("0O")) {
        // with a prefix, one underscore may come before the first digit
        d = d[2..].strip_prefix('_').unwrap_or(&d[2..]);
    }
    // digit ("_"? digit)*
    let b = d.as_bytes();
    if b.is_empty() || b[0] == b'_' || b[b.len() - 1] == b'_' || d.contains("__") {
        return None;
    }
    let mut v: i128 = 0;
    for &c in b.iter().filter(|&&c| c != b'_') {
        let x = (c as char).to_digit(base)?;
        v = v.checked_mul(i128::from(base))?.checked_add(i128::from(x))?;
    }
    Some(if neg { -v } else { v })
}

/// Whitespace for Python's `str.strip()` on ASCII: space, \t \n \v \f \r and
/// the separators \x1c-\x1f.
pub fn py_is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0x1c..=0x1f)
}

/// UTF-8 decode with replacement (what node's `buf.toString('utf8')` does),
/// returned as UTF-8 bytes.
pub fn utf8_lossy(b: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(b).into_owned().into_bytes()
}
