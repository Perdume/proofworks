//! Strict field decoding for one 512-byte header block.

use crate::rules::{Ambiguity, Field, Rule};

pub(crate) const BLOCK: usize = 512;
pub(crate) type Block = [u8; BLOCK];

/// The three accepted header layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// POSIX ustar / pax: magic `ustar\0`, version `00`. Has a path prefix.
    Posix,
    /// GNU: magic `ustar `, version ` \0`. Bytes 345.. hold GNU-only fields.
    Gnu,
    /// Unix v7: magic and everything after `linkname` is zero, except
    /// device fields that GNU tar `--format=v7` fills.
    V7,
    /// Old ustar: magic `ustar\0`, version `\0\0`. Go treats it as v7, GNU
    /// tar and CPython as POSIX, so the prefix must be empty.
    OldUstar,
}

#[inline]
pub(crate) fn slice(h: &Block, f: Field) -> &[u8] {
    let (a, b) = f.range();
    &h[a..b]
}

/// Strict octal: optional leading spaces, at least one digit, then only
/// NUL/space up to the end of the field.
pub(crate) fn octal(b: &[u8]) -> Option<u64> {
    let mut i = 0;
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    let start = i;
    let mut v: u64 = 0;
    while i < b.len() && (b'0'..=b'7').contains(&b[i]) {
        v = v.checked_mul(8)?.checked_add(u64::from(b[i] - b'0'))?;
        i += 1;
    }
    if i == start || !b[i..].iter().all(|&c| c == 0 || c == b' ') {
        return None;
    }
    Some(v)
}

/// GNU base-256: first byte exactly 0x80, value big-endian in the rest,
/// below 2^53 (node-tar reads numbers as JavaScript doubles and drops the
/// member above that; Go stores int64; tar-rs reads only the low 8 bytes of
/// a 12-byte field).
pub(crate) fn base256(b: &[u8]) -> Option<u64> {
    if b.first() != Some(&0x80) {
        return None;
    }
    let n = b.len();
    let tail = if n > 8 {
        if b[1..n - 8].iter().any(|&c| c != 0) {
            return None;
        }
        &b[n - 8..]
    } else {
        &b[1..]
    };
    let v = tail.iter().fold(0u64, |v, &c| (v << 8) | u64::from(c));
    if v >= 1 << 53 { None } else { Some(v) }
}

/// Decoded view of one header block. Construction checks everything that
/// does not depend on neighbouring headers.
#[derive(Clone, Debug)]
pub(crate) struct Header<'a> {
    pub format: Format,
    pub typeflag: u8,
    pub mode: u64,
    pub uid: u64,
    pub gid: u64,
    pub size: u64,
    pub mtime: u64,
    pub devmajor: u64,
    pub devminor: u64,
    /// name field content (before the NUL)
    pub name: &'a [u8],
    pub linkname: &'a [u8],
    pub uname: &'a [u8],
    pub gname: &'a [u8],
    /// prefix content (POSIX only, else empty)
    pub prefix: &'a [u8],
}

pub(crate) fn is_zero(b: &Block) -> bool {
    b.iter().all(|&c| c == 0)
}

/// True if `b` passes the header checksum (signed or unsigned), so some
/// reader could take it for a header.
pub(crate) fn looks_like_header(b: &Block) -> bool {
    let (u, s) = sums(b);
    octal(slice(b, Field::Checksum)).is_some_and(|c| c == u || i64::try_from(c).ok() == Some(s))
}

/// Unsigned and signed header sums with the checksum field read as spaces.
pub(crate) fn sums(h: &Block) -> (u64, i64) {
    let (mut u, mut s) = (0u64, 0i64);
    for (i, &c) in h.iter().enumerate() {
        let c = if (148..156).contains(&i) { b' ' } else { c };
        u += u64::from(c);
        s += i64::from(c as i8);
    }
    (u, s)
}

fn cstr(h: &Block, f: Field, off: u64) -> Result<&[u8], Ambiguity> {
    let b = slice(h, f);
    match b.iter().position(|&c| c == 0) {
        None => Ok(b),
        Some(n) if b[n..].iter().all(|&c| c == 0) => Ok(&b[..n]),
        Some(_) => Err(Ambiguity::field(Rule::StringField, off, f)),
    }
}

/// The POSIX prefix up to its NUL. After the NUL only two layouts are
/// accepted: all zero, or the star/node-tar layout with atime and ctime as
/// octal at 476..488 and 488..500 (node-tar writes it; GNU tar parses those
/// times when it sees that layout and fails on anything that is not octal).
fn prefix_str(h: &Block, off: u64) -> Result<&[u8], Ambiguity> {
    let b = slice(h, Field::Prefix);
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    let rest = &h[345 + n..500];
    if rest.iter().all(|&c| c == 0) {
        return Ok(&b[..n]);
    }
    let star = n <= 130
        && h[345 + n..476].iter().all(|&c| c == 0)
        && octal(&h[476..488]).is_some()
        && octal(&h[488..500]).is_some();
    if star { Ok(&b[..n]) } else { Err(Ambiguity::field(Rule::StringField, off, Field::Prefix)) }
}

