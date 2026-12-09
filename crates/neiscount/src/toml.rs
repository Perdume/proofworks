//! A reader for the small part of TOML the rules files use, so the engine needs no parser
//! crate. Everything it accepts is valid TOML 1.0 and reads the same in any TOML library
//! (the tests compare it with Python's `tomllib` on every rules file); everything else is an
//! error with a line number.
//!
//! Accepted: `#` comments; bare keys (`A-Z a-z 0-9 _ -`) and quoted keys; `key = value`;
//! `[table]` and `[[array.of.tables]]` headers with a single key; values: basic strings
//! `"…"` with the escapes `\" \\ \n \t \r \b \f \uXXXX \UXXXXXXXX`, literal strings `'…'`,
//! decimal integers (optional sign, `_` between digits), `true`/`false`, and arrays of those,
//! which may span lines and end with a comma.
//! Not accepted: multi-line strings, floats, dates, inline tables, dotted keys, hex/octal.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// A TOML value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Array(Vec<Value>),
    /// Keys in file order.
    Table(Vec<(String, Value)>),
}

impl Value {
    /// The value under `key` of a table.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Table(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    /// Canonical JSON: object keys sorted, no spaces, non-ASCII kept. Python's
    /// `json.dumps(tomllib.loads(src), ensure_ascii=False, sort_keys=True,
    /// separators=(",", ":"))` prints the same text.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }
    fn write_json(&self, out: &mut String) {
        match self {
            Value::Str(s) => crate::json::push_str(out, s),
            Value::Int(n) => {
                use core::fmt::Write;
                let _ = write!(out, "{n}");
            }
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Array(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write_json(out);
                }
                out.push(']');
            }
            Value::Table(kv) => {
                let mut keys: Vec<&(String, Value)> = kv.iter().collect();
                // Python sorts str keys by code point; so does Rust's str ordering.
                keys.sort_by(|a, b| a.0.cmp(&b.0));
                out.push('{');
                for (i, (k, v)) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    crate::json::push_str(out, k);
                    out.push(':');
                    v.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

/// A syntax error, with the 1-based line it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TomlError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for TomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
    line: usize,
}

/// Where values of the current section go.
enum Target {
    Root,
    /// Index of a key in the root table whose value is a table.
    Table(usize),
    /// Index of a key in the root table whose value is an array of tables (last element).
    ArrayLast(usize),
}

/// Parses a document into its root table.
pub fn parse(src: &str) -> Result<Value, TomlError> {
    let src = src.strip_prefix('\u{FEFF}').unwrap_or(src);
    let mut p = Parser { s: src.as_bytes(), src, i: 0, line: 1 };
    let mut root: Vec<(String, Value)> = Vec::new();
    let mut target = Target::Root;
    loop {
        p.skip_ws();
        let Some(c) = p.peek() else { break };
        match c {
            b'#' => p.skip_comment(),
            b'\n' => {
                p.i += 1;
                p.line += 1;
            }
            b'\r' => p.newline()?,
            b'[' => {
                let array = p.s.get(p.i + 1) == Some(&b'[');
                p.i += if array { 2 } else { 1 };
                p.skip_ws();
                let key = p.key()?;
                p.skip_ws();
                if array {
                    p.expect(b']')?;
                    p.expect(b']')?;
                } else {
                    p.expect(b']')?;
                }
                p.end_of_line()?;
                let pos = root.iter().position(|(k, _)| *k == key);
                target = match (array, pos) {
                    (true, None) => {
                        root.push((key, Value::Array(alloc::vec![Value::Table(Vec::new())])));
                        Target::ArrayLast(root.len() - 1)
                    }
                    (true, Some(at)) => match &mut root[at].1 {
                        // An array of tables made by [[key]] holds only tables; a static
                        // array (key = [...]) cannot be extended.
                        Value::Array(a) if p.is_table_array(a) => {
                            a.push(Value::Table(Vec::new()));
                            Target::ArrayLast(at)
                        }
                        _ => {
                            return Err(
                                p.err(alloc::format!("[[{key}]] redefines a value that is not an array of tables"))
                            );
                        }
                    },
                    (false, None) => {
                        root.push((key, Value::Table(Vec::new())));
                        Target::Table(root.len() - 1)
                    }
                    (false, Some(_)) => return Err(p.err(alloc::format!("[{key}] is defined twice"))),
                };
            }
            _ => {
                let key = p.key()?;
                p.skip_ws();
                p.expect(b'=')?;
                p.skip_ws();
                let value = p.value()?;
                p.end_of_line()?;
                let lost = || TomlError { line: p.line, message: "internal: section lost its table".to_string() };
                let table: &mut Vec<(String, Value)> = match target {
                    Target::Root => &mut root,
                    Target::Table(at) => match &mut root[at].1 {
                        Value::Table(t) => t,
                        _ => return Err(lost()),
                    },
                    Target::ArrayLast(at) => match &mut root[at].1 {
                        Value::Array(a) => match a.last_mut() {
                            Some(Value::Table(t)) => t,
                            _ => return Err(lost()),
                        },
                        _ => return Err(lost()),
                    },
                };
                if table.iter().any(|(k, _)| *k == key) {
                    return Err(p.err(alloc::format!("key {key:?} is defined twice")));
                }
                table.push((key, value));
            }
        }
    }
    Ok(Value::Table(root))
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn err(&self, message: String) -> TomlError {
        TomlError { line: self.line, message }
    }

    fn is_table_array(&self, a: &[Value]) -> bool {
        // Arrays of tables can only come from [[...]] headers here (inline tables are not
        // accepted), so an array whose elements are all tables and non-empty is one.
        !a.is_empty() && a.iter().all(|v| matches!(v, Value::Table(_)))
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.i += 1;
        }
    }

    fn skip_comment(&mut self) {
        while let Some(c) = self.peek() {
            if c == b'\n' || c == b'\r' {
                break;
            }
            self.i += 1;
        }
    }

    fn newline(&mut self) -> Result<(), TomlError> {
        match self.peek() {
            Some(b'\n') => {
                self.i += 1;
                self.line += 1;
                Ok(())
            }
            Some(b'\r') if self.s.get(self.i + 1) == Some(&b'\n') => {
                self.i += 2;
                self.line += 1;
                Ok(())
            }
            _ => Err(self.err("a lone carriage return".to_string())),
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), TomlError> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(alloc::format!("expected {:?}", c as char)))
        }
    }

    /// After a key/value pair or a header: spaces, an optional comment, then a newline or
    /// the end of the input.
    fn end_of_line(&mut self) -> Result<(), TomlError> {
        self.skip_ws();
        if self.peek() == Some(b'#') {
            self.skip_comment();
        }
        match self.peek() {
            None => Ok(()),
            Some(b'\n' | b'\r') => self.newline(),
            Some(_) => Err(self.err("expected the end of the line".to_string())),
        }
    }

    fn key(&mut self) -> Result<String, TomlError> {
        match self.peek() {
            Some(b'"') => self.basic_string(),
            Some(b'\'') => self.literal_string(),
            _ => {
                let start = self.i;
                while matches!(self.peek(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-')) {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(self.err("expected a key".to_string()));
                }
                if self.peek() == Some(b'.') {
                    return Err(self.err("dotted keys are not supported".to_string()));
                }
                Ok(self.src[start..self.i].to_string())
            }
        }
    }

    fn value(&mut self) -> Result<Value, TomlError> {
        self.value_at(0)
    }

    fn value_at(&mut self, depth: usize) -> Result<Value, TomlError> {
        match self.peek() {
            Some(b'"') => Ok(Value::Str(self.basic_string()?)),
            Some(b'\'') => Ok(Value::Str(self.literal_string()?)),
            Some(b'[') => {
                if depth >= 32 {
                    return Err(self.err("arrays nested too deep".to_string()));
                }
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_array_space()?;
                    if self.peek() == Some(b']') {
                        self.i += 1;
                        break;
                    }
                    items.push(self.value_at(depth + 1)?);
                    self.skip_array_space()?;
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err(self.err("expected ',' or ']' in an array".to_string())),
                    }
                }
                Ok(Value::Array(items))
            }
            Some(b't') if self.s[self.i..].starts_with(b"true") => {
                self.i += 4;
                self.word_end()?;
                Ok(Value::Bool(true))
            }
            Some(b'f') if self.s[self.i..].starts_with(b"false") => {
                self.i += 5;
                self.word_end()?;
                Ok(Value::Bool(false))
            }
            Some(b'+' | b'-' | b'0'..=b'9') => self.integer(),
            Some(b'{') => Err(self.err("inline tables are not supported".to_string())),
            _ => Err(self.err("expected a value".to_string())),
        }
    }

    fn word_end(&self) -> Result<(), TomlError> {
        match self.peek() {
            None | Some(b' ' | b'\t' | b'\n' | b'\r' | b',' | b']' | b'#') => Ok(()),
            _ => Err(self.err("unexpected characters after a value".to_string())),
        }
    }

    fn skip_array_space(&mut self) -> Result<(), TomlError> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t') => self.i += 1,
                Some(b'\n' | b'\r') => self.newline()?,
                Some(b'#') => self.skip_comment(),
                _ => return Ok(()),
            }
        }
    }

    fn integer(&mut self) -> Result<Value, TomlError> {
        let start = self.i;
        let mut neg = false;
        if let Some(c @ (b'+' | b'-')) = self.peek() {
            neg = c == b'-';
            self.i += 1;
        }
        let digits_start = self.i;
        let mut n: i64 = 0;
        let mut prev_digit = false;
        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' => {
                    let d = (c - b'0') as i64;
                    n = n
                        .checked_mul(10)
                        .and_then(|m| if neg { m.checked_sub(d) } else { m.checked_add(d) })
                        .ok_or_else(|| self.err("integer out of range".to_string()))?;
                    prev_digit = true;
                }
                b'_' if prev_digit && matches!(self.s.get(self.i + 1), Some(b'0'..=b'9')) => prev_digit = false,
                _ => break,
            }
            self.i += 1;
        }
        let digits = &self.s[digits_start..self.i];
        if digits.is_empty() {
            return Err(self.err("expected digits".to_string()));
        }
        if digits.len() > 1 && digits[0] == b'0' {
            return Err(self.err("leading zeros are not allowed".to_string()));
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E' | b'x' | b'o' | b'b' | b':')) {
            return Err(TomlError {
                line: self.line,
                message: alloc::format!("only decimal integers are supported: {:?}", &self.src[start..self.i]),
            });
        }
        self.word_end()?;
        Ok(Value::Int(n))
    }

    fn literal_string(&mut self) -> Result<String, TomlError> {
        self.i += 1;
        if self.s[self.i..].starts_with(b"''") {
            return Err(self.err("multi-line strings are not supported".to_string()));
        }
        let start = self.i;
        while let Some(c) = self.peek() {
            match c {
                b'\'' => {
                    let out = self.src[start..self.i].to_string();
                    self.i += 1;
                    return Ok(out);
                }
                b'\n' | b'\r' => break,
                0x00..=0x08 | 0x0A..=0x1F | 0x7F => {
                    return Err(self.err("control character in a string".to_string()));
                }
                _ => self.i += 1,
            }
        }
        Err(self.err("unterminated string".to_string()))
    }

    fn basic_string(&mut self) -> Result<String, TomlError> {
        self.i += 1;
        if self.s[self.i..].starts_with(b"\"\"") {
            return Err(self.err("multi-line strings are not supported".to_string()));
        }
        let mut out = String::new();
        while let Some(c) = self.peek() {
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.peek().ok_or_else(|| self.err("unterminated string".to_string()))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' | b'U' => {
                            let n = if e == b'u' { 4 } else { 8 };
                            let hex = self
                                .s
                                .get(self.i..self.i + n)
                                .ok_or_else(|| self.err("short \\u escape".to_string()))?;
                            let mut v: u32 = 0;
                            for &h in hex {
                                let d =
                                    (h as char).to_digit(16).ok_or_else(|| self.err("bad \\u escape".to_string()))?;
                                v = v * 16 + d;
                            }
                            let ch = char::from_u32(v)
                                .ok_or_else(|| self.err("\\u escape is not a scalar value".to_string()))?;
                            out.push(ch);
                            self.i += n;
                        }
                        _ => return Err(self.err("unknown escape".to_string())),
                    }
                }
                b'\n' | b'\r' => break,
                0x00..=0x08 | 0x0A..=0x1F | 0x7F => {
                    return Err(self.err("control character in a string".to_string()));
                }
                _ => {
                    // Copy one UTF-8 character.
                    let ch = self.src[self.i..].chars().next().unwrap_or('\u{FFFD}');
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
        Err(self.err("unterminated string".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subset() {
        let v =
            parse("a = 1\n# c\n[[r]]\nid = \"x\" # c\nt = [\n 'a', \"b\\u00e9\", # c\n]\n[[r]]\nid='y'\nok = true\n")
                .unwrap();
        assert_eq!(v.to_json(), r#"{"a":1,"r":[{"id":"x","t":["a","bé"]},{"id":"y","ok":true}]}"#);
        for bad in [
            "a = 1.5",
            "a = 1\na = 2",
            "a.b = 1",
            "a = {x=1}",
            "a = \"\"\"x\"\"\"",
            "a = 0x10",
            "a = 01",
            "[t]\n[t]",
            "a = \"x\nb\"",
            "a = [1 2]",
            "a = tru",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
