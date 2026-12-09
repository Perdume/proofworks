//! Find the constructs on which git and other readers (or git's own section
//! editor) disagree.
//!
//! Every [`Hazard`] here is a place where the same bytes are known to be
//! read two ways; `FINDINGS.md` has a reproducer for each. A file with no
//! findings reads the same in git 2.44 and 2.45+, survives
//! `git config --rename-section`/`--remove-section`, and avoids the
//! divergences measured for go-git and the npm `ini` package.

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
    DottedSubsection,
    /// Unquoted tab or CR inside a value: git up to 2.44 turns it into a
    /// space, git 2.45 and later keep it.
    WhitespaceDialect,
    /// A carriage return not followed by a line feed. git treats it as
    /// whitespace outside quotes and as data inside; writers before
    /// CVE-2025-48384's fix lost it.
    LoneCarriageReturn,
    /// A value continued with a backslash at the end of the line. git joins
    /// the lines; go-git keeps the line feed.
    LineContinuation,
    /// A `;` or `#` comment after a value. Generic INI readers keep it as
    /// part of the value.
    InlineComment,
    /// A value with double quotes or backslash escapes. Generic INI readers
    /// keep the quotes and backslashes.
    QuotedOrEscaped,
    /// A variable before the first section header. git accepts it as a key
    /// without a section; most other readers drop or reject it.
    NoSection,
    /// A UTF-8 byte order mark at the start. git skips it.
    ByteOrderMark,
    /// A `url` or `pushurl` value with a password (`scheme://user:pass@`).
    /// git's `transfer.credentialsInUrl` guard only sees it when git can
    /// normalize the URL; a raw `%` in the password, or a `..` above the
    /// root, slips through (FINDINGS.md §7).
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
    for (i, &c) in input.iter().enumerate() {
        if c == 0 {
            push(i, Hazard::NulByte);
        }
        if c == b'\r' && input.get(i + 1) != Some(&b'\n') {
            push(i, Hazard::LoneCarriageReturn);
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
            b"[remote \"o\"]\n\turl = https://u:pa%ss@h/r.git\n\turl = https://tok@h/r\n\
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
