//! Tokens of PDF syntax: content streams, CMaps and the dump format.
//!
//! Literal strings (escapes, octal, line continuation, nesting, bare CR and
//! CRLF read as LF), hex strings (odd digit count padded with 0), names
//! (`#xx`), numbers, `[ ] << >> { }`, comments, and inline images (`BI`
//! ... `ID` data `EI`, skipped as one token).

use alloc::borrow::Cow;
use alloc::vec::Vec;

/// One token.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok<'a> {
    /// A number.
    Num(f64),
    /// A string (literal or hex), decoded.
    Str(Cow<'a, [u8]>),
    /// A name without its `/`, `#xx` decoded.
    Name(Cow<'a, [u8]>),
    /// `[`
    ArrOpen,
    /// `]`
    ArrClose,
    /// `<<`
    DictOpen,
    /// `>>`
    DictClose,
    /// An operator or keyword (`Tj`, `true`, `null`, `R`, ...).
    Op(&'a [u8]),
    /// A whole inline image (`BI` ... `EI`): its width and height in pixels
    /// (0 when the dictionary does not say).
    InlineImage(u32, u32),
}

#[inline]
pub(crate) fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0')
}

#[inline]
pub(crate) fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

#[inline]
fn hexv(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// A number token as PDF readers take it: optional sign, digits, at most one
/// point. Extra signs and points after the first are ignored the way
/// pdf.js and poppler tolerate them (`--5` is -5, `1.2.3` is 1.2).
pub(crate) fn parse_num(t: &[u8]) -> Option<f64> {
    let mut i = 0;
    let mut neg = false;
    while i < t.len() && (t[i] == b'-' || t[i] == b'+') {
        neg |= t[i] == b'-'; // "--5" is -5 (Adobe Reader, pdf.js)
        i += 1;
    }
    let mut int: f64 = 0.0;
    let mut any = false;
    while i < t.len() && t[i].is_ascii_digit() {
        int = int * 10.0 + (t[i] - b'0') as f64;
        any = true;
        i += 1;
    }
    let mut v = int;
    if i < t.len() && t[i] == b'.' {
        i += 1;
        let mut scale = 0.1;
        while i < t.len() && t[i].is_ascii_digit() {
            v += (t[i] - b'0') as f64 * scale;
            scale *= 0.1;
            any = true;
            i += 1;
        }
        while i < t.len() && (t[i].is_ascii_digit() || t[i] == b'.') {
            i += 1;
        }
    }
    if !any || i != t.len() {
        return None;
    }
    Some(if neg { -v } else { v })
}

/// The lexer: an iterator of tokens over a byte string.
pub struct Lexer<'a> {
    s: &'a [u8],
    /// Position of the next byte.
    pub i: usize,
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `s`.
    pub fn new(s: &'a [u8]) -> Lexer<'a> {
        Lexer { s, i: 0 }
    }

    fn literal(&mut self) -> Cow<'a, [u8]> {
        // self.i is just past '('
        let s = self.s;
        let start = self.i;
        let mut j = start;
        let mut depth = 1u32;
        // fast path: no backslash, no CR
        while j < s.len() {
            match s[j] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        self.i = j + 1;
                        return Cow::Borrowed(&s[start..j]);
                    }
                }
                b'\\' | b'\r' => break,
                _ => {}
            }
            j += 1;
        }
        if j >= s.len() {
            self.i = s.len();
            return Cow::Borrowed(&s[start..]);
        }
        let mut o: Vec<u8> = Vec::with_capacity(j - start + 16);
        o.extend_from_slice(&s[start..j]);
        while j < s.len() {
            let c = s[j];
            match c {
                b'\\' => {
                    j += 1;
                    if j >= s.len() {
                        break;
                    }
                    let e = s[j];
                    match e {
                        b'n' => o.push(b'\n'),
                        b'r' => o.push(b'\r'),
                        b't' => o.push(b'\t'),
                        b'b' => o.push(8),
                        b'f' => o.push(12),
                        b'0'..=b'7' => {
                            let mut v: u32 = 0;
                            let mut k = j;
                            while k < j + 3 && k < s.len() && (b'0'..=b'7').contains(&s[k]) {
                                v = v * 8 + (s[k] - b'0') as u32;
                                k += 1;
                            }
                            o.push((v & 255) as u8);
                            j = k;
                            continue;
                        }
                        b'\r' => {
                            if j + 1 < s.len() && s[j + 1] == b'\n' {
                                j += 1;
                            }
                        }
                        b'\n' => {}
                        _ => o.push(e),
                    }
                    j += 1;
                }
                b'\r' => {
                    o.push(b'\n');
                    j += 1;
                    if j < s.len() && s[j] == b'\n' {
                        j += 1;
                    }
                }
                b'(' => {
                    depth += 1;
                    o.push(c);
                    j += 1;
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        self.i = j + 1;
                        return Cow::Owned(o);
                    }
                    o.push(c);
                    j += 1;
                }
                _ => {
                    o.push(c);
                    j += 1;
                }
            }
        }
        self.i = s.len();
        Cow::Owned(o)
    }

    fn hex(&mut self) -> Cow<'a, [u8]> {
        // self.i is just past '<'
        let s = self.s;
        let mut o = Vec::new();
        let mut hi: Option<u8> = None;
        let mut j = self.i;
        while j < s.len() && s[j] != b'>' {
            if let Some(v) = hexv(s[j]) {
                match hi {
                    None => hi = Some(v),
                    Some(h) => {
                        o.push(h << 4 | v);
                        hi = None;
                    }
                }
            }
            j += 1;
        }
        if let Some(h) = hi {
            o.push(h << 4);
        }
        self.i = (j + 1).min(s.len());
        Cow::Owned(o)
    }

    fn name(&mut self) -> Cow<'a, [u8]> {
        let s = self.s;
        let start = self.i;
        let mut j = start;
        let mut esc = false;
        while j < s.len() && !is_ws(s[j]) && !is_delim(s[j]) {
            esc |= s[j] == b'#';
            j += 1;
        }
        self.i = j;
        let raw = &s[start..j];
        if !esc {
            return Cow::Borrowed(raw);
        }
        let mut o = Vec::with_capacity(raw.len());
        let mut k = 0;
        while k < raw.len() {
            if raw[k] == b'#' && k + 2 < raw.len() {
                if let (Some(a), Some(b)) = (hexv(raw[k + 1]), hexv(raw[k + 2])) {
                    o.push(a << 4 | b);
                    k += 3;
                    continue;
                }
            }
            o.push(raw[k]);
            k += 1;
        }
        Cow::Owned(o)
    }

    /// Skips an inline image: self.i is just past `BI`. Reads the dictionary
    /// up to `ID`; when the image is unfiltered and its size is known, the
    /// data length is computed, otherwise `EI` is searched for between white
    /// space (or at the very end).
    fn inline_image(&mut self) -> (u32, u32) {
        let s = self.s;
        let (mut w, mut h, mut bpc, mut ncomp, mut filtered, mut mask) =
            (0usize, 0usize, 8usize, 1usize, false, false);
        let mut key: Option<Vec<u8>> = None;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 4096 {
                self.i = s.len();
                return (w as u32, h as u32);
            }
            let Some(t) = self.next_raw() else {
                return (w as u32, h as u32);
            };
            match t {
                Tok::Op(b"ID") => break,
                Tok::Name(n) => {
                    if let Some(k) = key.take() {
                        match (&k[..], &n[..]) {
                            (b"CS" | b"ColorSpace", b"RGB" | b"DeviceRGB") => ncomp = 3,
                            (b"CS" | b"ColorSpace", b"CMYK" | b"DeviceCMYK") => ncomp = 4,
                            (b"CS" | b"ColorSpace", _) => {}
                            (b"F" | b"Filter", _) => filtered = true,
                            _ => {}
                        }
                    } else {
                        key = Some(n.into_owned());
                    }
                }
                Tok::Num(v) => {
                    if let Some(k) = key.take() {
                        let v = if v.is_finite() && v > 0.0 && v < 1e6 {
                            v as usize
                        } else {
                            0
                        };
                        match &k[..] {
                            b"W" | b"Width" => w = v,
                            b"H" | b"Height" => h = v,
                            b"BPC" | b"BitsPerComponent" => bpc = v,
                            _ => {}
                        }
                    }
                }
                Tok::Op(b"true") => {
                    if let Some(k) = key.take() {
                        if &k[..] == b"IM" || &k[..] == b"ImageMask" {
                            mask = true;
                        }
                    }
                }
                Tok::ArrOpen => {
                    // an array value (filters, decode): mark filters, skip the rest
                    if let Some(k) = key.take() {
                        if &k[..] == b"F" || &k[..] == b"Filter" {
                            filtered = true;
                        }
                    }
                    let mut d = 1;
                    while d > 0 {
                        match self.next_raw() {
                            Some(Tok::ArrOpen) => d += 1,
                            Some(Tok::ArrClose) => d -= 1,
                            None => return (w as u32, h as u32),
                            _ => {}
                        }
                    }
                }
                _ => {
                    key = None;
                }
            }
        }
        // one white-space byte after ID
        if self.i < s.len() && is_ws(s[self.i]) {
            self.i += 1;
        }
        let start = self.i;
        if mask {
            ncomp = 1;
            bpc = 1;
        }
        if !filtered && w > 0 && h > 0 && bpc > 0 && bpc <= 16 {
            let len = (w * ncomp * bpc).div_ceil(8).saturating_mul(h);
            let mut k = start.saturating_add(len);
            if k <= s.len() {
                while k < s.len() && is_ws(s[k]) {
                    k += 1;
                }
                if s[k..].starts_with(b"EI")
                    && (k + 2 >= s.len() || is_ws(s[k + 2]) || is_delim(s[k + 2]))
                {
                    self.i = k + 2;
                    return (w as u32, h as u32);
                }
            }
        }
        let mut k = start;
        while k + 1 < s.len() {
            if s[k] == b'E'
                && s[k + 1] == b'I'
                && (k == start || is_ws(s[k - 1]))
                && (k + 2 >= s.len() || is_ws(s[k + 2]))
            {
                self.i = k + 2;
                return (w as u32, h as u32);
            }
            k += 1;
        }
        self.i = s.len();
        (w as u32, h as u32)
    }

    fn next_raw(&mut self) -> Option<Tok<'a>> {
        let s = self.s;
        loop {
            while self.i < s.len() && is_ws(s[self.i]) {
                self.i += 1;
            }
            if self.i >= s.len() {
                return None;
            }
            let c = s[self.i];
            match c {
                b'%' => {
                    while self.i < s.len() && s[self.i] != b'\r' && s[self.i] != b'\n' {
                        self.i += 1;
                    }
                }
                b'(' => {
                    self.i += 1;
                    return Some(Tok::Str(self.literal()));
                }
                b'<' => {
                    if self.i + 1 < s.len() && s[self.i + 1] == b'<' {
                        self.i += 2;
                        return Some(Tok::DictOpen);
                    }
                    self.i += 1;
                    return Some(Tok::Str(self.hex()));
                }
                b'>' => {
                    self.i += if self.i + 1 < s.len() && s[self.i + 1] == b'>' {
                        2
                    } else {
                        1
                    };
                    return Some(Tok::DictClose);
                }
                b'[' => {
                    self.i += 1;
                    return Some(Tok::ArrOpen);
                }
                b']' => {
                    self.i += 1;
                    return Some(Tok::ArrClose);
                }
                b'{' | b'}' | b')' => {
                    self.i += 1;
                }
                b'/' => {
                    self.i += 1;
                    return Some(Tok::Name(self.name()));
                }
                _ => {
                    let start = self.i;
                    let mut j = start + 1;
                    while j < s.len() && !is_ws(s[j]) && !is_delim(s[j]) {
                        j += 1;
                    }
                    self.i = j;
                    let t = &s[start..j];
                    if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' {
                        if let Some(v) = parse_num(t) {
                            return Some(Tok::Num(v));
                        }
                    }
                    return Some(Tok::Op(t));
                }
            }
        }
    }
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Tok<'a>;

    fn next(&mut self) -> Option<Tok<'a>> {
        let t = self.next_raw()?;
        if t == Tok::Op(b"BI") {
            let (w, h) = self.inline_image();
            return Some(Tok::InlineImage(w, h));
        }
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn toks(s: &[u8]) -> Vec<Tok<'_>> {
        Lexer::new(s).collect()
    }

    #[test]
    fn strings() {
        assert_eq!(
            toks(b"(a\\(b\\)c)"),
            vec![Tok::Str(Cow::Owned(b"a(b)c".to_vec()))]
        );
        assert_eq!(toks(b"(a(b)c)"), vec![Tok::Str(Cow::Borrowed(b"a(b)c"))]);
        assert_eq!(
            toks(b"(\\101\\7\\0012)"),
            vec![Tok::Str(Cow::Owned(b"A\x07\x012".to_vec()))]
        );
        assert_eq!(
            toks(b"(a\\\r\nb\r\nc\rd)"),
            vec![Tok::Str(Cow::Owned(b"ab\nc\nd".to_vec()))]
        );
        assert_eq!(
            toks(b"<4142 4>"),
            vec![Tok::Str(Cow::Owned(b"AB@".to_vec()))]
        );
        assert_eq!(
            toks(b"/A#20B"),
            vec![Tok::Name(Cow::Owned(b"A B".to_vec()))]
        );
        assert_eq!(
            toks(b"[1 -.5 +2.]TJ % c\n"),
            vec![
                Tok::ArrOpen,
                Tok::Num(1.0),
                Tok::Num(-0.5),
                Tok::Num(2.0),
                Tok::ArrClose,
                Tok::Op(b"TJ")
            ]
        );
        assert_eq!(toks(b"--5 1.2.3"), vec![Tok::Num(-5.0), Tok::Num(1.2)]);
    }

    #[test]
    fn inline_images() {
        let t = toks(b"q BI /W 2 /H 2 /BPC 8 /CS /G ID \x00 EI\nEI Q");
        assert_eq!(
            t,
            vec![Tok::Op(b"q"), Tok::InlineImage(2, 2), Tok::Op(b"Q")]
        );
        let t = toks(b"BI /W 4 /H 1 /F /AHx ID 00ff00ff> EI Tj");
        assert_eq!(t, vec![Tok::InlineImage(4, 1), Tok::Op(b"Tj")]);
    }
}
