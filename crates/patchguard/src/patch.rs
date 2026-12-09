//! Unified diff parser (git and traditional `diff -u` formats).
//!
//! The parser follows `git apply` (apply.c in git 2.43): a file starts at a
//! `diff --git` line, or at `--- ` + `+++ ` + `@@ -` for traditional
//! patches; anything else between files (mail headers, commit messages) is
//! skipped. Hunk bodies are read by their line counts, an empty body line is
//! an empty context line, and `\ No newline at end of file` removes the
//! newline of the line before it. A hunk without a single `+` or `-` line is
//! an error, as in git.

use alloc::string::String;
use alloc::vec::Vec;

use crate::lines::split_lines;

/// What a hunk body line does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// ` ` context: must match, is kept.
    Context,
    /// `-`: must match, is removed.
    Delete,
    /// `+`: is inserted.
    Add,
}

/// One `@@ -a,b +c,d @@` hunk.
#[derive(Clone, Debug)]
pub struct Hunk<'a> {
    /// `a`: first old line (1-based), or the line after which to insert when `old_lines == 0`.
    pub old_start: usize,
    /// `b`: number of old lines (context + deleted).
    pub old_lines: usize,
    /// `c`: first new line (1-based).
    pub new_start: usize,
    /// `d`: number of new lines (context + added).
    pub new_lines: usize,
    /// Text after the closing `@@`, without the separating space and newline.
    pub section: &'a [u8],
    /// Body lines. The content includes the line's `\n` unless the patch
    /// marked it with `\ No newline at end of file`.
    pub lines: Vec<(LineKind, &'a [u8])>,
    /// Context lines before the first change (git's `leading`).
    pub leading: usize,
    /// Context lines after the last change (git's `trailing`).
    pub trailing: usize,
    /// 1-based line of the `@@` header in the patch text.
    pub patch_line: usize,
}

impl<'a> Hunk<'a> {
    /// Lines the hunk expects to find (context and deleted), in order.
    pub fn preimage(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.lines.iter().filter(|(k, _)| *k != LineKind::Add).map(|&(_, l)| l)
    }

    /// Lines the hunk leaves behind (context and added), in order.
    pub fn postimage(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.lines.iter().filter(|(k, _)| *k != LineKind::Delete).map(|&(_, l)| l)
    }

    /// The `@@ -a,b +c,d @@` header as text.
    pub fn header(&self) -> String {
        let mut s = String::from("@@ -");
        push_range(&mut s, self.old_start, self.old_lines);
        s.push_str(" +");
        push_range(&mut s, self.new_start, self.new_lines);
        s.push_str(" @@");
        s
    }
}

fn push_range(s: &mut String, start: usize, len: usize) {
    use core::fmt::Write;
    if len == 1 {
        let _ = write!(s, "{start}");
    } else {
        let _ = write!(s, "{start},{len}");
    }
}

/// A file name as it appears in the patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    /// The name after C-style unquoting.
    pub path: Vec<u8>,
    /// Whether `-p` stripping applies (names from `---`/`+++` and
    /// `diff --git` lines); `rename from` style names are never prefixed.
    pub prefixed: bool,
}

impl Name {
    /// The path with `strip` leading components removed, or `None` if it has
    /// too few components.
    pub fn stripped(&self, strip: usize) -> Option<&[u8]> {
        if !self.prefixed {
            return Some(&self.path);
        }
        let mut p: &[u8] = &self.path;
        for _ in 0..strip {
            let i = p.iter().position(|&c| c == b'/')?;
            p = &p[i + 1..];
            while p.first() == Some(&b'/') {
                p = &p[1..];
            }
        }
        Some(p)
    }
}

/// All changes to one file.
#[derive(Clone, Debug, Default)]
pub struct FilePatch<'a> {
    /// Old name; `None` for `/dev/null` (a new file).
    pub old_name: Option<Name>,
    /// New name; `None` for `/dev/null` (a deleted file).
    pub new_name: Option<Name>,
    /// Started with a `diff --git` line.
    pub is_git: bool,
    /// The file is created.
    pub is_new: bool,
    /// The file is deleted.
    pub is_delete: bool,
    /// `rename from`/`rename to`.
    pub is_rename: bool,
    /// `copy from`/`copy to`.
    pub is_copy: bool,
    /// `old mode` or `deleted file mode`.
    pub old_mode: Option<u32>,
    /// `new mode` or `new file mode`.
    pub new_mode: Option<u32>,
    /// A binary patch (`GIT binary patch` or `Binary files ... differ`); not supported for application.
    pub is_binary: bool,
    /// The header text from the first header line up to the first hunk.
    pub header: &'a [u8],
    /// The hunks, in patch order.
    pub hunks: Vec<Hunk<'a>>,
    /// 1-based line of the first header line.
    pub patch_line: usize,
}

