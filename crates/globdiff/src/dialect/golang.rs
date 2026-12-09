//! Go's `path.Match` and `path/filepath.Match`, ported from the standard
//! library of Go 1.27.5 (the behaviour has not changed since Go 1.16, which
//! made `path.Match` check the rest of the pattern):
//!
//! - `*` and `?` never match `/`; there is no `**` (it is `*` twice).
//! - A class is `[...]` or `[^...]` (no `!` negation), `\` escapes, and a
//!   class must hold at least one character or range: `[]` and `[^]` are
//!   errors.
//! - `ErrBadPattern` is the answer for a malformed pattern. Both finish
//!   checking the chunk (the text up to the next `*`) that failed to match;
//!   `path.Match` also checks the chunks after it, `filepath.Match` does
//!   not, so it answers "no" where `path.Match` answers the error (`a*[`
//!   against `b`).
//!
//! On Windows `filepath.Match` treats `\` as the separator instead of an
//! escape; this is the Unix `filepath.Match`.

use crate::{Options, PatternError};

fn bad() -> PatternError {
    PatternError::Rejected("go: syntax error in pattern (ErrBadPattern)".into())
}

/// `utf8.DecodeRuneInString`: the rune at the start of `s`, or
/// `(RuneError, 1)` where `s` does not start with a whole UTF-8 sequence
/// (the matcher steps through the name byte by byte, so it can land inside
/// one).
fn rune(s: &[u8]) -> (char, usize) {
    let n = match s[0] {
        0x00..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return ('\u{FFFD}', 1),
    };
    match s.get(..n).and_then(|t| core::str::from_utf8(t).ok()).and_then(|t| t.chars().next()) {
        Some(c) => (c, n),
        None => ('\u{FFFD}', 1),
    }
}

fn scan_chunk(mut pattern: &[u8]) -> (bool, &[u8], &[u8]) {
    let mut star = false;
    while let [b'*', rest @ ..] = pattern {
        pattern = rest;
        star = true;
    }
    let mut inrange = false;
    let mut i = 0;
    while i < pattern.len() {
        match pattern[i] {
            b'\\' => {
                if i + 1 < pattern.len() {
                    i += 1;
                }
            }
            b'[' => inrange = true,
            b']' => inrange = false,
            b'*' if !inrange => break,
            _ => {}
        }
        i += 1;
    }
    (star, &pattern[..i], &pattern[i..])
}

/// `getEsc`: one possibly escaped character of a class.
fn get_esc(chunk: &[u8]) -> Result<(char, &[u8]), PatternError> {
    if chunk.is_empty() || chunk[0] == b'-' || chunk[0] == b']' {
        return Err(bad());
    }
    let chunk = if chunk[0] == b'\\' {
        if chunk.len() == 1 {
            return Err(bad());
        }
        &chunk[1..]
    } else {
        chunk
    };
    let (r, n) = rune(chunk);
    let rest = &chunk[n..];
    if rest.is_empty() {
        return Err(bad());
    }
    Ok((r, rest))
}

/// `matchChunk`: `Ok(Some(rest))` on a match, `Ok(None)` on a mismatch.
fn match_chunk<'s>(mut chunk: &[u8], mut s: &'s [u8]) -> Result<Option<&'s [u8]>, PatternError> {
    let mut failed = false;
    while !chunk.is_empty() {
        if !failed && s.is_empty() {
            failed = true;
        }
        match chunk[0] {
            b'[' => {
                let mut r = '\0';
                if !failed {
                    let (c, n) = rune(s);
                    r = c;
                    s = &s[n..];
                }
                chunk = &chunk[1..];
                let mut negated = false;
                if chunk.first() == Some(&b'^') {
                    negated = true;
                    chunk = &chunk[1..];
                }
                let mut matched = false;
                let mut nrange = 0;
                loop {
                    if chunk.first() == Some(&b']') && nrange > 0 {
                        chunk = &chunk[1..];
                        break;
                    }
                    let (lo, rest) = get_esc(chunk)?;
                    chunk = rest;
                    let mut hi = lo;
                    if chunk[0] == b'-' {
                        let (h, rest) = get_esc(&chunk[1..])?;
                        hi = h;
                        chunk = rest;
                    }
                    if lo <= r && r <= hi {
                        matched = true;
                    }
                    nrange += 1;
                }
                if matched == negated {
                    failed = true;
                }
            }
            b'?' => {
                if !failed {
                    if s[0] == b'/' {
                        failed = true;
                    }
                    let (_, n) = rune(s);
                    s = &s[n..];
                }
                chunk = &chunk[1..];
            }
            c => {
                let c = if c == b'\\' {
                    chunk = &chunk[1..];
                    if chunk.is_empty() {
                        return Err(bad());
                    }
                    chunk[0]
                } else {
                    c
                };
                if !failed {
                    if c != s[0] {
                        failed = true;
                    }
                    s = &s[1..];
                }
                chunk = &chunk[1..];
            }
        }
    }
    if failed { Ok(None) } else { Ok(Some(s)) }
}

fn go_match(pattern: &str, name: &str, check_rest: bool) -> Result<bool, PatternError> {
    let mut pattern = pattern.as_bytes();
    let mut name = name.as_bytes();
    'pattern: while !pattern.is_empty() {
        let (star, chunk, rest) = scan_chunk(pattern);
        pattern = rest;
        if star && chunk.is_empty() {
            // Trailing * matches rest of string unless it has a /.
            return Ok(!name.contains(&b'/'));
        }
        let r = match_chunk(chunk, name);
        if let Ok(Some(t)) = r {
            if t.is_empty() || !pattern.is_empty() {
                name = t;
                continue;
            }
        }
        r?;
        if star {
            let mut i = 0;
            while i < name.len() && name[i] != b'/' {
                match match_chunk(chunk, &name[i + 1..])? {
                    Some(t) => {
                        if pattern.is_empty() && !t.is_empty() {
                            i += 1;
                            continue;
                        }
                        name = t;
                        continue 'pattern;
                    }
                    None => {}
                }
                i += 1;
            }
        }
        if check_rest {
            // path.Match: before returning false, check that the remainder
            // of the pattern is syntactically valid.
            while !pattern.is_empty() {
                let (_, chunk, rest) = scan_chunk(pattern);
                pattern = rest;
                match_chunk(chunk, b"")?;
            }
        }
        return Ok(false);
    }
    Ok(name.is_empty())
}

/// `path.Match(pattern, name)`.
pub fn path_match(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    go_match(pattern, path, true)
}

/// `filepath.Match(pattern, name)` on Unix.
pub fn filepath_match(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    go_match(pattern, path, false)
}
