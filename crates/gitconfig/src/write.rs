//! Writing config text the way git writes it.
//!
//! [`push_section`] and [`push_pair`] are git's `store_create_section` and
//! `write_pair` (v2.43.7 and later: values with a carriage return are quoted,
//! the fix for CVE-2025-48384). [`write_canonical`] serializes a list of
//! entries so that git reads back exactly the same list.

use alloc::vec::Vec;

use crate::Entry;
use crate::key::split3;
use crate::parse::{is_alpha, is_keychar};

/// `store_create_section`: the header for `base` (`section` or
/// `section.subsection`), followed by a line feed. Everything after the first
/// dot is the subsection; `"` and `\` in it are escaped.
pub fn push_section(out: &mut Vec<u8>, base: &[u8]) {
    match base.iter().position(|&c| c == b'.') {
        Some(dot) => {
            out.push(b'[');
            out.extend_from_slice(&base[..dot]);
            out.extend_from_slice(b" \"");
            for &c in &base[dot + 1..] {
                if c == b'"' || c == b'\\' {
                    out.push(b'\\');
                }
                out.push(c);
            }
            out.extend_from_slice(b"\"]\n");
        }
        None => {
            out.push(b'[');
            out.extend_from_slice(base);
            out.extend_from_slice(b"]\n");
        }
    }
}

/// The value as `write_pair` spells it: in double quotes when it starts or
/// ends with a space or holds `;`, `#` or CR; LF, TAB, `"` and `\` escaped.
///
/// ```
/// assert_eq!(gitconfig::write::quote_value(b"vim -f"), b"vim -f");
/// assert_eq!(gitconfig::write::quote_value(b" a;b\t"), br#"" a;b\t""#);
/// ```
pub fn quote_value(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len() + 2);
    push_value(&mut out, value);
    out
}

fn push_value(out: &mut Vec<u8>, value: &[u8]) {
    let quote = value.first() == Some(&b' ')
        || value.last() == Some(&b' ')
        || value.iter().any(|&c| c == b';' || c == b'#' || c == b'\r');
    if quote {
        out.push(b'"');
    }
    for &c in value {
        match c {
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'"' | b'\\' => {
                out.push(b'\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    if quote {
        out.push(b'"');
    }
}

/// `write_pair`: `\t<name> = <value>\n`.
pub fn push_pair(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.push(b'\t');
    out.extend_from_slice(name);
    out.extend_from_slice(b" = ");
    push_value(out, value);
    out.push(b'\n');
}

/// An entry [`write_canonical`] cannot express so that git reads it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Unrepresentable {
    /// Index of the entry.
    pub index: usize,
}

impl core::fmt::Display for Unrepresentable {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "entry {} cannot be written as git config text",
            self.index
        )
    }
}

fn valid_name(name: &[u8]) -> bool {
    !name.is_empty()
        && is_alpha(name[0])
        && name
            .iter()
            .all(|&c| is_keychar(c) && !c.is_ascii_uppercase())
}

/// Serialize entries so that git lists exactly these keys and values, in
/// this order: a header whenever the section changes, then
/// `\t<name> = <value>` lines (`\t<name>` for a variable without a value).
///
/// The output is a fixed point: parsing it gives the same entries, and
/// writing those gives the same bytes. Fails only for entries no config file
/// can produce: a variable without a section after one with a section, or a
/// name that is not lower-case `[a-z][a-z0-9-]*`, or a value or subsection
/// with a NUL or a subsection with a line feed.
pub fn write_canonical<'a, I>(entries: I) -> Result<Vec<u8>, Unrepresentable>
where
    I: IntoIterator<Item = &'a Entry>,
{
    let mut out = Vec::new();
    let mut current: Option<&[u8]> = None;
    for (index, e) in entries.into_iter().enumerate() {
        let key = e.key();
        let bad = Unrepresentable { index };
        let (_, _, name) = split3(key);
        if !valid_name(name) {
            return Err(bad);
        }
        if let Some(v) = e.value() {
            if v.contains(&0) {
                return Err(bad);
            }
        }
        let base = key.iter().rposition(|&c| c == b'.').map(|l| &key[..l]);
        match base {
            None => {
                // Only possible before the first header.
                if current.is_some() {
                    return Err(bad);
                }
            }
            Some(base) => {
                if base.is_empty() {
                    return Err(bad);
                }
                if current != Some(base) {
                    let (section, sub, _) = split3(key);
                    if !section
                        .iter()
                        .all(|&c| is_keychar(c) && !c.is_ascii_uppercase())
                    {
                        return Err(bad);
                    }
                    if let Some(sub) = sub {
                        if sub.contains(&b'\n') || sub.contains(&0) {
                            return Err(bad);
                        }
                    }
                    push_section(&mut out, base);
                    current = Some(base);
                }
            }
        }
        match e.value() {
            Some(v) => push_pair(&mut out, name, v),
            None => {
                out.push(b'\t');
                out.extend_from_slice(name);
                out.push(b'\n');
            }
        }
    }
    Ok(out)
}

/// Why [`write_portable`] cannot write an entry so that every reader agrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnportableReason {
    /// [`write_canonical`] cannot write it either.
    Unrepresentable,
    /// A variable before the first section: libgit2 is the only other
    /// reader that keeps it.
    NoSection,
    /// A variable without a value, and [`Portable::valueless_as_true`] is
    /// off: go-git reads it as `""`, dulwich as `"true"`.
    Valueless,
    /// A carriage return in a value: go-git drops it even inside quotes.
    CarriageReturn,
    /// A subsection that needs an escape (`"` or `\`) or is empty: readers
    /// disagree on subsection escapes, go-git rejects `""`.
    Subsection,
    /// A section name that does not start with a letter.
    SectionName,
    /// Bytes that are not UTF-8: GitPython cannot read the file.
    NotUtf8,
}

