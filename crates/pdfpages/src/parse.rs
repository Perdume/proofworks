//! PDF lexer and object parser (ISO 32000-1 §7.2, §7.3), lenient where
//! common readers are lenient, bounded everywhere.

use crate::obj::{Dict, Obj};
use alloc::vec::Vec;

/// Deepest nesting of arrays and dictionaries accepted.
pub(crate) const MAX_DEPTH: usize = 100;

pub(crate) fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | b'\0')
}

pub(crate) fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

pub(crate) fn is_regular(c: u8) -> bool {
    !is_ws(c) && !is_delim(c)
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// One token of a content stream or object: an object, or a bare keyword
/// (an operator, `obj`, `stream`, `R` ...).
#[derive(Debug)]
pub(crate) enum Tok<'a> {
    Obj(Obj),
    Kw(&'a [u8]),
}

pub(crate) struct Lexer<'a> {
    pub s: &'a [u8],
    pub i: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(s: &'a [u8], i: usize) -> Lexer<'a> {
        Lexer { s, i }
    }

    pub fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    /// Skips whitespace and comments.
    pub fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if is_ws(c) {
                self.i += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    /// The run of regular characters at the cursor (after whitespace).
    pub fn word(&mut self) -> &'a [u8] {
        self.skip_ws();
        let st = self.i;
        while self.peek().is_some_and(is_regular) {
            self.i += 1;
        }
        &self.s[st..self.i]
    }

    /// Consumes keyword `kw` if it is the next word.
    pub fn eat(&mut self, kw: &[u8]) -> bool {
        let save = self.i;
        if self.word() == kw {
            true
        } else {
            self.i = save;
            false
        }
    }

    /// An unsigned decimal integer word.
    pub fn uint(&mut self) -> Option<u64> {
        let save = self.i;
        let w = self.word();
        match parse_uint(w) {
            Some(v) => Some(v),
            None => {
                self.i = save;
                None
            }
        }
    }

    /// The next token. `refs` turns `n g R` into a reference (objects, not
    /// content streams). `None` at the end of the input.
    pub fn token(&mut self, refs: bool, depth: usize) -> Option<Result<Tok<'a>, ()>> {
        self.skip_ws();
        let c = self.peek()?;
        Some(match c {
            b'/' => {
                self.i += 1;
                Ok(Tok::Obj(Obj::Name(self.name())))
            }
            b'(' => {
                self.i += 1;
                Ok(Tok::Obj(Obj::Str(self.literal())))
            }
            b'<' => {
                if self.s.get(self.i + 1) == Some(&b'<') {
                    self.i += 2;
                    self.dict(refs, depth).map(|d| Tok::Obj(Obj::Dict(d)))
                } else {
                    self.i += 1;
                    Ok(Tok::Obj(Obj::Str(self.hex())))
                }
            }
            b'[' => {
                self.i += 1;
                self.array(refs, depth).map(|a| Tok::Obj(Obj::Array(a)))
            }
            b'>' if self.s.get(self.i + 1) == Some(&b'>') => {
                self.i += 2;
                Ok(Tok::Kw(b">>"))
            }
            b']' | b')' | b'>' | b'{' | b'}' => {
                self.i += 1;
                Ok(Tok::Kw(&self.s[self.i - 1..self.i]))
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    // a lone delimiter we do not handle; step over it
                    self.i += 1;
                    return Some(Err(()));
                }
                match w {
                    b"true" => Ok(Tok::Obj(Obj::Bool(true))),
                    b"false" => Ok(Tok::Obj(Obj::Bool(false))),
                    b"null" => Ok(Tok::Obj(Obj::Null)),
                    _ => match number(w) {
                        Some(Obj::Int(n)) if refs && w[0].is_ascii_digit() => {
                            Ok(Tok::Obj(self.maybe_ref(n)))
                        }
                        Some(o) => Ok(Tok::Obj(o)),
                        None => Ok(Tok::Kw(w)),
                    },
                }
            }
        })
    }

    /// After an unsigned integer `n`: `n g R` becomes a reference.
    fn maybe_ref(&mut self, n: i64) -> Obj {
        let save = self.i;
        if let Some(g) = self.uint() {
            if self.word() == b"R" && n <= u32::MAX as i64 && g <= u16::MAX as u64 {
                return Obj::Ref(n as u32, g as u16);
            }
        }
        self.i = save;
        Obj::Int(n)
    }

    /// One object; a keyword where an object should be is an error.
    pub fn obj(&mut self, depth: usize) -> Result<Obj, ()> {
        match self.token(true, depth) {
            Some(Ok(Tok::Obj(o))) => Ok(o),
            _ => Err(()),
        }
    }

    fn name(&mut self) -> Vec<u8> {
        let mut v = Vec::new();
        while let Some(c) = self.peek() {
            if !is_regular(c) {
                break;
            }
            self.i += 1;
            if c == b'#' {
                if let (Some(h), Some(l)) = (
                    self.s.get(self.i).copied().and_then(hexval),
                    self.s.get(self.i + 1).copied().and_then(hexval),
                ) {
                    v.push(h << 4 | l);
                    self.i += 2;
                    continue;
                }
            }
            v.push(c);
        }
        v
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut v = Vec::new();
        let mut nest = 0usize;
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                b'(' => {
                    nest += 1;
                    v.push(c);
                }
                b')' => {
                    if nest == 0 {
                        return v;
                    }
                    nest -= 1;
                    v.push(c);
                }
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.i += 1;
                    }
                    v.push(b'\n');
                }
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.i += 1;
                    match e {
                        b'n' => v.push(b'\n'),
                        b'r' => v.push(b'\r'),
                        b't' => v.push(b'\t'),
                        b'b' => v.push(8),
                        b'f' => v.push(12),
                        b'0'..=b'7' => {
                            let mut x = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        x = x * 8 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            v.push(x as u8);
                        }
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.i += 1;
                            }
                        }
                        b'\n' => {}
                        _ => v.push(e),
                    }
                }
                _ => v.push(c),
            }
        }
        v
    }

    fn hex(&mut self) -> Vec<u8> {
        let mut v = Vec::new();
        let mut hi: Option<u8> = None;
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'>' {
                break;
            }
            if let Some(x) = hexval(c) {
                match hi.take() {
                    Some(h) => v.push(h << 4 | x),
                    None => hi = Some(x),
                }
            }
        }
        if let Some(h) = hi {
            v.push(h << 4);
        }
        v
    }

    fn array(&mut self, refs: bool, depth: usize) -> Result<Vec<Obj>, ()> {
        if depth >= MAX_DEPTH {
            return Err(());
        }
        let mut a = Vec::new();
        loop {
            match self.token(refs, depth + 1) {
                None => return Err(()),
                Some(Ok(Tok::Kw(b"]"))) => return Ok(a),
                Some(Ok(Tok::Obj(o))) => a.push(o),
                // content streams may hold odd keywords inside arrays; objects may not
                Some(Ok(Tok::Kw(_))) if !refs => {}
                _ => return Err(()),
            }
        }
    }

    fn dict(&mut self, refs: bool, depth: usize) -> Result<Dict, ()> {
        if depth >= MAX_DEPTH {
            return Err(());
        }
        let mut d = Dict::new();
        loop {
            match self.token(refs, depth + 1) {
                Some(Ok(Tok::Kw(b">>"))) => return Ok(d),
                Some(Ok(Tok::Obj(Obj::Name(k)))) => {
                    let save = self.i;
                    match self.token(refs, depth + 1) {
                        Some(Ok(Tok::Obj(v))) => d.insert(&k, v),
                        Some(Ok(Tok::Kw(b">>"))) => {
                            // a key without a value: drop it, end the dictionary
                            return Ok(d);
                        }
                        _ => {
                            self.i = save;
                            return Err(());
                        }
                    }
                }
                _ => return Err(()),
            }
        }
    }
}

