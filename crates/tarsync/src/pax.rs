//! Strict pax extended header (`x` / `g`) record parsing.

use crate::rules::{Ambiguity, Rule};
use alloc::collections::BTreeSet;
use alloc::string::String;

/// Values from one pax header that tarsync interprets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pax {
    pub path: Option<String>,
    pub linkpath: Option<String>,
    pub size: Option<u64>,
    pub uid: Option<u64>,
    pub gid: Option<u64>,
    pub mtime: Option<u64>,
    pub uname: Option<String>,
    pub gname: Option<String>,
}

/// Keys that change what a member is or who owns it. A global header may
/// not set them, because only some readers apply global headers.
const IDENTITY: &[&[u8]] = &[
    b"path", b"linkpath", b"size", b"uid", b"gid", b"uname", b"gname", b"mtime", b"atime", b"ctime",
];

fn unsupported(key: &[u8]) -> bool {
    key == b"hdrcharset"
        || key.starts_with(b"GNU.")
        || key == b"SCHILY.filetype"
        || key == b"SCHILY.realsize"
        || key == b"SCHILY.offset"
}

fn decimal(v: &[u8]) -> Option<u64> {
    if v.is_empty() || v.len() > 19 || !v.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = v.iter().fold(0u64, |n, &c| n * 10 + u64::from(c - b'0'));
    if n > i64::MAX as u64 { None } else { Some(n) }
}

/// `digits` or `digits.digits`; returns the whole seconds and whether the
/// fraction is non-zero.
fn time(v: &[u8]) -> Option<(u64, bool)> {
    match v.iter().position(|&c| c == b'.') {
        None => Some((decimal(v)?, false)),
        Some(i) => {
            let frac = &v[i + 1..];
            if frac.is_empty() || !frac.iter().all(u8::is_ascii_digit) {
                return None;
            }
            Some((decimal(&v[..i])?, frac.iter().any(|&c| c != b'0')))
        }
    }
}

fn text(v: &[u8], off: u64) -> Result<String, Ambiguity> {
    if v.contains(&0) {
        return Err(Ambiguity::at(Rule::PaxBadValue, off));
    }
    match core::str::from_utf8(v) {
        Ok(s) => Ok(String::from(s)),
        Err(_) => Err(Ambiguity::at(Rule::NotUtf8, off)),
    }
}

/// Parse the data of a pax header that starts at `off`.
pub(crate) fn parse(data: &[u8], global: bool, off: u64) -> Result<Pax, Ambiguity> {
    let syntax = Ambiguity::at(Rule::PaxSyntax, off);
    let mut pax = Pax::default();
    let mut seen: BTreeSet<&[u8]> = BTreeSet::new();
    let mut pos = 0;
    while pos < data.len() {
        let rest = &data[pos..];
        let sp = rest.iter().position(|&c| c == b' ').ok_or(syntax)?;
        let digits = &rest[..sp];
        if digits.is_empty() || digits[0] == b'0' || sp > 19 || !digits.iter().all(u8::is_ascii_digit) {
            return Err(syntax);
        }
        let len = digits.iter().fold(0usize, |n, &c| n * 10 + usize::from(c - b'0'));
        if len > rest.len() || len < sp + 4 || rest[len - 1] != b'\n' {
            return Err(syntax);
        }
        let body = &rest[sp + 1..len - 1];
        let eq = body.iter().position(|&c| c == b'=').ok_or(syntax)?;
        let (key, value) = (&body[..eq], &body[eq + 1..]);
        // GNU tar skips blanks before the key, node-tar 8 drops the record.
        let blank = matches!(key.first(), Some(b' ' | b'\t'));
        if key.is_empty() || blank || key.contains(&0) || key.contains(&b'\n') || core::str::from_utf8(key).is_err() {
            return Err(syntax);
        }
        if !seen.insert(key) {
            return Err(Ambiguity::at(Rule::PaxDuplicateKey, off));
        }
        if value.is_empty() {
            return Err(Ambiguity::at(Rule::PaxEmptyValue, off));
        }
        if value.contains(&b'\n') {
            return Err(Ambiguity::at(Rule::PaxNewline, off));
        }
        if unsupported(key) {
            return Err(Ambiguity::at(Rule::PaxUnsupportedKey, off));
        }
        if global && IDENTITY.contains(&key) {
            return Err(Ambiguity::at(Rule::GlobalOverride, off));
        }
        let bad = Ambiguity::at(Rule::PaxBadValue, off);
        match key {
            b"path" => pax.path = Some(text(value, off)?),
            b"linkpath" => pax.linkpath = Some(text(value, off)?),
            b"uname" => pax.uname = Some(text(value, off)?),
            b"gname" => pax.gname = Some(text(value, off)?),
            b"size" => pax.size = Some(decimal(value).ok_or(bad)?),
            b"uid" => pax.uid = Some(decimal(value).ok_or(bad)?),
            b"gid" => pax.gid = Some(decimal(value).ok_or(bad)?),
            b"mtime" => pax.mtime = Some(time(value).ok_or(bad)?.0),
            b"atime" | b"ctime" => {
                time(value).ok_or(bad)?;
            }
            _ => {}
        }
        pos += len;
    }
    Ok(pax)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(data: &[u8]) -> Option<Rule> {
        parse(data, false, 0).err().map(|e| e.rule)
    }

    #[test]
    fn records() {
        let p = parse(b"13 path=abcd\n12 size=100\n", false, 0).unwrap();
        assert_eq!(p.path.as_deref(), Some("abcd"));
        assert_eq!(p.size, Some(100));
        assert_eq!(rule(b"13 path=abcd\n13 path=abcd\n"), Some(Rule::PaxDuplicateKey));
        assert_eq!(rule(b"013 path=abc\n"), Some(Rule::PaxSyntax));
        assert_eq!(rule(b"14 path=abcd\n"), Some(Rule::PaxSyntax));
        assert_eq!(rule(b"13 path=abcd\n\0\0"), Some(Rule::PaxSyntax));
        assert_eq!(rule(b"14  path=abcd\n"), Some(Rule::PaxSyntax), "GNU skips the blank");
        assert_eq!(rule(b"14 \tpath=abcd\n"), Some(Rule::PaxSyntax));
        assert_eq!(rule(b"8 size=\n"), Some(Rule::PaxEmptyValue));
        assert_eq!(rule(b"12 size=+10\n"), Some(Rule::PaxBadValue));
        assert_eq!(rule(b"12 size=1_0\n"), Some(Rule::PaxBadValue));
        assert_eq!(rule(b"18 hdrcharset=BIN\n"), Some(Rule::PaxUnsupportedKey));
        assert_eq!(parse(b"21 comment=abcdefghi\n", true, 0).map(|_| ()), Ok(()));
        assert_eq!(parse(b"13 path=abcd\n", true, 0).unwrap_err().rule, Rule::GlobalOverride);
        assert_eq!(parse(b"20 mtime=1700000000\n", false, 0).unwrap().mtime, Some(1_700_000_000));
        assert_eq!(rule(b"17 mtime=-170000\n"), Some(Rule::PaxBadValue));
    }
}