/// An entry [`write_portable`] cannot write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Unportable {
    /// Index of the entry.
    pub index: usize,
    /// What is wrong with it.
    pub reason: UnportableReason,
}

impl core::fmt::Display for Unportable {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let why = match self.reason {
            UnportableReason::Unrepresentable => "cannot be written as git config text",
            UnportableReason::NoSection => "has no section",
            UnportableReason::Valueless => "has no value",
            UnportableReason::CarriageReturn => "has a carriage return in its value",
            UnportableReason::Subsection => "has an empty subsection or one that needs escapes",
            UnportableReason::SectionName => "has a section name not starting with a letter",
            UnportableReason::NotUtf8 => "is not UTF-8",
        };
        write!(f, "entry {} {why}", self.index)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Unportable {}

/// Options for [`write_portable`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Portable {
    /// Write a variable without a value as `name = true`. git reads both
    /// as true, but `git config --get` prints `true` instead of nothing.
    pub valueless_as_true: bool,
}

/// A value byte that every measured reader takes literally outside quotes.
fn plain(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b" -_.,:/@+~%^&*()!?{}<>|'$".contains(&c) || c >= 0x80
}

/// Serialize entries so that git *and* libgit2, gix-config, dulwich,
/// GitPython and go-git all read the same values (FINDINGS.md §8).
///
/// Like [`write_canonical`], but a value that is not plain (letters, digits,
/// inner spaces, UTF-8 and `-_.,:/@+~%^&*()!?{}<>|'$`) is written whole in
/// double quotes, the only quoting every reader handles; and entries some
/// reader cannot get right fail with an [`UnportableReason`]. The output
/// is a fixed point of parse + write, and none of its `lint` findings
/// concern how those readers read values (what remains is whole-value
/// quoting, which generic INI parsers keep, and findings about editing or
/// URL semantics). On the differential corpus, 66,801 of the 80,710 files
/// git reads are portable, and all five libraries read each of the 30,462
/// distinct outputs as git does (`tests/readers.rs`).
///
/// ```
/// use gitconfig::write::{write_portable, Portable};
/// let cfg = gitconfig::parse(b"[alias]\n\tlg = log \\\n--oneline ; short\n[core]\n\tbare\n")?;
/// let out = write_portable(cfg.entries(), Portable { valueless_as_true: true })?;
/// assert_eq!(out, b"[alias]\n\tlg = log --oneline\n[core]\n\tbare = true\n");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn write_portable<'a, I>(entries: I, opts: Portable) -> Result<Vec<u8>, Unportable>
where
    I: IntoIterator<Item = &'a Entry>,
{
    let mut out = Vec::new();
    let mut current: Option<&[u8]> = None;
    for (index, e) in entries.into_iter().enumerate() {
        let fail = |reason| Unportable { index, reason };
        let key = e.key();
        let (section, sub, name) = split3(key);
        if !valid_name(name) {
            return Err(fail(UnportableReason::Unrepresentable));
        }
        let Some(base) = key.iter().rposition(|&c| c == b'.').map(|l| &key[..l]) else {
            return Err(fail(UnportableReason::NoSection));
        };
        if !section.first().is_some_and(u8::is_ascii_lowercase)
            || !section
                .iter()
                .all(|&c| is_keychar(c) && !c.is_ascii_uppercase())
        {
            return Err(fail(UnportableReason::SectionName));
        }
        if let Some(sub) = sub {
            if sub.is_empty() || sub.iter().any(|&c| matches!(c, b'"' | b'\\' | b'\n' | 0)) {
                return Err(fail(UnportableReason::Subsection));
            }
            if core::str::from_utf8(sub).is_err() {
                return Err(fail(UnportableReason::NotUtf8));
            }
        }
        let value: &[u8] = match e.value() {
            Some(v) => v,
            None if opts.valueless_as_true => b"true",
            None => return Err(fail(UnportableReason::Valueless)),
        };
        if value.contains(&0) {
            return Err(fail(UnportableReason::Unrepresentable));
        }
        if value.contains(&b'\r') {
            return Err(fail(UnportableReason::CarriageReturn));
        }
        if core::str::from_utf8(value).is_err() {
            return Err(fail(UnportableReason::NotUtf8));
        }
        if current != Some(base) {
            push_section(&mut out, base);
            current = Some(base);
        }
        out.push(b'\t');
        out.extend_from_slice(name);
        out.extend_from_slice(b" = ");
        let bare = value.iter().all(|&c| plain(c))
            && value.first() != Some(&b' ')
            && value.last() != Some(&b' ');
        if bare {
            out.extend_from_slice(value);
        } else {
            out.push(b'"');
            for &c in value {
                match c {
                    b'\n' => out.extend_from_slice(b"\\n"),
                    b'\t' => out.extend_from_slice(b"\\t"),
                    b'"' | b'\\' => {
                        out.push(b'\\');
                        out.push(c);
                    }
                    _ => out.push(c),
                }
            }
            out.push(b'"');
        }
        out.push(b'\n');
    }
    Ok(out)
}