/// `digits` → value, at most 18 digits.
pub(crate) fn parse_uint(w: &[u8]) -> Option<u64> {
    if w.is_empty() || w.len() > 18 || !w.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(w.iter().fold(0u64, |a, &d| a * 10 + (d - b'0') as u64))
}

/// A PDF number word: `[+-]?digits[.digits]` or `[+-]?.digits`. Integers too
/// large for i64 become reals.
pub(crate) fn number(w: &[u8]) -> Option<Obj> {
    let (neg, body) = match w.first()? {
        b'-' => (true, &w[1..]),
        b'+' => (false, &w[1..]),
        _ => (false, w),
    };
    // tolerate a doubled sign as pdf.js does ("--5" = -5)
    let body = body.strip_prefix(b"-").unwrap_or(body);
    if body.is_empty() {
        return None;
    }
    let mut ip: u64 = 0;
    let mut digits = 0usize;
    let mut big = false;
    let mut k = 0;
    while k < body.len() && body[k].is_ascii_digit() {
        digits += 1;
        match ip
            .checked_mul(10)
            .and_then(|x| x.checked_add((body[k] - b'0') as u64))
        {
            Some(x) => ip = x,
            None => big = true,
        }
        k += 1;
    }
    if k == body.len() {
        if digits == 0 {
            return None;
        }
        if !big && ip <= i64::MAX as u64 {
            let v = ip as i64;
            return Some(Obj::Int(if neg { -v } else { v }));
        }
        return Some(Obj::Real(if neg {
            -big_real(body)
        } else {
            big_real(body)
        }));
    }
    if body[k] != b'.' {
        return None;
    }
    let frac = &body[k + 1..];
    if !frac.iter().all(u8::is_ascii_digit) || digits + frac.len() == 0 {
        return None;
    }
    // all significant digits as one integer, then one division: correctly
    // rounded for up to 15 significant digits (what PDF writers print)
    let mut m: u64 = 0;
    let mut sig = 0;
    let mut exp: i32 = 0;
    for &d in &body[..k] {
        if sig < 18 {
            m = m * 10 + (d - b'0') as u64;
            if m > 0 {
                sig += 1;
            }
        } else {
            exp += 1;
        }
    }
    for &d in frac {
        if sig < 18 {
            m = m * 10 + (d - b'0') as u64;
            if m > 0 {
                sig += 1;
            }
            exp -= 1;
        }
    }
    let v = scale10(m as f64, exp);
    Some(Obj::Real(if neg { -v } else { v }))
}

