//! Reading an ignore file into patterns, as git's `dir.c` does
//! (`add_patterns_from_buffer`, `trim_trailing_spaces`, `parse_path_pattern`)
//! and matching one pattern list (`last_matching_pattern_from_list`,
//! `match_basename`, `match_pathname`).

use crate::wildmatch::{self, ctype::is_glob_special, CASEFOLD, PATHNAME};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

/// The line started with `!`.
pub const NEGATIVE: u8 = 1;
/// The line ended with `/`: the pattern matches directories only.
pub const MUSTBEDIR: u8 = 2;
/// No `/` other than a trailing one: the pattern matches the base name.
pub const NODIR: u8 = 4;
/// `*` followed by a literal: matched as a suffix of the base name.
pub const ENDSWITH: u8 = 8;

/// Which git release's matching rules to follow. They differ in one place
/// only (`SPEC.md` 4.3): how a `**` glued to the literal start of a path
/// pattern behaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dialect {
    /// git 2.52.0 and later (tested: 2.56.1).
    #[default]
    Current,
    /// git before 2.52.0 (tested: 2.43.0): `foo**/bar` also matches
    /// `foo/x/bar` and `foobar`.
    Before2_52,
}

/// Matching options: git's `core.ignoreCase` and the [`Dialect`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub ignore_case: bool,
    pub dialect: Dialect,
}

/// One pattern, stored the way git stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    /// Pattern bytes after the leading `!` and without the trailing `/`.
    pub text: Box<[u8]>,
    /// Length of the leading run without `*`, `?`, `[`, `\`.
    pub nowildcardlen: usize,
    /// [`NEGATIVE`], [`MUSTBEDIR`], [`NODIR`], [`ENDSWITH`].
    pub flags: u8,
    /// 1-based line number in its file (git's `srcpos`).
    pub line: u32,
}

impl Pattern {
    /// Parse one already-trimmed line (`parse_path_pattern`).
    pub fn parse(line: &[u8], lineno: u32) -> Pattern {
        let mut p = wildmatch::cut_nul(line);
        let mut flags = 0;
        if p.first() == Some(&b'!') {
            flags |= NEGATIVE;
            p = &p[1..];
        }
        let full = p; // still carries the trailing '/'
        let mut len = p.len();
        if len > 0 && p[len - 1] == b'/' {
            len -= 1;
            flags |= MUSTBEDIR;
        }
        if !p[..len].contains(&b'/') {
            flags |= NODIR;
        }
        let nowildcardlen = simple_length(full).min(len);
        if full.first() == Some(&b'*') && simple_length(&full[1..]) == full.len() - 1 {
            flags |= ENDSWITH;
        }
        Pattern { text: p[..len].into(), nowildcardlen, flags, line: lineno }
    }

    /// The pattern as `git check-ignore -v` prints it: `!` if negative,
    /// the stored text, `/` if directory-only.
    pub fn display(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.text.len() + 2);
        if self.negative() {
            v.push(b'!');
        }
        v.extend_from_slice(&self.text);
        if self.flags & MUSTBEDIR != 0 {
            v.push(b'/');
        }
        v
    }

    #[inline]
    pub fn negative(&self) -> bool {
        self.flags & NEGATIVE != 0
    }
    #[inline]
    pub fn dir_only(&self) -> bool {
        self.flags & MUSTBEDIR != 0
    }

    /// Does this pattern match `path` (relative to the repository root),
    /// for a list whose base directory is `base` ("" or "dir/sub/")?
    /// `basename_at` is the offset of the base name in `path`.
    #[inline]
    pub fn matches(&self, path: &[u8], basename_at: usize, is_dir: bool, base: &[u8], mode: Mode) -> bool {
        if self.flags & MUSTBEDIR != 0 && !is_dir {
            return false;
        }
        if self.flags & NODIR != 0 {
            match_basename(&path[basename_at..], &self.text, self.nowildcardlen, self.flags, mode.ignore_case)
        } else {
            let baselen = if base.is_empty() { 0 } else { base.len() - 1 };
            match_pathname(path, &base[..baselen], &self.text, self.nowildcardlen, mode)
        }
    }
}

/// `simple_length`: bytes before the first glob-special byte.
pub(crate) fn simple_length(s: &[u8]) -> usize {
    s.iter().position(|&c| is_glob_special(c)).unwrap_or(s.len())
}

#[inline]
pub(crate) fn fspath_eq(a: &[u8], b: &[u8], icase: bool) -> bool {
    if icase { a.eq_ignore_ascii_case(b) } else { a == b }
}

#[inline]
fn fnmatch(pattern: &[u8], text: &[u8], flags: u32, icase: bool) -> bool {
    wildmatch::wildmatch(pattern, text, if icase { flags | CASEFOLD } else { flags })
}

/// git's `match_basename`.
pub(crate) fn match_basename(basename: &[u8], pat: &[u8], prefix: usize, flags: u8, icase: bool) -> bool {
    if prefix == pat.len() {
        pat.len() == basename.len() && fspath_eq(pat, basename, icase)
    } else if flags & ENDSWITH != 0 {
        let lit = &pat[1..];
        lit.len() <= basename.len() && fspath_eq(lit, &basename[basename.len() - lit.len()..], icase)
    } else {
        fnmatch(pat, basename, 0, icase)
    }
}

