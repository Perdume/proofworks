//! github.com/joho/godotenv v1.5.1: `godotenv.Read(path)` (the map `godotenv.Load()` applies).
//!
//! `\r\n` becomes `\n`; then statements are cut from the byte stream one after another. A
//! statement that ends right after a closing quote leaves the rest of its line to be read as
//! the next statement. Keys are checked byte by byte (`unicode.IsLetter(rune(byte))`, so a
//! UTF-8 key is accepted or rejected depending on which bytes it happens to contain). `$NAME`,
//! `${NAME}` (NAME = `[A-Z0-9_]+`) expand in unquoted and double-quoted values, from values
//! defined earlier in the same file only. Any malformed statement fails the whole file.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::Loaded;
use super::tables::{go_is_space, go_letter_or_number};

/// godotenv's `isSpace`: a space but not a line break (as a rune).
fn is_space(r: char) -> bool {
    matches!(r, '\t' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{85}' | '\u{a0}')
}

struct Bad;

/// Decode the rune at `s[i..]` the way Go's `utf8.DecodeRune` does for valid input.
fn rune_at(s: &[u8], i: usize) -> (char, usize) {
    // only the bytes of the first rune are looked at (validating the rest is quadratic)
    let w = match s[i] {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    let st = s.get(i..i + w).and_then(|b| core::str::from_utf8(b).ok());
    match st.and_then(|t| t.chars().next()) {
        Some(c) => (c, c.len_utf8()),
        None => {
            // not valid at this offset: take the longest valid prefix
            let max = (s.len() - i).min(4);
            for w in (1..=max).rev() {
                if let Ok(t) = core::str::from_utf8(&s[i..i + w]) {
                    if let Some(c) = t.chars().next() {
                        return (c, c.len_utf8());
                    }
                }
            }
            ('\u{fffd}', 1)
        }
    }
}

fn index_func(s: &[u8], f: impl Fn(char) -> bool) -> Option<usize> {
    let mut i = 0;
    while i < s.len() {
        let (c, w) = rune_at(s, i);
        if f(c) {
            return Some(i);
        }
        i += w;
    }
    None
}

fn trim_left(s: &[u8], f: impl Fn(char) -> bool) -> &[u8] {
    match index_func(s, |c| !f(c)) {
        Some(i) => &s[i..],
        None => &[],
    }
}

fn trim_right_str(s: &str, f: impl Fn(char) -> bool) -> &str {
    s.trim_end_matches(f)
}

/// godotenv's `getStatementStart`. Go recurses once per comment line; this loops, so a file
/// of millions of comment lines cannot exhaust the stack.
fn get_statement_start(mut src: &[u8]) -> Option<&[u8]> {
    loop {
        let pos = index_func(src, |r| !go_is_space(r))?;
        let rest = &src[pos..];
        if rest[0] != b'#' {
            return Some(rest);
        }
        let nl = rest.iter().position(|&b| b == b'\n')?;
        src = &rest[nl..];
    }
}

fn latin1_letter_or_number(b: u8) -> bool {
    go_letter_or_number(b as char)
}

fn locate_key_name(src: &[u8]) -> Result<(String, &[u8]), Bad> {
    let mut src = trim_left(src, is_space);
    if src.starts_with(b"export") {
        let trimmed = &src[6..];
        if index_func(trimmed, is_space) == Some(0) {
            src = trim_left(trimmed, is_space);
        }
    }
    let mut key: &[u8] = &[];
    let mut offset = 0;
    for (i, &b) in src.iter().enumerate() {
        if is_space(b as char) {
            continue;
        }
        match b {
            b'=' | b':' => {
                key = &src[..i];
                offset = i + 1;
                break;
            }
            b'_' => {}
            _ => {
                if latin1_letter_or_number(b) || b == b'.' {
                    continue;
                }
                return Err(Bad);
            }
        }
    }
    if src.is_empty() {
        return Err(Bad);
    }
    let key = String::from_utf8_lossy(key).into_owned();
    let key = String::from(trim_right_str(&key, go_is_space));
    let cutset = trim_left(&src[offset..], is_space);
    Ok((key, cutset))
}

/// `(\\)?(\$)(\()?\{?([A-Z0-9_]+)?\}?`, replaced through ReplaceAllStringFunc.
fn expand_variables(v: &str, m: &BTreeMap<String, String>) -> String {
    let s = v.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let (esc, dollar) = if s[i] == b'\\' && s.get(i + 1) == Some(&b'$') {
            (true, i + 1)
        } else if s[i] == b'$' {
            (false, i)
        } else {
            out.push(s[i]);
            i += 1;
            continue;
        };
        let mut j = dollar + 1;
        if s.get(j) == Some(&b'(') {
            j += 1;
        }
        if s.get(j) == Some(&b'{') {
            j += 1;
        }
        let name_start = j;
        while j < s.len() && (s[j].is_ascii_uppercase() || s[j].is_ascii_digit() || s[j] == b'_') {
            j += 1;
        }
        let name = &v[name_start..j];
        if s.get(j) == Some(&b'}') {
            j += 1;
        }
        if esc {
            out.extend_from_slice(&s[i + 1..j]);
        } else if !name.is_empty() {
            if let Some(val) = m.get(name) {
                out.extend_from_slice(val.as_bytes());
            }
        } else {
            out.extend_from_slice(&s[i..j]);
        }
        i = j;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `\\.` -> `\n`/`\r` for n/r, unchanged otherwise; then `\\([^$])` -> `$1`.
fn expand_escapes(v: &str) -> String {
    let s: Vec<char> = v.chars().collect();
    let mut a: Vec<char> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == '\\' && i + 1 < s.len() && s[i + 1] != '\n' {
            match s[i + 1] {
                'n' => a.push('\n'),
                'r' => a.push('\r'),
                c => {
                    a.push('\\');
                    a.push(c);
                }
            }
            i += 2;
        } else {
            a.push(s[i]);
            i += 1;
        }
    }
    let mut out = String::with_capacity(a.len());
    let mut i = 0;
    while i < a.len() {
        if a[i] == '\\' && i + 1 < a.len() && a[i + 1] != '$' {
            out.push(a[i + 1]);
            i += 2;
        } else {
            out.push(a[i]);
            i += 1;
        }
    }
    out
}

fn extract_var_value<'a>(src: &'a [u8], vars: &BTreeMap<String, String>) -> Result<(String, &'a [u8]), Bad> {
    let quote = match src.first() {
        Some(&q @ (b'"' | b'\'')) => q,
        _ => {
            let end_of_line = src.iter().position(|&b| b == b'\n' || b == b'\r');
            let end_of_line = match end_of_line {
                Some(e) => e,
                None => {
                    if src.is_empty() {
                        return Ok((String::new(), &[]));
                    }
                    src.len()
                }
            };
            let line: Vec<char> = String::from_utf8_lossy(&src[..end_of_line]).chars().collect();
            let mut end_of_var = line.len();
            if end_of_var == 0 {
                return Ok((String::new(), &src[end_of_line..]));
            }
            for i in (0..end_of_var).rev() {
                if line[i] == '#' && i > 0 && is_space(line[i - 1]) {
                    end_of_var = i;
                    break;
                }
            }
            let v: String = line[..end_of_var].iter().collect();
            let trimmed = v.trim_matches(is_space);
            return Ok((expand_variables(trimmed, vars), &src[end_of_line..]));
        }
    };
    for i in 1..src.len() {
        if src[i] != quote || src[i - 1] == b'\\' {
            continue;
        }
        let mut body = &src[..i];
        while body.last() == Some(&quote) {
            body = &body[..body.len() - 1];
        }
        while body.first() == Some(&quote) {
            body = &body[1..];
        }
        let mut value = String::from_utf8_lossy(body).into_owned();
        if quote == b'"' {
            value = expand_variables(&expand_escapes(&value), vars);
        }
        return Ok((value, &src[i + 1..]));
    }
    Err(Bad)
}

fn parse(src: &[u8]) -> Result<BTreeMap<String, String>, Bad> {
    let mut out = BTreeMap::new();
    let mut cutset = src;
    while let Some(stmt) = get_statement_start(cutset) {
        let (key, left) = locate_key_name(stmt)?;
        let (value, left) = extract_var_value(left, &out)?;
        out.insert(key, value);
        cutset = left;
    }
    Ok(out)
}

pub(super) fn load(text: &str) -> Loaded {
    let mut src: Vec<u8> = Vec::with_capacity(text.len());
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            src.push(b'\n');
            i += 2;
        } else {
            src.push(b[i]);
            i += 1;
        }
    }
    match parse(&src) {
        Ok(vars) => Loaded { vars, error: None },
        Err(Bad) => Loaded { vars: BTreeMap::new(), error: Some("parse error") },
    }
}
