//! SQL text to tokens, for the three dialects.

use crate::Dialect;

/// Where and why a text could not be read or checked.
#[derive(Clone, Debug, PartialEq)]
pub struct SqlError {
    /// Byte offset in the SQL text.
    pub at: usize,
    /// What is wrong.
    pub msg: String,
    /// `true`: the SQL may be fine, this checker just does not cover it.
    pub unsupported: bool,
}

impl SqlError {
    /// The SQL is wrong for its dialect.
    pub fn new(at: usize, msg: impl Into<String>) -> Self {
        SqlError { at, msg: msg.into(), unsupported: false }
    }
    /// The checker does not cover this.
    pub fn no(at: usize, msg: impl Into<String>) -> Self {
        SqlError { at, msg: msg.into(), unsupported: true }
    }
}

/// A token.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// A word as written, and whether it was quoted.
    Word(String, bool),
    /// A number.
    Num(String),
    /// A string literal's value.
    Str(String),
    /// A bind parameter: `:x`, `?`, `$1`, `#{x}`, `${x}`.
    Param(String),
    /// An operator or a punctuation mark.
    Op(&'static str),
    /// The end.
    End,
}

/// A token and where it stands.
#[derive(Clone, Debug)]
pub struct Token {
    /// The token.
    pub tok: Tok,
    /// First byte.
    pub at: usize,
    /// One past the last byte.
    pub end: usize,
}

const OPS: [&str; 34] = [
    "->>", "<=>", "||", "::", "<=", ">=", "<>", "!=", "^=", ":=", "->", "=>", "!~", "~*", "(", ")", ",", ";", ".", "+", "-", "*", "/", "%", "=", "<", ">",
    "[", "]", "^", "~", "!", "&", "|",
];

