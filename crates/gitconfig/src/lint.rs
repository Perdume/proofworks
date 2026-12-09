//! Find the constructs on which git and other readers (or git's own section
//! editor) disagree.
//!
//! Every [`Hazard`] here is a place where the same bytes are known to be
//! read two ways; `FINDINGS.md` has a reproducer for each. A file with no
//! findings reads the same in git 2.44 and 2.45+, survives
//! `git config --rename-section`/`--remove-section`, and avoids the
//! divergences measured for libgit2, gix-config, dulwich, GitPython,
//! go-git and the npm `ini` package (FINDINGS.md §4 and §8: on the 135,844
//! files of the differential corpus, every file one of those libraries
//! reads differently from git gets at least one finding).

use alloc::vec::Vec;

use crate::parse::{
    self, Dialect, EventKind, FLAG_COMMENT, FLAG_CONTINUED, FLAG_ESCAPED, FLAG_QUOTED, is_space,
};
use crate::{Error, parse_with};

/// A construct with more than one reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hazard {
    /// A line the line-based scanner behind `git config --rename-section`,
    /// `--remove-section` and `git branch -m/-c` classifies differently from
    /// git's parser: a continuation line starting with `[` (rewritten as if
    /// it were a header, which changes or deletes values), a header that
    /// does not start its line, or a subsection holding `]` (both missed).
    SectionScanner,
    /// A NUL byte. git cuts names and values at it, and the section
    /// rename/remove scanner drops the rest of the line, newline included.
    NulByte,
    /// Upper-case letters in a section name. The parser ignores case, but
    /// `--rename-section` and `--remove-section` compare case-sensitively.
    HeaderCase,
    /// Deprecated `[section.subsection]` header: git lower-cases the
    /// subsection, the `[section "subsection"]` form keeps its case.
    /// dulwich keeps the case; go-git rejects the file.
    DottedSubsection,
    /// Unquoted tab or CR inside a value: git up to 2.44 turns it into a
    /// space, git 2.45 and later keep it.
    WhitespaceDialect,
    /// A carriage return not followed by a line feed. git treats it as
    /// whitespace outside quotes and as data inside; writers before
    /// CVE-2025-48384's fix lost it; gix-config rejects the file.
    LoneCarriageReturn,
    /// A value continued with a backslash at the end of the line. git joins
    /// the lines; go-git keeps the line feed; libgit2 keeps the next line's
    /// indentation when the value starts there; dulwich collapses blanks.
    LineContinuation,
    /// A continuation onto an empty line, a comment-only line or the end of
    /// the file. git ends the value there. libgit2 skips such lines and
    /// keeps joining, so the following line (another variable, or a section
    /// header with every variable under it) becomes part of the value;
    /// dulwich drops a variable continued onto the end of the file.
    ContinuationGap,
    /// An escaped backslash right before a double quote (`"C:\\dir\\"`),
    /// followed on the same line by a comment or another quote. libgit2
    /// takes the quote for an escaped one when it looks for comments, so a
    /// following `# comment` ends up in the value (or a quoted `;` ends it).
    BackslashQuote,
    /// A variable on the same line as its section header (`[user] name = x`).
    /// GitPython drops it; go-git rejects the file.
    HeaderLineVariable,
    /// A header git accepts in an unusual shape: a tab or several blanks
    /// before the subsection, an empty name or subsection, or a name that
    /// does not start with a letter. dulwich and go-git reject the file.
    UnusualHeader,
    /// A backslash in a quoted subsection. git drops it and keeps the next
    /// byte (`\\x` is `x`); go-git and dulwich reject most such headers,
    /// GitPython keeps the backslashes.
    SubsectionEscape,
    /// A comment after a section header on the same line. GitPython takes
    /// it for part of the section name.
    HeaderComment,
    /// A variable without `=`. git reads it as true; go-git as an empty
    /// string (false).
    Valueless,
    /// A vertical tab or form feed. git treats them as data; libgit2,
    /// dulwich, GitPython and go-git as blanks.
    ControlWhitespace,
    /// Bytes that are not UTF-8. GitPython fails to read the file.
    NotUtf8,
    /// A `;` or `#` comment after a value. Generic INI readers keep it as
    /// part of the value.
    InlineComment,
    /// A value with double quotes or backslash escapes. Generic INI readers
    /// keep the quotes and backslashes; so does GitPython unless the quotes
    /// enclose the whole value.
    QuotedOrEscaped,
    /// A variable before the first section header. git accepts it as a key
    /// without a section; most other readers drop or reject it.
    NoSection,
    /// A UTF-8 byte order mark at the start. git skips it; go-git rejects
    /// the file.
    ByteOrderMark,
    /// A `url` or `pushurl` value with a password (`scheme://user:pass@`),
    /// whether or not the rest of the URL is well formed.
    PlaintextPassword,
    /// An `http.<url>.*` variable whose URL git's normalizer rejects (no
    /// `scheme://`, a bad port or `%` escape, `..` above the root): git never
    /// applies it, without a warning.
    IgnoredUrlSection,
}

