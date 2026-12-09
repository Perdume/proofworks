//! The part of Go's `encoding/json` that `parseJSON` exercises:
//! `json.Unmarshal(rest, &[]any)` followed by the "strings only" check.
//!
//! Three outcomes matter to buildkit:
//! - syntax error, or a number that overflows `float64` anywhere in the
//!   value (Unmarshal reports an `UnmarshalTypeError`): not JSON, the
//!   instruction falls back to shell form;
//! - valid, but a top-level element is not a string: a hard parse error;
//! - valid array of strings: exec (JSON) form.
//!
//! Strings decode like Go: invalid UTF-8 bytes become `U+FFFD` one byte at a
//! time, lone surrogate escapes become `U+FFFD`.

use alloc::vec::Vec;

use crate::gostr;

pub(crate) enum JsonArray {
    /// Not a JSON array (syntax error or Unmarshal error): shell form.
    NotJson,
    /// Valid JSON whose top-level elements are not all strings.
    NotStrings,
    /// The decoded strings.
    Strings(Vec<Vec<u8>>),
}

const MAX_DEPTH: usize = 10000;

struct P<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
    overflow: bool,
}

enum Val {
    Str(Vec<u8>),
    Other,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }

    /// One value. Strings are decoded only when `want_str`; containers are
    /// validated iteratively (no recursion, so 10,000 levels are safe).
    fn value(&mut self, want_str: bool) -> Option<Val> {
        self.ws();
        let c = *self.s.get(self.i)?;
        if c == b'"' {
            let v = self.string()?;
            return Some(if want_str { Val::Str(v) } else { Val::Other });
        }
        if c != b'[' && c != b'{' {
            self.scalar()?;
            return Some(Val::Other);
        }
        // Explicit stack of open containers: true = array, false = object.
        let mut stack: Vec<bool> = Vec::new();
        loop {
            // At the start of a value.
            self.ws();
            let c = *self.s.get(self.i)?;
            match c {
                b'[' | b'{' => {
                    self.enter()?;
                    self.i += 1;
                    stack.push(c == b'[');
                    self.ws();
                    let close = if c == b'[' { b']' } else { b'}' };
                    if self.s.get(self.i) == Some(&close) {
                        self.i += 1;
                        self.depth -= 1;
                        stack.pop();
                    } else {
                        if c == b'{' {
                            self.key()?;
                        }
                        continue;
                    }
                }
                b'"' => {
                    self.string()?;
                }
                _ => self.scalar()?,
            }
            // After a value: close containers or move to the next element.
            loop {
                let Some(&arr) = stack.last() else {
                    return Some(Val::Other);
                };
                self.ws();
                match *self.s.get(self.i)? {
                    b',' => {
                        self.i += 1;
                        if !arr {
                            self.key()?;
                        }
                        break;
                    }
                    b']' if arr => {
                        self.i += 1;
                        self.depth -= 1;
                        stack.pop();
                    }
                    b'}' if !arr => {
                        self.i += 1;
                        self.depth -= 1;
                        stack.pop();
                    }
                    _ => return None,
                }
            }
        }
    }

    /// `"key" :` inside an object.
    fn key(&mut self) -> Option<()> {
        self.ws();
        if self.s.get(self.i) != Some(&b'"') {
            return None;
        }
        self.string()?;
        self.ws();
        if self.s.get(self.i) != Some(&b':') {
            return None;
        }
        self.i += 1;
        Some(())
    }

    fn scalar(&mut self) -> Option<()> {
        match *self.s.get(self.i)? {
            b't' => self.lit(b"true"),
            b'f' => self.lit(b"false"),
            b'n' => self.lit(b"null"),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn lit(&mut self, w: &[u8]) -> Option<()> {
        if self.s[self.i..].starts_with(w) {
            self.i += w.len();
            Some(())
        } else {
            None
        }
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        Some(())
    }

    fn number(&mut self) -> Option<()> {
        let start = self.i;
        let s = self.s;
        let mut i = self.i;
        if s.get(i) == Some(&b'-') {
            i += 1;
        }
        match s.get(i)? {
            b'0' => i += 1,
            b'1'..=b'9' => {
                while s.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
            }
            _ => return None,
        }
        if s.get(i) == Some(&b'.') {
            i += 1;
            if !s.get(i)?.is_ascii_digit() {
                return None;
            }
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        if matches!(s.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(s.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            if !s.get(i)?.is_ascii_digit() {
                return None;
            }
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        self.i = i;
        // Unmarshal into `any` converts with strconv.ParseFloat, which fails
        // (ErrRange) exactly when the correctly rounded value is infinite.
        let txt = core::str::from_utf8(&s[start..i]).ok()?;
        match txt.parse::<f64>() {
            Ok(f) if f.is_infinite() => self.overflow = true,
            Ok(_) => {}
            Err(_) => self.overflow = true,
        }
        Some(())
    }

    fn hex4(&self, at: usize) -> Option<u32> {
        let h = self.s.get(at..at + 4)?;
        let mut v = 0u32;
        for &c in h {
            v = v * 16
                + match c {
                    b'0'..=b'9' => (c - b'0') as u32,
                    b'a'..=b'f' => (c - b'a' + 10) as u32,
                    b'A'..=b'F' => (c - b'A' + 10) as u32,
                    _ => return None,
                };
        }
        Some(v)
    }

    /// Scans and decodes one string starting at the opening quote.
    fn string(&mut self) -> Option<Vec<u8>> {
        let s = self.s;
        let mut i = self.i + 1;
        let mut out = Vec::new();
        loop {
            let c = *s.get(i)?;
            match c {
                b'"' => {
                    self.i = i + 1;
                    return Some(out);
                }
                b'\\' => {
                    let e = *s.get(i + 1)?;
                    i += 2;
                    match e {
                        b'"' | b'\\' | b'/' => out.push(e),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut r = self.hex4(i)?;
                            i += 4;
                            if (0xD800..0xE000).contains(&r) {
                                let lo = if s.get(i) == Some(&b'\\') && s.get(i + 1) == Some(&b'u')
                                {
                                    self.hex4(i + 2)
                                } else {
                                    None
                                };
                                match lo {
                                    Some(l)
                                        if (0xD800..0xDC00).contains(&r)
                                            && (0xDC00..0xE000).contains(&l) =>
                                    {
                                        r = 0x10000 + ((r - 0xD800) << 10) + (l - 0xDC00);
                                        i += 6;
                                    }
                                    _ => r = gostr::RUNE_ERROR,
                                }
                            }
                            gostr::push_rune(&mut out, r);
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1F => return None,
                0x20..=0x7F => {
                    out.push(c);
                    i += 1;
                }
                _ => {
                    let (r, w) = gostr::decode_rune(&s[i..]);
                    if w == 1 && r == gostr::RUNE_ERROR {
                        gostr::push_rune(&mut out, gostr::RUNE_ERROR);
                    } else {
                        out.extend_from_slice(&s[i..i + w]);
                    }
                    i += w;
                }
            }
        }
    }
}

/// `json.Unmarshal(rest, &[]any)` + buildkit's string check. `rest` already
/// starts with `[`.
pub(crate) fn parse_string_array(rest: &[u8]) -> JsonArray {
    let mut p = P {
        s: rest,
        i: 0,
        depth: 0,
        overflow: false,
    };
    let mut items: Vec<Option<Vec<u8>>> = Vec::new();
    let ok = (|| -> Option<()> {
        p.enter()?;
        p.i += 1;
        p.ws();
        if p.s.get(p.i) == Some(&b']') {
            p.i += 1;
        } else {
            loop {
                match p.value(true)? {
                    Val::Str(v) => items.push(Some(v)),
                    Val::Other => items.push(None),
                }
                p.ws();
                match p.s.get(p.i)? {
                    b',' => p.i += 1,
                    b']' => {
                        p.i += 1;
                        break;
                    }
                    _ => return None,
                }
            }
        }
        p.ws();
        if p.i != p.s.len() {
            return None;
        }
        Some(())
    })();
    if ok.is_none() || p.overflow {
        return JsonArray::NotJson;
    }
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        match it {
            Some(v) => out.push(v),
            None => return JsonArray::NotStrings,
        }
    }
    JsonArray::Strings(out)
}
