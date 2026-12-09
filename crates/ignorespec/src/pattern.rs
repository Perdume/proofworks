//! Reading an ignore file into patterns, as git's `dir.c` does
//! (`add_patterns_from_buffer`, `trim_trailing_spaces`, `parse_path_pattern`)
//! and matching one pattern list (`last_matching_pattern_from_list`,
//! `match_basename`, `match_pathname`).

use crate::wildmatch::{self, CASEFOLD, PATHNAME, ctype::is_glob_special};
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
        Pattern {
            text: p[..len].into(),
            nowildcardlen,
            flags,
            line: lineno,
        }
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
    pub fn matches(
        &self,
        path: &[u8],
        basename_at: usize,
        is_dir: bool,
        base: &[u8],
        mode: Mode,
    ) -> bool {
        if self.flags & MUSTBEDIR != 0 && !is_dir {
            return false;
        }
        if self.flags & NODIR != 0 {
            match_basename(
                &path[basename_at..],
                &self.text,
                self.nowildcardlen,
                self.flags,
                mode.ignore_case,
            )
        } else {
            let baselen = if base.is_empty() { 0 } else { base.len() - 1 };
            match_pathname(path, &base[..baselen], &self.text, self.nowildcardlen, mode)
        }
    }
}

/// `simple_length`: bytes before the first glob-special byte.
pub(crate) fn simple_length(s: &[u8]) -> usize {
    s.iter()
        .position(|&c| is_glob_special(c))
        .unwrap_or(s.len())
}