/// One finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Finding {
    /// 1-based line number.
    pub line: usize,
    /// What was found.
    pub hazard: Hazard,
}

fn line_of(starts: &[usize], offset: usize) -> usize {
    match starts.binary_search(&offset) {
        Ok(i) => i + 1,
        Err(i) => i,
    }
}

/// Check a file. Fails like [`crate::parse`] if git would reject it.
///
/// ```
/// use gitconfig::lint::{lint, Hazard};
/// let f = lint(b"[a]\n\tx = one\\\n[b]\n").unwrap();
/// assert!(f.iter().any(|f| f.hazard == Hazard::SectionScanner && f.line == 3));
/// ```
pub fn lint(input: &[u8]) -> Result<Vec<Finding>, Error> {
    let new = parse_with(input, Dialect::Git245)?;
    let old = parse_with(input, Dialect::Git244)?;
    let (doc, _) = parse::parse_doc(input, Dialect::Git245);

    let mut starts = Vec::new();
    starts.push(0usize);
    for (i, &c) in input.iter().enumerate() {
        if c == b'\n' && i + 1 < input.len() {
            starts.push(i + 1);
        }
    }
    let mut out = Vec::new();
    let mut push = |offset: usize, hazard: Hazard| {
        out.push(Finding {
            line: line_of(&starts, offset),
            hazard,
        })
    };

    if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
        push(0, Hazard::ByteOrderMark);
    }
    if let Err(e) = core::str::from_utf8(input) {
        push(e.valid_up_to(), Hazard::NotUtf8);
    }
    for (i, &c) in input.iter().enumerate() {
        if c == 0 {
            push(i, Hazard::NulByte);
        }
        if c == b'\r' && input.get(i + 1) != Some(&b'\n') {
            push(i, Hazard::LoneCarriageReturn);
        }
        if c == 0x0b || c == 0x0c {
            push(i, Hazard::ControlWhitespace);
        }
    }

    // Headers as the parser sees them.
    let mut headers = Vec::new();
    for ev in doc.events.iter().filter(|e| e.kind == EventKind::Section) {
        headers.push(ev.begin);
        let name_end = input[ev.begin + 1..ev.end]
            .iter()
            .position(|&c| c == b']' || is_space(c))
            .map_or(ev.end, |p| ev.begin + 1 + p);
        let name = &input[ev.begin + 1..name_end];
        if name.iter().any(u8::is_ascii_uppercase) {
            push(ev.begin, Hazard::HeaderCase);
        }
        if ev.plain_header && name.contains(&b'.') {
            push(ev.begin, Hazard::DottedSubsection);
        }
        // git's section scanner stops at the first `]`, so it never matches
        // a subsection that contains one (`[http "https://[::1]/"]`).
        let close = input[ev.begin..ev.end]
            .iter()
            .rposition(|&c| c == b']')
            .map_or(ev.end, |p| ev.begin + p);
        if input[ev.begin..close].contains(&b']') {
            push(ev.begin, Hazard::SectionScanner);
        }
        if unusual_header(&input[ev.begin..ev.end]) {
            push(ev.begin, Hazard::UnusualHeader);
        }
        if !ev.plain_header && input[ev.begin..ev.end].contains(&b'\\') {
            push(ev.begin, Hazard::SubsectionEscape);
        }
        let after = input[ev.end.min(input.len())..]
            .iter()
            .find(|&&c| !matches!(c, b' ' | b'\t'));
        if matches!(after, Some(b'#' | b';')) {
            push(ev.begin, Hazard::HeaderComment);
        }
    }
    // Headers as git's section rename/remove scanner sees them.
    let mut pos = 0;
    while pos < input.len() {
        let end = input[pos..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(input.len(), |p| pos + p + 1);
        let line = parse::cstr(&input[pos..end]);
        let mut i = 0;
        while i < line.len() && is_space(line[i]) {
            i += 1;
        }
        if line.get(i) == Some(&b'[') && headers.binary_search(&(pos + i)).is_err() {
            push(pos + i, Hazard::SectionScanner);
        }
        pos = end;
    }
    for &h in &headers {
        let ls = starts[line_of(&starts, h) - 1];
        if !input[ls..h].iter().all(|&c| is_space(c)) {
            push(h, Hazard::SectionScanner);
        }
    }

    for (i, raw) in doc.entries.iter().enumerate() {
        let e = &new.entries()[i];
        let at = e.span().start;
        if raw.flags & FLAG_CONTINUED != 0 {
            push(at, Hazard::LineContinuation);
            if continuation_gap(input, e.span()) {
                push(at, Hazard::ContinuationGap);
            }
        }
        if backslash_quote(input, e.span()) {
            push(at, Hazard::BackslashQuote);
        }
        let ls = starts[line_of(&starts, at) - 1];
        if !input[ls..at].iter().all(|&c| is_space(c)) {
            push(at, Hazard::HeaderLineVariable);
        }
        if e.value().is_none() {
            push(at, Hazard::Valueless);
        }
        if raw.flags & FLAG_COMMENT != 0 {
            push(at, Hazard::InlineComment);
        }
        if raw.flags & (FLAG_QUOTED | FLAG_ESCAPED) != 0 {
            push(at, Hazard::QuotedOrEscaped);
        }
        if e.value() != old.entries()[i].value() {
            push(at, Hazard::WhitespaceDialect);
        }
        if !e.key().contains(&b'.') {
            push(at, Hazard::NoSection);
        }
        if matches!(e.name(), b"url" | b"pushurl") && e.value().is_some_and(has_password) {
            push(at, Hazard::PlaintextPassword);
        }
        if let (b"http", Some(sub)) = (e.section(), e.subsection()) {
            if crate::urlmatch::Url::parse_pattern(sub).is_err() {
                push(at, Hazard::IgnoredUrlSection);
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// A header other than `[name]`, `[name.sub]` or `[name "sub"]` with one
/// space, a non-empty subsection and a name starting with a letter.
fn unusual_header(h: &[u8]) -> bool {
    let inner = &h[1..h.len().saturating_sub(1).max(1)];
    let name_end = inner
        .iter()
        .position(|&c| c == b'"' || is_space(c))
        .unwrap_or(inner.len());
    let name = &inner[..name_end];
    if !name.first().is_some_and(u8::is_ascii_alphabetic) {
        return true;
    }
    if name_end == inner.len() {
        return false;
    }
    let rest = &inner[name_end..];
    !rest.starts_with(b" \"") || rest.starts_with(b" \"\"")
}

/// A continuation (an odd run of backslashes before the line end) followed
/// by a line that is empty, holds only a comment, or is the end of input.
fn continuation_gap(input: &[u8], span: core::ops::Range<usize>) -> bool {
    let end = span.end.min(input.len());
    for p in span.start..end {
        if input[p] != b'\n' {
            continue;
        }
        let mut q = p;
        if q > span.start && input[q - 1] == b'\r' {
            q -= 1;
        }
        let run = input[span.start..q]
            .iter()
            .rev()
            .take_while(|&&c| c == b'\\')
            .count();
        if run % 2 == 0 {
            continue;
        }
        let mut j = p + 1;
        while j < input.len() && matches!(input[j], b' ' | b'\t') {
            j += 1;
        }
        if j == input.len() || matches!(input[j], b'\n' | b'\r' | b'#' | b';') {
            return true;
        }
    }
    false
}

/// An even run of two or more backslashes right before a double quote,
/// with a `;`, `#` or `"` after it on the same line: libgit2 takes the
/// quote for an escaped one when it looks for the comment.
fn backslash_quote(input: &[u8], span: core::ops::Range<usize>) -> bool {
    let mut run = 0;
    for i in span.start..span.end.min(input.len()) {
        let c = input[i];
        if c == b'"' && run >= 2 && run % 2 == 0 {
            let rest = &input[i + 1..];
            let eol = rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
            if rest[..eol].iter().any(|c| b";#\"".contains(c)) {
                return true;
            }
        }
        run = if c == b'\\' { run + 1 } else { 0 };
    }
    false
}

/// `scheme://user:password@...`: a `:` in the user information, which ends
/// at the first `@` before the first `/`, `?` or `#`.
fn has_password(url: &[u8]) -> bool {
    let Some(i) = url.windows(3).position(|w| w == b"://") else {
        return false;
    };
    if i == 0
        || !url[..i]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
    {
        return false;
    }
    let rest = &url[i + 3..];
    let end = rest
        .iter()
        .position(|c| b"/?#".contains(c))
        .unwrap_or(rest.len());
    match rest[..end].iter().position(|&c| c == b'@') {
        Some(at) => rest[..at].contains(&b':'),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let f = lint(
            b"[remote \"o\"]\n\turl = https://u:pass@h/r.git\n\turl = https://tok@h/r\n\
              [http \"example.com\"]\n\tsslVerify = false\n[http \"https://ok.example\"]\n\tproxy = x\n",
        )
        .unwrap();
        let got: Vec<(usize, Hazard)> = f.iter().map(|f| (f.line, f.hazard)).collect();
        assert!(got.contains(&(2, Hazard::PlaintextPassword)));
        assert!(!got.contains(&(3, Hazard::PlaintextPassword)));
        assert!(got.contains(&(5, Hazard::IgnoredUrlSection)));
        assert!(
            !got.iter()
                .any(|&(l, h)| l == 7 && h == Hazard::IgnoredUrlSection)
        );
    }
}