fn scale10(mut v: f64, mut exp: i32) -> f64 {
    const P: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    while exp < -22 {
        v /= 1e22;
        exp += 22;
    }
    while exp > 22 {
        v *= 1e22;
        exp -= 22;
    }
    if exp < 0 {
        v / P[(-exp) as usize]
    } else {
        v * P[exp as usize]
    }
}

fn big_real(digits: &[u8]) -> f64 {
    digits
        .iter()
        .fold(0.0f64, |a, &d| a * 10.0 + (d - b'0') as f64)
}

/// What `n g obj` at an offset holds.
pub(crate) struct Indirect {
    pub num: u32,
    pub generation: u16,
    pub obj: Obj,
    /// Start of the stream data, when the object is a stream.
    pub data: Option<usize>,
}

/// Reads `n g obj <object> [stream]` at `at`.
pub(crate) fn indirect(s: &[u8], at: usize) -> Option<Indirect> {
    let mut lx = Lexer::new(s, at);
    let num = lx.uint()?;
    let generation = lx.uint()?;
    if num > u32::MAX as u64 || generation > u16::MAX as u64 || !lx.eat(b"obj") {
        return None;
    }
    let obj = lx.obj(0).unwrap_or(Obj::Null);
    let mut data = None;
    let obj = match obj {
        Obj::Dict(d) => {
            if lx.eat(b"stream") {
                // the keyword is followed by CRLF or LF (a lone CR is tolerated)
                match lx.peek() {
                    Some(b'\r') => {
                        lx.i += 1;
                        if lx.peek() == Some(b'\n') {
                            lx.i += 1;
                        }
                    }
                    Some(b'\n') => lx.i += 1,
                    _ => {}
                }
                data = Some(lx.i);
                Obj::Stream(d)
            } else {
                Obj::Dict(d)
            }
        }
        o => o,
    };
    Some(Indirect {
        num: num as u32,
        generation: generation as u16,
        obj,
        data,
    })
}

/// Finds `needle` in `hay` at or after `from`.
pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let p = hay[i..hay.len() - needle.len() + 1]
            .iter()
            .position(|&c| c == first)?;
        i += p;
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the last `needle` in `hay` that starts before `before`.
pub(crate) fn rfind(hay: &[u8], needle: &[u8], before: usize) -> Option<usize> {
    let end = before.min(hay.len());
    if needle.len() > end {
        return None;
    }
    (0..=end - needle.len())
        .rev()
        .find(|&i| &hay[i..i + needle.len()] == needle)
}