/// A parsed patch: one entry per file.
#[derive(Clone, Debug, Default)]
pub struct Patch<'a> {
    /// The files, in patch order.
    pub files: Vec<FilePatch<'a>>,
}

/// A syntax error in the patch text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line in the patch text.
    pub line: usize,
    /// What is wrong.
    pub message: &'static str,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "corrupt patch at line {}: {}", self.line, self.message)
    }
}

fn err<T>(line: usize, message: &'static str) -> Result<T, ParseError> {
    Err(ParseError { line: line + 1, message })
}

fn parse_num(s: &[u8]) -> Option<(usize, usize)> {
    let n = s.iter().take_while(|c| c.is_ascii_digit()).count();
    if n == 0 || n > 18 {
        return None;
    }
    let mut v = 0usize;
    for &c in &s[..n] {
        v = v * 10 + (c - b'0') as usize;
    }
    Some((v, n))
}

fn parse_range(s: &[u8], expect: &[u8]) -> Option<(usize, usize, usize)> {
    let (a, mut used) = parse_num(s)?;
    let mut b = 1;
    if s.get(used) == Some(&b',') {
        let (v, n) = parse_num(&s[used + 1..])?;
        b = v;
        used += n + 1;
    }
    if !s[used..].starts_with(expect) {
        return None;
    }
    Some((a, b, used + expect.len()))
}

/// Parse `@@ -a[,b] +c[,d] @@[ section]`. Returns (a, b, c, d, section).
pub(crate) fn parse_hunk_header(line: &[u8]) -> Option<(usize, usize, usize, usize, &[u8])> {
    if !line.starts_with(b"@@ -") || line.last() != Some(&b'\n') {
        return None;
    }
    let (a, b, used) = parse_range(&line[4..], b" +")?;
    let rest = &line[4 + used..];
    let (c, d, used2) = parse_range(rest, b" @@")?;
    let mut section = &rest[used2..];
    if let Some(s) = section.strip_suffix(b"\n") {
        section = s;
    }
    if let Some(s) = section.strip_suffix(b"\r") {
        section = s;
    }
    if let Some(s) = section.strip_prefix(b" ") {
        section = s;
    }
    Some((a, b, c, d, section))
}

fn trim_eol(l: &[u8]) -> &[u8] {
    let l = l.strip_suffix(b"\n").unwrap_or(l);
    l.strip_suffix(b"\r").unwrap_or(l)
}