#[inline]
pub(crate) fn fspath_eq(a: &[u8], b: &[u8], icase: bool) -> bool {
    if icase {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

#[inline]
fn fnmatch(pattern: &[u8], text: &[u8], flags: u32, icase: bool) -> bool {
    wildmatch::wildmatch(pattern, text, if icase { flags | CASEFOLD } else { flags })
}

/// git's `match_basename`.
pub(crate) fn match_basename(
    basename: &[u8],
    pat: &[u8],
    prefix: usize,
    flags: u8,
    icase: bool,
) -> bool {
    if prefix == pat.len() {
        pat.len() == basename.len() && fspath_eq(pat, basename, icase)
    } else if flags & ENDSWITH != 0 {
        let lit = &pat[1..];
        lit.len() <= basename.len()
            && fspath_eq(lit, &basename[basename.len() - lit.len()..], icase)
    } else {
        fnmatch(pat, basename, 0, icase)
    }
}

/// git's `match_pathname`; `base` is the list's directory without its
/// trailing slash ("" at the top).
pub(crate) fn match_pathname(
    path: &[u8],
    base: &[u8],
    pat: &[u8],
    prefix: usize,
    mode: Mode,
) -> bool {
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
    let namelen = if baselen > 0 {
        path.len() - baselen - 1
    } else {
        path.len()
    };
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
                let end = if i > 0 && buf[i - 1] == b'\r' {
                    i - 1
                } else {
                    i
                };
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
    patterns: Vec<Pattern>,
    lookup: Lookup,
}

/// Exact shortcut for `last_match`. Most lines of real ignore files are a
/// literal base name (`Makefile`), `*` plus a literal suffix (`*.o`), or a
/// literal path (`/vmlinux`): such a pattern can only match a path whose
/// base name, base-name suffix or whole relative name is that literal, so
/// those patterns are found by hash or by the last byte (case-folded, then
/// checked with `Pattern::matches`). The other patterns are tried one by one
/// from the last line, only above the best line found so far, and only if
/// the base name has the bytes the pattern needs.
#[derive(Clone, Debug, Default)]
struct Lookup {
    /// (hash of the folded literal, pattern index), sorted.
    basename: Vec<(u64, u32)>,
    /// (folded last byte of the suffix, pattern index), sorted.
    suffix: Vec<(u8, u32)>,
    pathname: Vec<(u64, u32)>,
    /// Every other pattern, last line first.
    rest: Vec<Rest>,
}

#[derive(Clone, Debug)]
struct Rest {
    index: u32,
    /// Folded byte the base name must start with, 0 if any.
    first: u8,
    /// Folded bytes the base name must contain (empty for path patterns).
    need: Bytes,
}

/// A set of bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Bytes([u64; 4]);

impl Bytes {
    #[inline]
    fn add(&mut self, c: u8) {
        self.0[usize::from(c >> 6)] |= 1 << (c & 63);
    }
    #[inline]
    fn folded(s: &[u8]) -> Bytes {
        let mut b = Bytes::default();
        for &c in s {
            b.add(c.to_ascii_lowercase());
        }
        b
    }
    #[inline]
    fn within(&self, other: &Bytes) -> bool {
        (0..4).all(|i| self.0[i] & !other.0[i] == 0)
    }
}

/// FNV-1a over ASCII-lowercased bytes.
#[inline]
fn fold_hash(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &c in b {
        h = (h ^ u64::from(c.to_ascii_lowercase())).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// What a base-name pattern needs from the text: its first byte, if that is
/// literal, and the literal bytes before the first `[`. Each literal byte of
/// a wildmatch pattern consumes one equal text byte (equal after folding,
/// with or without `CASEFOLD`), so a text without them cannot match.
fn needs(text: &[u8]) -> (u8, Bytes) {
    let mut need = Bytes::default();
    let mut first = 0;
    let mut i = 0;
    while i < text.len() {
        let c = match text[i] {
            b'[' => break,
            b'*' | b'?' => None,
            b'\\' => {
                i += 1;
                text.get(i).copied()
            }
            c => Some(c),
        };
        if let Some(c) = c {
            let c = c.to_ascii_lowercase();
            if i == 0 || (i == 1 && text[0] == b'\\') {
                first = c;
            }
            need.add(c);
        }
        i += 1;
    }
    (first, need)
}

impl Lookup {
    fn build(patterns: &[Pattern]) -> Lookup {
        let mut l = Lookup::default();
        for (i, p) in patterns.iter().enumerate().rev() {
            let literal = p.nowildcardlen == p.text.len();
            let nodir = p.flags & NODIR != 0;
            let i = i as u32;
            if nodir && literal {
                l.basename.push((fold_hash(&p.text), i));
            } else if nodir && p.flags & ENDSWITH != 0 && p.text.len() > 1 {
                l.suffix
                    .push((p.text[p.text.len() - 1].to_ascii_lowercase(), i));
            } else if !nodir && literal {
                let t = p.text.strip_prefix(b"/").unwrap_or(&p.text);
                l.pathname.push((fold_hash(t), i));
            } else if nodir {
                let (first, need) = needs(&p.text);
                l.rest.push(Rest {
                    index: i,
                    first,
                    need,
                });
            } else {
                l.rest.push(Rest {
                    index: i,
                    first: 0,
                    need: Bytes::default(),
                });
            }
        }
        l.basename.sort_unstable();
        l.suffix.sort_unstable();
        l.pathname.sort_unstable();
        l
    }
}

impl PatternList {
    pub(crate) const fn empty() -> PatternList {
        PatternList {
            source: String::new(),
            base: Vec::new(),
            patterns: Vec::new(),
            lookup: Lookup {
                basename: Vec::new(),
                suffix: Vec::new(),
                pathname: Vec::new(),
                rest: Vec::new(),
            },
        }
    }

    pub fn parse(source: &str, base: &[u8], contents: &[u8]) -> PatternList {
        PatternList::from_patterns(source, base, parse_lines(contents))
    }

    /// A list of already parsed patterns, in file order.
    pub fn from_patterns(source: &str, base: &[u8], patterns: Vec<Pattern>) -> PatternList {
        let mut b = base.to_vec();
        if !b.is_empty() && b.last() != Some(&b'/') {
            b.push(b'/');
        }
        let lookup = Lookup::build(&patterns);
        PatternList {
            source: source.into(),
            base: b,
            patterns,
            lookup,
        }
    }

    /// The patterns, in file order.
    #[inline]
    pub fn patterns(&self) -> &[Pattern] {
        &self.patterns
    }

    /// Index of the last pattern that matches (`last_matching_pattern_from_list`).
    pub fn last_match(
        &self,
        path: &[u8],
        basename_at: usize,
        is_dir: bool,
        mode: Mode,
    ) -> Option<usize> {
        let l = &self.lookup;
        let mut best: Option<u32> = None;
        let mut check = |i: u32| {
            if best.is_none_or(|b| i > b)
                && self.patterns[i as usize].matches(path, basename_at, is_dir, &self.base, mode)
            {
                best = Some(i);
            }
        };
        let name = &path[basename_at..];
        if !l.basename.is_empty() {
            let h = fold_hash(name);
            let k = l.basename.partition_point(|e| e.0 < h);
            l.basename[k..]
                .iter()
                .take_while(|e| e.0 == h)
                .for_each(|e| check(e.1));
        }
        if let (false, Some(&c)) = (l.suffix.is_empty(), name.last()) {
            let c = c.to_ascii_lowercase();
            let k = l.suffix.partition_point(|e| e.0 < c);
            l.suffix[k..]
                .iter()
                .take_while(|e| e.0 == c)
                .for_each(|e| check(e.1));
        }
        if !l.pathname.is_empty() && path.len() > self.base.len() {
            let h = fold_hash(&path[self.base.len()..]);
            let k = l.pathname.partition_point(|e| e.0 < h);
            l.pathname[k..]
                .iter()
                .take_while(|e| e.0 == h)
                .for_each(|e| check(e.1));
        }
        let mut have: Option<Bytes> = None;
        for r in &l.rest {
            if best.is_some_and(|b| r.index < b) {
                break;
            }
            if r.first != 0 && name.first().map(u8::to_ascii_lowercase) != Some(r.first) {
                continue;
            }
            if r.need != Bytes::default()
                && !r
                    .need
                    .within(have.get_or_insert_with(|| Bytes::folded(name)))
            {
                continue;
            }
            if self.patterns[r.index as usize].matches(path, basename_at, is_dir, &self.base, mode)
            {
                best = Some(r.index);
                break;
            }
        }
        best.map(|i| i as usize)
    }

    /// `last_match` without the lookup: every pattern from the last line.
    pub fn last_match_scan(
        &self,
        path: &[u8],
        basename_at: usize,
        is_dir: bool,
        mode: Mode,
    ) -> Option<usize> {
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

    /// The lookup gives the same line as trying every pattern.
    #[test]
    fn lookup_is_exact() {
        let atoms: [&[u8]; 16] = [
            b"a", b"B", b"ab", b".o", b"*", b"**", b"/", b"?", b"[a-c]", b"\\", b"!", b"x.O",
            b"aB", b"\\*", b" ", b"[!b]",
        ];
        let names: [&[u8]; 8] = [b"a", b"A", b"ab", b"x.o", b"x.O", b"b", b"*", b"aB"];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..3000 {
            let mut text = Vec::new();
            for _ in 0..1 + next(12) {
                for _ in 0..1 + next(3) {
                    text.extend_from_slice(atoms[next(atoms.len())]);
                }
                text.push(b'\n');
            }
            let base: &[u8] = [&b""[..], b"a", b"x.o/B"][next(3)];
            let list = PatternList::parse("t", base, &text);
            for _ in 0..20 {
                let mut path = list.base.clone();
                for k in 0..1 + next(3) {
                    if k > 0 {
                        path.push(b'/');
                    }
                    path.extend_from_slice(names[next(names.len())]);
                }
                let bn = path.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
                for (is_dir, ignore_case) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    let mode = Mode {
                        ignore_case,
                        dialect: Dialect::Current,
                    };
                    assert_eq!(
                        list.last_match(&path, bn, is_dir, mode),
                        list.last_match_scan(&path, bn, is_dir, mode),
                        "{:?} {:?}",
                        String::from_utf8_lossy(&text),
                        String::from_utf8_lossy(&path)
                    );
                }
            }
        }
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