/// Split `sql` into tokens. Comments and hints are dropped.
pub fn lex(sql: &str, d: Dialect) -> Result<Vec<Token>, SqlError> {
    let b = sql.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let (mut i, mut marks) = (0, 0);
    let word_byte = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c == b'#' && d == Dialect::Oracle || c >= 0x80;
    while i < b.len() {
        let at = i;
        let c = b[i];
        let push = |out: &mut Vec<Token>, tok: Tok, end: usize| out.push(Token { tok, at, end });
        // Full-width blanks and the byte-order mark come from pasted text.
        if c >= 0x80 {
            let ch = sql[i..].chars().next().unwrap_or(' ');
            if ch.is_whitespace() || ch == '\u{feff}' {
                i += ch.len_utf8();
                continue;
            }
        }
        match c {
            b' ' | b'\t' | b'\r' | b'\n' | 0x0c => i += 1,
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'#' if d == Dialect::Mysql && b.get(i + 1) != Some(&b'{') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 1;
                i += 2;
                while depth > 0 {
                    if i + 1 >= b.len() {
                        return Err(SqlError::new(at, "주석 /* 이 닫히지 않음"));
                    }
                    if b[i] == b'*' && b[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else if d == Dialect::Postgres && b[i] == b'/' && b[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            b'#' | b'$' if b.get(i + 1) == Some(&b'{') => {
                let Some(e) = sql[i..].find('}') else { return Err(SqlError::new(at, "매개변수 { 가 닫히지 않음")) };
                let name = sql[i + 2..i + e].split(',').next().unwrap_or("").trim();
                let name = if c == b'$' { format!("${{{name}}}") } else { name.to_string() };
                i += e + 1;
                push(&mut out, Tok::Param(name), i);
            }
            b'?' => {
                marks += 1;
                i += 1;
                push(&mut out, Tok::Param(marks.to_string()), i);
            }
            b'$' if b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                push(&mut out, Tok::Param(sql[at + 1..i].to_string()), i);
            }
            b'$' if d == Dialect::Postgres => {
                let tag = sql[i + 1..].find('$').map(|e| &sql[i..i + e + 2]);
                let Some(tag) = tag.filter(|t| t[1..t.len() - 1].bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')) else {
                    return Err(SqlError::new(at, "$ 를 읽을 수 없음"));
                };
                let from = i + tag.len();
                let Some(e) = sql[from..].find(tag) else { return Err(SqlError::new(at, "$$ 문자열이 닫히지 않음")) };
                i = from + e + tag.len();
                push(&mut out, Tok::Str(sql[from..from + e].to_string()), i);
            }
            b':' if b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c >= 0x80) => {
                i += 1;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                    i += 1;
                }
                push(&mut out, Tok::Param(sql[at + 1..i].to_string()), i);
            }
            b'\'' => {
                let (s, e) = quoted(sql, i, b'\'', d == Dialect::Mysql)?;
                i = e;
                push(&mut out, Tok::Str(s), i);
            }
            b'"' => {
                let (s, e) = quoted(sql, i, b'"', d == Dialect::Mysql)?;
                i = e;
                push(&mut out, if d == Dialect::Mysql { Tok::Str(s) } else { Tok::Word(s, true) }, i);
            }
            b'`' => {
                let (s, e) = quoted(sql, i, b'`', false)?;
                i = e;
                push(&mut out, Tok::Word(s, true), i);
            }
            b'0'..=b'9' | b'.' if c != b'.' || b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                if i < b.len() && (b[i] | 32) == b'e' {
                    let mut j = i + 1;
                    if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                        j += 1;
                    }
                    if j < b.len() && b[j].is_ascii_digit() {
                        while j < b.len() && b[j].is_ascii_digit() {
                            j += 1;
                        }
                        i = j;
                    }
                }
                let t = sql[at..i].to_string();
                push(&mut out, Tok::Num(t), i);
            }
            _ if word_byte(c) => {
                while i < b.len() && word_byte(b[i]) {
                    i += 1;
                }
                let w = &sql[at..i];
                // Prefixed strings: E'..' N'..' q'[..]'
                if i < b.len() && b[i] == b'\'' {
                    let lw = w.to_ascii_lowercase();
                    if d == Dialect::Postgres && lw == "e" {
                        let (s, e) = quoted(sql, i, b'\'', true)?;
                        i = e;
                        push(&mut out, Tok::Str(s), i);
                        continue;
                    }
                    if lw == "n" {
                        let (s, e) = quoted(sql, i, b'\'', d == Dialect::Mysql)?;
                        i = e;
                        push(&mut out, Tok::Str(s), i);
                        continue;
                    }
                    if d == Dialect::Oracle && (lw == "q" || lw == "nq") {
                        let open = sql[i + 1..].chars().next().unwrap_or('\'');
                        let close = match open { '[' => ']', '(' => ')', '{' => '}', '<' => '>', c => c };
                        let from = i + 1 + open.len_utf8();
                        let Some(e) = sql.get(from..).and_then(|r| r.find(&format!("{close}'"))) else {
                            return Err(SqlError::new(at, "q'..' 문자열이 닫히지 않음"));
                        };
                        i = from + e + close.len_utf8() + 1;
                        push(&mut out, Tok::Str(sql[from..from + e].to_string()), i);
                        continue;
                    }
                }
                push(&mut out, Tok::Word(w.to_string(), false), i);
            }
            _ => {
                let Some(op) = OPS.iter().find(|o| sql[i..].starts_with(**o)) else {
                    let ch = sql[i..].chars().next().unwrap_or(' ');
                    return Err(SqlError::new(at, format!("읽을 수 없는 글자 '{ch}'")));
                };
                i += op.len();
                push(&mut out, Tok::Op(op), i);
            }
        }
    }
    out.push(Token { tok: Tok::End, at: b.len(), end: b.len() });
    Ok(out)
}

/// A quoted token starting at `i`: its value (doubled quotes undone) and the offset after it.
fn quoted(sql: &str, i: usize, q: u8, backslash: bool) -> Result<(String, usize), SqlError> {
    let b = sql.as_bytes();
    let mut s = String::new();
    let (mut j, mut from) = (i + 1, i + 1);
    loop {
        if j >= b.len() {
            return Err(SqlError::new(i, "따옴표가 닫히지 않음"));
        }
        if b[j] == q {
            s.push_str(&sql[from..j]);
            if b.get(j + 1) == Some(&q) {
                s.push(q as char);
                j += 2;
                from = j;
                continue;
            }
            return Ok((s, j + 1));
        }
        if backslash && b[j] == b'\\' && j + 1 < b.len() {
            s.push_str(&sql[from..j]);
            let c = sql[j + 1..].chars().next().unwrap_or('\\');
            match c {
                'n' => s.push('\n'),
                't' => s.push('\t'),
                'r' => s.push('\r'),
                '0' => s.push('\0'),
                // MySQL keeps the backslash before the LIKE wildcards.
                '%' | '_' => {
                    s.push('\\');
                    s.push(c);
                }
                c => s.push(c),
            }
            j += 1 + c.len_utf8();
            from = j;
            continue;
        }
        j += 1;
    }
}

/// Line and column (from 1, in characters) of a byte offset.
pub fn line_col(sql: &str, at: usize) -> (usize, usize) {
    let mut at = at.min(sql.len());
    while !sql.is_char_boundary(at) {
        at -= 1;
    }
    let before = &sql[..at];
    (before.matches('\n').count() + 1, before.rsplit('\n').next().unwrap_or("").chars().count() + 1)
}