/// Unquote a git C-style quoted name (`"a/x\tb"`); returns the name and the
/// bytes consumed, or `None` if `s` does not start with a quote.
fn unquote_c(s: &[u8]) -> Option<(Vec<u8>, usize)> {
    if s.first() != Some(&b'"') {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 1;
    while i < s.len() {
        match s[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' => {
                let c = *s.get(i + 1)?;
                i += 2;
                match c {
                    b'a' => out.push(7),
                    b'b' => out.push(8),
                    b't' => out.push(b'\t'),
                    b'n' => out.push(b'\n'),
                    b'v' => out.push(11),
                    b'f' => out.push(12),
                    b'r' => out.push(b'\r'),
                    b'"' | b'\\' => out.push(c),
                    b'0'..=b'3' => {
                        let d1 = *s.get(i)?;
                        let d2 = *s.get(i + 1)?;
                        if !(b'0'..=b'7').contains(&d1) || !(b'0'..=b'7').contains(&d2) {
                            return None;
                        }
                        out.push(((c - b'0') << 6) | ((d1 - b'0') << 3) | (d2 - b'0'));
                        i += 2;
                    }
                    _ => return None,
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    None
}

/// Name from a `--- ` / `+++ ` line (after the 4-byte prefix). `None` for /dev/null.
fn header_name(rest: &[u8]) -> Option<Name> {
    let rest = trim_eol(rest);
    let path = if let Some((p, _)) = unquote_c(rest) {
        p
    } else {
        // A tab ends the name (a timestamp may follow).
        let end = rest.iter().position(|&c| c == b'\t').unwrap_or(rest.len());
        rest[..end].to_vec()
    };
    if path == b"/dev/null" {
        return None;
    }
    Some(Name { path, prefixed: true })
}

/// Names from `diff --git a/x b/y` (after the 11-byte prefix): used only
/// when the patch has no `---`/`+++` lines (mode changes, pure renames).
fn git_line_names(rest: &[u8]) -> Option<(Name, Name)> {
    let rest = trim_eol(rest);
    if let Some((a, used)) = unquote_c(rest) {
        let tail = rest.get(used..)?.strip_prefix(b" ")?;
        let b = if let Some((b, _)) = unquote_c(tail) { b } else { tail.to_vec() };
        return Some((Name { path: a, prefixed: true }, Name { path: b, prefixed: true }));
    }
    // Unquoted: "a/X b/X" with the same X on both sides.
    let n = rest.len();
    if n % 2 == 1 {
        let half = (n - 1) / 2;
        let (a, b) = (&rest[..half], &rest[half + 1..]);
        if rest[half] == b' ' {
            let sa = a.iter().position(|&c| c == b'/').map(|i| &a[i..]);
            let sb = b.iter().position(|&c| c == b'/').map(|i| &b[i..]);
            if sa.is_some() && sa == sb {
                return Some((Name { path: a.to_vec(), prefixed: true }, Name { path: b.to_vec(), prefixed: true }));
            }
        }
    }
    None
}

fn parse_mode(rest: &[u8]) -> Option<u32> {
    let rest = trim_eol(rest);
    if rest.is_empty() || rest.len() > 7 || !rest.iter().all(|c| (b'0'..=b'7').contains(c)) {
        return None;
    }
    Some(rest.iter().fold(0u32, |v, &c| v * 8 + (c - b'0') as u32))
}

/// Parse a patch. Text before, between and after file patches is ignored.
pub fn parse(text: &[u8]) -> Result<Patch<'_>, ParseError> {
    let lines = split_lines(text);
    let n = lines.len();
    // Byte offset of each line, to slice header text.
    let mut offs = Vec::with_capacity(n + 1);
    let mut o = 0;
    for l in &lines {
        offs.push(o);
        o += l.len();
    }
    offs.push(o);

    let mut files = Vec::new();
    let mut i = 0;
    while i < n {
        let l = lines[i];
        if l.starts_with(b"@@ -") && parse_hunk_header(l).is_some() {
            return err(i, "hunk without a file header");
        }
        let start = i;
        let mut fp = FilePatch { patch_line: i + 1, ..FilePatch::default() };
        if l.starts_with(b"diff --git ") {
            fp.is_git = true;
            let line_names = git_line_names(&l[11..]);
            i += 1;
            let mut saw_minus = false;
            while i < n {
                let h = lines[i];
                if h.starts_with(b"diff --git ") || h.starts_with(b"@@ -") {
                    break;
                }
                if let Some(r) = h.strip_prefix(b"old mode ") {
                    fp.old_mode = Some(parse_mode(r).ok_or(ParseError { line: i + 1, message: "bad mode" })?);
                } else if let Some(r) = h.strip_prefix(b"new mode ") {
                    fp.new_mode = Some(parse_mode(r).ok_or(ParseError { line: i + 1, message: "bad mode" })?);
                } else if let Some(r) = h.strip_prefix(b"deleted file mode ") {
                    fp.is_delete = true;
                    fp.old_mode = Some(parse_mode(r).ok_or(ParseError { line: i + 1, message: "bad mode" })?);
                } else if let Some(r) = h.strip_prefix(b"new file mode ") {
                    fp.is_new = true;
                    fp.new_mode = Some(parse_mode(r).ok_or(ParseError { line: i + 1, message: "bad mode" })?);
                } else if let Some(r) = h.strip_prefix(b"rename from ").or_else(|| h.strip_prefix(b"copy from ")) {
                    if h.starts_with(b"rename") {
                        fp.is_rename = true;
                    } else {
                        fp.is_copy = true;
                    }
                    let r = trim_eol(r);
                    let p = unquote_c(r).map(|x| x.0).unwrap_or_else(|| r.to_vec());
                    fp.old_name = Some(Name { path: p, prefixed: false });
                } else if let Some(r) = h.strip_prefix(b"rename to ").or_else(|| h.strip_prefix(b"copy to ")) {
                    let r = trim_eol(r);
                    let p = unquote_c(r).map(|x| x.0).unwrap_or_else(|| r.to_vec());
                    fp.new_name = Some(Name { path: p, prefixed: false });
                } else if h.starts_with(b"similarity index ") || h.starts_with(b"dissimilarity index ") || h.starts_with(b"index ") {
                } else if let Some(r) = h.strip_prefix(b"--- ") {
                    if !fp.is_rename && !fp.is_copy {
                        fp.old_name = header_name(r);
                    }
                    saw_minus = true;
                } else if let Some(r) = h.strip_prefix(b"+++ ") {
                    if !saw_minus {
                        return err(i, "'+++' without '---'");
                    }
                    if !fp.is_rename && !fp.is_copy {
                        fp.new_name = header_name(r);
                    }
                } else if h.starts_with(b"Binary files ") || h.starts_with(b"GIT binary patch") {
                    fp.is_binary = true;
                    i += 1;
                    while i < n && !lines[i].starts_with(b"diff --git ") {
                        i += 1;
                    }
                    break;
                } else {
                    break;
                }
                i += 1;
            }
            if fp.old_name.is_none() && fp.new_name.is_none() {
                match line_names {
                    Some((a, b)) => {
                        if !fp.is_new {
                            fp.old_name = Some(a);
                        }
                        if !fp.is_delete {
                            fp.new_name = Some(b);
                        }
                    }
                    None => return err(start, "cannot find file names in 'diff --git' line"),
                }
            }
            if fp.is_new {
                fp.old_name = None;
            }
            if fp.is_delete {
                fp.new_name = None;
            }
        } else if l.starts_with(b"--- ") && i + 2 < n && lines[i + 1].starts_with(b"+++ ") && lines[i + 2].starts_with(b"@@ -") {
            fp.old_name = header_name(&l[4..]);
            fp.new_name = header_name(&lines[i + 1][4..]);
            fp.is_new = fp.old_name.is_none();
            fp.is_delete = fp.new_name.is_none();
            if fp.is_new && fp.is_delete {
                return err(i, "both names are /dev/null");
            }
            i += 2;
        } else {
            i += 1;
            continue;
        }
        fp.header = &text[offs[start]..offs[i]];

        // Hunks.
        while i < n && lines[i].starts_with(b"@@ -") {
            let (a, b, c, d, section) = parse_hunk_header(lines[i]).ok_or(ParseError { line: i + 1, message: "bad hunk header" })?;
            let mut h = Hunk { old_start: a, old_lines: b, new_start: c, new_lines: d, section, lines: Vec::new(), leading: 0, trailing: 0, patch_line: i + 1 };
            let (mut ol, mut nl) = (b, d);
            let (mut added, mut deleted) = (0, 0);
            i += 1;
            while ol > 0 || nl > 0 {
                if i >= n {
                    return err(i - 1, "patch ends inside a hunk");
                }
                let bl = lines[i];
                if bl.last() != Some(&b'\n') {
                    return err(i, "hunk line without a newline");
                }
                let (kind, content) = match bl[0] {
                    b'\n' => (LineKind::Context, bl),
                    b' ' => (LineKind::Context, &bl[1..]),
                    b'-' => (LineKind::Delete, &bl[1..]),
                    b'+' => (LineKind::Add, &bl[1..]),
                    b'\\' => {
                        // git: "\ " and at least 12 bytes (any translation of "No newline").
                        if !bl.starts_with(b"\\ ") || bl.len() < 12 || h.lines.is_empty() {
                            return err(i, "bad '\\' line");
                        }
                        strip_last_newline(&mut h);
                        i += 1;
                        continue;
                    }
                    _ => return err(i, "unexpected line inside a hunk"),
                };
                match kind {
                    LineKind::Context => {
                        if ol == 0 || nl == 0 {
                            return err(i, "hunk has more lines than its header says");
                        }
                        ol -= 1;
                        nl -= 1;
                        if added == 0 && deleted == 0 {
                            h.leading += 1;
                        }
                        h.trailing += 1;
                    }
                    LineKind::Delete => {
                        if ol == 0 {
                            return err(i, "hunk has more lines than its header says");
                        }
                        ol -= 1;
                        deleted += 1;
                        h.trailing = 0;
                    }
                    LineKind::Add => {
                        if nl == 0 {
                            return err(i, "hunk has more lines than its header says");
                        }
                        nl -= 1;
                        added += 1;
                        h.trailing = 0;
                    }
                }
                h.lines.push((kind, content));
                i += 1;
            }
            if i < n && lines[i].starts_with(b"\\ ") && lines[i].len() >= 12 {
                strip_last_newline(&mut h);
                i += 1;
            }
            if added == 0 && deleted == 0 {
                return err(h.patch_line - 1, "hunk without changes");
            }
            if fp.is_new && b > 0 {
                return err(h.patch_line - 1, "new file depends on old contents");
            }
            if fp.is_delete && d > 0 {
                return err(h.patch_line - 1, "deleted file still has contents");
            }
            fp.hunks.push(h);
        }
        if fp.hunks.is_empty() && !fp.is_binary && !fp.is_git {
            return err(start, "file header without hunks");
        }
        files.push(fp);
    }
    Ok(Patch { files })
}

fn strip_last_newline(h: &mut Hunk<'_>) {
    if let Some((_, c)) = h.lines.last_mut() {
        if let Some(s) = c.strip_suffix(b"\n") {
            *c = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn traditional() {
        let p = parse(b"junk\n--- a/x\t2020\n+++ b/x\n@@ -1,2 +1,2 @@ fn f\n a\n-b\n+c\n").unwrap();
        assert_eq!(p.files.len(), 1);
        let f = &p.files[0];
        assert_eq!(f.old_name.as_ref().unwrap().path, b"a/x");
        assert_eq!(f.new_name.as_ref().unwrap().stripped(1).unwrap(), b"x");
        let h = &f.hunks[0];
        assert_eq!((h.old_start, h.old_lines, h.new_start, h.new_lines), (1, 2, 1, 2));
        assert_eq!(h.section, b"fn f");
        assert_eq!((h.leading, h.trailing), (1, 0));
        assert_eq!(h.preimage().collect::<Vec<_>>(), vec![&b"a\n"[..], b"b\n"]);
        assert_eq!(h.postimage().collect::<Vec<_>>(), vec![&b"a\n"[..], b"c\n"]);
    }

    #[test]
    fn no_newline_and_empty_context() {
        let p = parse(b"--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n\n-b\n\\ No newline at end of file\n+b\n").unwrap();
        let h = &p.files[0].hunks[0];
        assert_eq!(h.preimage().collect::<Vec<_>>(), vec![&b"a\n"[..], b"\n", b"b"]);
        assert_eq!(h.postimage().collect::<Vec<_>>(), vec![&b"a\n"[..], b"\n", b"b\n"]);
    }

    #[test]
    fn git_headers() {
        let t = b"diff --git a/old b/new\nsimilarity index 90%\nrename from old\nrename to new\nindex 1..2 100644\n--- a/old\n+++ b/new\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/m b/m\nold mode 100644\nnew mode 100755\ndiff --git \"a/t\\tq\" \"b/t\\tq\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/t\\tq\"\n@@ -0,0 +1 @@\n+z\n";
        let p = parse(t).unwrap();
        assert_eq!(p.files.len(), 3);
        assert!(p.files[0].is_rename);
        assert_eq!(p.files[0].old_name.as_ref().unwrap().stripped(1).unwrap(), b"old");
        assert_eq!(p.files[1].old_mode, Some(0o100644));
        assert_eq!(p.files[1].new_mode, Some(0o100755));
        assert_eq!(p.files[1].new_name.as_ref().unwrap().stripped(1).unwrap(), b"m");
        assert!(p.files[2].is_new && p.files[2].old_name.is_none());
        assert_eq!(p.files[2].new_name.as_ref().unwrap().stripped(1).unwrap(), b"t\tq");
    }

    #[test]
    fn errors() {
        assert!(parse(b"@@ -1 +1 @@\n-a\n+b\n").is_err());
        assert!(parse(b"--- a\n+++ b\n@@ -1,2 +1,2 @@\n a\n-b\n").is_err());
        assert!(parse(b"--- a\n+++ b\n@@ -1 +1 @@\n a\n").is_err());
        assert!(parse(b"--- a\n+++ b\n@@ -1 +1 @@\n?a\n").is_err());
    }
}
