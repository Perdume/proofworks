#![no_std]
#![forbid(unsafe_code)]
//! POSIX shell word splitting and shell-safe quoting, zero dependencies.
//!
//! [`split`] is a faithful port of Python's `shlex.split(s)` (POSIX mode,
//! `whitespace_split=True`, comments off) — it turns a command string into the
//! argument list a POSIX shell would, honouring single quotes, double quotes
//! and backslash escapes, and reporting the same errors (unterminated quote,
//! dangling escape). [`quote`] is `shlex.quote` and [`join`] is `shlex.join`,
//! so `split(&join(parts))` round-trips back to `parts`.
//!
//! Correctly reproducing shell word rules without spawning a shell is a safety
//! primitive: it lets a program parse or build command lines without the
//! injection hazards of string interpolation.
//!
//! The crate is `#![no_std]` (uses `alloc`) and `#![forbid(unsafe_code)]`.
//!
//! ```
//! assert_eq!(shlex::split(r#"cp "my file" dst"#).unwrap(), ["cp", "my file", "dst"]);
//! assert_eq!(shlex::quote("a b"), "'a b'");
//! assert_eq!(shlex::quote("safe.txt"), "safe.txt");
//! assert_eq!(shlex::join(["echo", "a b"]), "echo 'a b'");
//! ```

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// Why [`split`] could not tokenize its input. Both cases are exactly where
/// `shlex.split` raises `ValueError`.
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitError {
    /// A single- or double-quoted string was never closed.
    NoClosingQuote,
    /// The input ended on a backslash with nothing to escape.
    NoEscapedChar,
}

// POSIX shlex configuration used by `shlex.split`:
//   whitespace = " \t\r\n", escape = "\", quotes = "'\"", escapedquotes = "\"".
fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Space,
    Word,
    Quote(char),
    Escape,
}

/// Split a command line into words the way `shlex.split(s)` does.
pub fn split(input: &str) -> Result<Vec<String>, SplitError> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0usize;

    let mut results: Vec<String> = Vec::new();
    let mut state = State::Space;
    let mut token = String::new();
    let mut quoted = false;
    // 'a' => return to word after escape; '"' => return to double-quote.
    let mut escapedstate = 'a';

    loop {
        let c = if i < n { Some(chars[i]) } else { None };
        match state {
            State::Space => match c {
                None => break,
                Some(ch) if is_ws(ch) => {
                    if !token.is_empty() || quoted {
                        results.push(core::mem::take(&mut token));
                        quoted = false;
                    }
                }
                Some('\\') => {
                    escapedstate = 'a';
                    state = State::Escape;
                }
                Some(q @ ('\'' | '"')) => state = State::Quote(q),
                Some(ch) => {
                    token.push(ch);
                    state = State::Word;
                }
            },
            State::Word => match c {
                None => {
                    if !token.is_empty() || quoted {
                        results.push(core::mem::take(&mut token));
                    }
                    break;
                }
                Some(ch) if is_ws(ch) => {
                    results.push(core::mem::take(&mut token));
                    quoted = false;
                    state = State::Space;
                }
                Some(q @ ('\'' | '"')) => state = State::Quote(q),
                Some('\\') => {
                    escapedstate = 'a';
                    state = State::Escape;
                }
                Some(ch) => token.push(ch),
            },
            State::Quote(qc) => {
                quoted = true;
                match c {
                    None => return Err(SplitError::NoClosingQuote),
                    Some(ch) if ch == qc => state = State::Word,
                    Some('\\') if qc == '"' => {
                        escapedstate = '"';
                        state = State::Escape;
                    }
                    Some(ch) => token.push(ch),
                }
            }
            State::Escape => match c {
                None => return Err(SplitError::NoEscapedChar),
                Some(ch) => {
                    // Inside double quotes only the quote itself or the escape
                    // may be escaped; otherwise the backslash stays literal.
                    if escapedstate == '"' && ch != '\\' && ch != '"' {
                        token.push('\\');
                    }
                    token.push(ch);
                    state = if escapedstate == '"' {
                        State::Quote('"')
                    } else {
                        State::Word
                    };
                }
            },
        }
        if c.is_none() {
            break;
        }
        i += 1;
    }

    Ok(results)
}

/// Is `c` safe to appear unquoted in a shell word? Matches `shlex.quote`'s
/// safe set: ASCII `\w` (`[A-Za-z0-9_]`) plus `@%+=:,./-`.
fn is_shell_safe(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
}

/// Quote a string so a POSIX shell treats it as a single literal word,
/// matching `shlex.quote`.
pub fn quote(s: &str) -> String {
    if s.is_empty() {
        return String::from("''");
    }
    if s.chars().all(is_shell_safe) {
        return String::from(s);
    }
    // Wrap in single quotes; each embedded ' becomes '"'"'.
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\"'\"'");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Join arguments into a single shell-safe command string, matching
/// `shlex.join` (each part is [`quote`]d, joined with single spaces).
pub fn join<I, S>(parts: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = String::new();
    for (idx, part) in parts.into_iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(&quote(part.as_ref()));
    }
    out
}