/// git's `match_pathname`; `base` is the list's directory without its
/// trailing slash ("" at the top).
pub(crate) fn match_pathname(path: &[u8], base: &[u8], pat: &[u8], prefix: usize, mode: Mode) -> bool {
    let icase = mode.ignore_case;
    let (mut pat, mut prefix) = (pat, prefix);
    if pat.first() == Some(&b'/') {
        pat = &pat[1..];
        prefix -= 1;
    }
    let baselen = base.len();
    if path.len() < baselen + 1
        || (baselen > 0 && path[baselen] != b'/')
        || !fspath_eq(&path[..baselen], base, icase)
    {
        return false;
    }
    let namelen = if baselen > 0 { path.len() - baselen - 1 } else { path.len() };
    let mut name = &path[path.len() - namelen..];
    if prefix > 0 {
        if prefix > name.len() {
            return false;
        }
        if !fspath_eq(&pat[..prefix], &name[..prefix], icase) {
            return false;
        }
        if pat.len() == prefix && name.len() == prefix {
            return true;
        }
        // git 2.52 keeps the last byte of the prefix, so that wildmatch
        // still sees whether a `**` starts a path component.
        let skip = match mode.dialect {
            Dialect::Current => prefix - 1,
            Dialect::Before2_52 => prefix,
        };
        pat = &pat[skip..];
        name = &name[skip..];
    }
    fnmatch(pat, name, PATHNAME, icase)
}

/// Skip a UTF-8 byte order mark, as `skip_utf8_bom` does.
fn skip_bom(buf: &[u8]) -> &[u8] {
    buf.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(buf)
}

/// `trim_trailing_spaces`: drop trailing ' ' (not tab) unless escaped.
/// Works on a C string, so it stops at the first NUL.
fn trim_trailing_spaces(s: &[u8]) -> &[u8] {
    let s = wildmatch::cut_nul(s);
    let mut last_space: Option<usize> = None;
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b' ' => {
                if last_space.is_none() {
                    last_space = Some(i);
                }
            }
            b'\\' => {
                i += 1;
                if i >= s.len() {
                    return s;
                }
                last_space = None;
            }
            _ => last_space = None,
        }
        i += 1;
    }
    match last_space {
        Some(k) => &s[..k],
        None => s,
    }
}

/// Split an ignore file into patterns (`add_patterns_from_buffer`).
///
/// Every line is numbered from 1, counting comments and blank lines.
/// A UTF-8 BOM is skipped, one `\r` before `\n` is dropped, lines that
/// start with `#` are comments, empty lines are skipped. A line of only
/// spaces becomes an empty pattern, which matches nothing.
pub fn parse_lines(buf: &[u8]) -> Vec<Pattern> {
    let buf = skip_bom(buf);
    let mut out = Vec::new();
    let mut lineno: u32 = 1;
    let mut start = 0;
    // git appends one '\n' to the buffer, so the last line always ends.
    let n = buf.len();
    let mut i = 0;
    while i <= n {
        if i == n || buf[i] == b'\n' {
            if i == n && start == n {
                break;
            }
            if start != i && buf[start] != b'#' {
                let end = if i > 0 && buf[i - 1] == b'\r' { i - 1 } else { i };
                let end = end.max(start);
                let line = trim_trailing_spaces(&buf[start..end]);
                out.push(Pattern::parse(line, lineno));
            }
            lineno += 1;
            start = i + 1;
        }
        i += 1;
    }
    out
}

/// One ignore file's patterns plus the directory they are relative to.
#[derive(Clone, Debug)]
pub struct PatternList {
    /// How `git check-ignore -v` names the file, e.g. `sub/.gitignore`.
    pub source: String,
    /// "" for the top, otherwise the directory with a trailing slash.
    pub base: Vec<u8>,
    pub patterns: Vec<Pattern>,
}

impl PatternList {
    pub fn parse(source: &str, base: &[u8], contents: &[u8]) -> PatternList {
        let mut b = base.to_vec();
        if !b.is_empty() && b.last() != Some(&b'/') {
            b.push(b'/');
        }
        PatternList { source: source.into(), base: b, patterns: parse_lines(contents) }
    }

    /// Index of the last pattern that matches (`last_matching_pattern_from_list`).
    pub fn last_match(&self, path: &[u8], basename_at: usize, is_dir: bool, mode: Mode) -> Option<usize> {
        (0..self.patterns.len())
            .rev()
            .find(|&i| self.patterns[i].matches(path, basename_at, is_dir, &self.base, mode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let ps = parse_lines(b"\xEF\xBB\xBF# c\n\na\\ \r\n!b/  \n\\#x\n   \n/c/**\n");
        let shown: Vec<_> = ps.iter().map(|p| (p.line, p.display())).collect();
        assert_eq!(
            shown,
            [
                (3, b"a\\ ".to_vec()),
                (4, b"!b/".to_vec()),
                (5, b"\\#x".to_vec()),
                (6, b"".to_vec()),
                (7, b"/c/**".to_vec()),
            ]
        );
        assert_eq!(ps[1].flags, NEGATIVE | MUSTBEDIR | NODIR);
        assert_eq!(ps[4].flags, 0);
    }

    #[test]
    fn trailing() {
        assert_eq!(trim_trailing_spaces(b"a  "), b"a");
        assert_eq!(trim_trailing_spaces(b"a\\  "), b"a\\ ");
        assert_eq!(trim_trailing_spaces(b"a\\"), b"a\\");
        assert_eq!(trim_trailing_spaces(b"a\t "), b"a\t");
        assert_eq!(trim_trailing_spaces(b"   "), b"");
    }
}