fn num(h: &Block, f: Field, off: u64, b256: bool, empty_ok: bool) -> Result<u64, Ambiguity> {
    let b = slice(h, f);
    let v = if b[0] & 0x80 != 0 {
        if b256 { base256(b) } else { None }
    } else if empty_ok && b.iter().all(|&c| c == 0) {
        Some(0)
    } else if f == Field::Size && b.iter().skip_while(|&&c| c != 0).any(|&c| c != 0) {
        // node-tar 8 reads the size as spaces, digits, spaces, then NULs
        // only, and fails the archive on a space after the NUL.
        None
    } else {
        octal(b)
    };
    v.ok_or(Ambiguity::field(Rule::NumericField, off, f))
}

impl<'a> Header<'a> {
    /// Decode a non-zero header block found at byte offset `off`.
    pub(crate) fn parse(raw: &'a Block, off: u64) -> Result<Header<'a>, Ambiguity> {
        // Checksum first: a block that fails it is not a header to anyone.
        // It must end in NUL or space: node-tar reads twelve bytes there.
        let stored = octal(slice(raw, Field::Checksum))
            .filter(|_| matches!(raw[155], 0 | b' '))
            .ok_or(Ambiguity::field(Rule::NumericField, off, Field::Checksum))?;
        let (u, s) = sums(raw);
        if stored != u {
            let rule = if i64::try_from(stored).ok() == Some(s) { Rule::ChecksumSigned } else { Rule::ChecksumMismatch };
            return Err(Ambiguity::field(rule, off, Field::Checksum));
        }

        let magic = slice(raw, Field::Magic);
        let format = match magic {
            b"ustar\x0000" => Format::Posix,
            b"ustar  \x00" => Format::Gnu,
            b"ustar\x00\x00\x00" => Format::OldUstar,
            [0, 0, 0, 0, 0, 0, 0, 0] => Format::V7,
            _ => return Err(Ambiguity::field(Rule::Magic, off, Field::Magic)),
        };
        let reserved_from = if format == Format::Posix { 500 } else { 345 };
        if raw[reserved_from..].iter().any(|&c| c != 0) {
            let field = if format == Format::Posix { Field::Reserved } else { Field::Prefix };
            return Err(Ambiguity::field(Rule::ReservedBytes, off, field));
        }
        if format == Format::V7 && raw[257..329].iter().any(|&c| c != 0) {
            return Err(Ambiguity::field(Rule::ReservedBytes, off, Field::Uname));
        }

        let typeflag = raw[156];
        let name = cstr(raw, Field::Name, off)?;
        let linkname = cstr(raw, Field::Linkname, off)?;
        let (uname, gname, prefix) = match format {
            Format::V7 => (&raw[0..0], &raw[0..0], &raw[0..0]),
            Format::Gnu | Format::OldUstar => (cstr(raw, Field::Uname, off)?, cstr(raw, Field::Gname, off)?, &raw[0..0]),
            Format::Posix => (cstr(raw, Field::Uname, off)?, cstr(raw, Field::Gname, off)?, prefix_str(raw, off)?),
        };
        Ok(Header {
            format,
            typeflag,
            mode: num(raw, Field::Mode, off, false, false)?,
            // cargo (tar-rs) and npm (node-tar) leave uid/gid all-NUL
            uid: num(raw, Field::Uid, off, true, true)?,
            gid: num(raw, Field::Gid, off, true, true)?,
            size: num(raw, Field::Size, off, true, false)?,
            mtime: num(raw, Field::Mtime, off, true, true)?,
            devmajor: num(raw, Field::DevMajor, off, false, true)?,
            devminor: num(raw, Field::DevMinor, off, false, true)?,
            name,
            linkname,
            uname,
            gname,
            prefix,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octal_forms() {
        assert_eq!(octal(b"0000644\0"), Some(0o644));
        assert_eq!(octal(b"000644 \0"), Some(0o644));
        assert_eq!(octal(b"   644 \0"), Some(0o644));
        assert_eq!(octal(b"77777777777\0"), Some(0o77777777777));
        assert_eq!(octal(b"777777777777"), Some(0o777777777777));
        assert_eq!(octal(b"\0000644\0"), None, "leading NUL: CPython reads 0, Go reads 0o644");
        assert_eq!(octal(b"644\0junk"), None);
        assert_eq!(octal(b"+644\0\0\0\0"), None);
        assert_eq!(octal(b"0008\0\0\0\0"), None);
        assert_eq!(octal(b"\0\0\0\0\0\0\0\0"), None);
        assert_eq!(octal(b"        "), None);
    }

    #[test]
    fn base256_forms() {
        let mut f = [0u8; 12];
        f[0] = 0x80;
        f[11] = 5;
        assert_eq!(base256(&f), Some(5));
        f[2] = 1;
        assert_eq!(base256(&f), None, "bytes outside the low 8 must be zero");
        let mut g = [0u8; 8];
        g[0] = 0xff;
        assert_eq!(base256(&g), None, "negative");
        g[0] = 0x80;
        g[7] = 1;
        assert_eq!(base256(&g), Some(1));
        let mut h = [0u8; 12];
        h[0] = 0x80;
        h[5] = 0x20; // 2^53
        assert_eq!(base256(&h), None, "node-tar drops members at 2^53 and above");
        h[5] = 0x1f;
        h[6..].fill(0xff);
        assert_eq!(base256(&h), Some((1 << 53) - 1));
    }
}
