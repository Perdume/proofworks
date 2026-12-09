//! Go's `net/mail.ParseAddress` (Go 1.24): a port of `addrParser`, including
//! the RFC 2047 decoding of display-name words that can make a parse fail
//! (`mime.WordDecoder` without a charset reader). The input is a Go string:
//! bytes, decoded as UTF-8 where the parser decodes runes.
use alloc::string::String;
use alloc::vec::Vec;

struct P<'a> {
    s: &'a [u8],
}

type R<T> = Result<T, ()>;

/// `utf8.DecodeRuneInString`: (rune, size); (0xFFFD, 1) for an invalid
/// sequence, (0, 0) for an empty input.
fn decode_rune(s: &[u8]) -> (u32, usize) {
    if s.is_empty() {
        return (0, 0);
    }
    let n = match s[0] {
        0x00..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return (0xFFFD, 1),
    };
    match s.get(..n).and_then(|t| core::str::from_utf8(t).ok()) {
        Some(t) => (t.chars().next().unwrap() as u32, n),
        None => (0xFFFD, 1),
    }
}

/// An invalid UTF-8 sequence (Go: `size == 1 && r == utf8.RuneError`).
fn invalid(r: u32, size: usize) -> bool {
    size == 1 && r == 0xFFFD
}

fn is_vchar(r: u32) -> bool {
    (u32::from(b'!')..=u32::from(b'~')).contains(&r) || r >= 0x80
}
fn is_atext(r: u32, dot: bool) -> bool {
    if r == u32::from(b'.') {
        return dot;
    }
    if r < 0x80 && b"()<>[]:;@\\,\"".contains(&(r as u8)) {
        return false;
    }
    is_vchar(r)
}
fn is_qtext(r: u32) -> bool {
    r != u32::from(b'\\') && r != u32::from(b'"') && is_vchar(r)
}
fn is_wsp(r: u32) -> bool {
    r == u32::from(b' ') || r == u32::from(b'\t')
}
fn is_dtext(r: u32) -> bool {
    r != u32::from(b'[') && r != u32::from(b']') && r != u32::from(b'\\') && is_vchar(r)
}

impl<'a> P<'a> {
    fn empty(&self) -> bool {
        self.s.is_empty()
    }
    fn peek(&self) -> u8 {
        self.s[0]
    }
    fn consume(&mut self, c: u8) -> bool {
        if self.empty() || self.peek() != c {
            return false;
        }
        self.s = &self.s[1..];
        true
    }
    fn skip_space(&mut self) {
        while let Some(&c) = self.s.first() {
            if c == b' ' || c == b'\t' {
                self.s = &self.s[1..];
            } else {
                break;
            }
        }
    }
    fn skip_cfws(&mut self) -> bool {
        self.skip_space();
        loop {
            if !self.consume(b'(') {
                break;
            }
            if self.consume_comment().is_none() {
                return false;
            }
            self.skip_space();
        }
        true
    }
    fn consume_comment(&mut self) -> Option<Vec<u8>> {
        let mut depth = 1;
        let mut comment = Vec::new();
        loop {
            if self.empty() || depth == 0 {
                break;
            }
            if self.peek() == b'\\' && self.s.len() > 1 {
                self.s = &self.s[1..];
            } else if self.peek() == b'(' {
                depth += 1;
            } else if self.peek() == b')' {
                depth -= 1;
            }
            if depth > 0 {
                comment.push(self.s[0]);
            }
            self.s = &self.s[1..];
        }
        if depth == 0 { Some(comment) } else { None }
    }

    fn parse_single_address(&mut self) -> R<Vec<u8>> {
        let addrs = self.parse_address(true)?;
        if !self.skip_cfws() {
            return Err(());
        }
        if !self.empty() {
            return Err(());
        }
        if addrs.len() != 1 {
            return Err(());
        }
        Ok(addrs.into_iter().next().unwrap())
    }

    fn parse_address(&mut self, handle_group: bool) -> R<Vec<Vec<u8>>> {
        self.skip_space();
        if self.empty() {
            return Err(());
        }
        if let Ok(spec) = self.consume_addr_spec() {
            self.skip_space();
            if !self.empty() && self.peek() == b'(' {
                self.consume_display_name_comment()?;
            }
            return Ok(alloc::vec![spec]);
        }
        if self.peek() != b'<' {
            self.consume_phrase()?;
        }
        self.skip_space();
        if handle_group && self.consume(b':') {
            return self.consume_group_list();
        }
        if !self.consume(b'<') {
            return Err(());
        }
        let spec = self.consume_addr_spec()?;
        if !self.consume(b'>') {
            return Err(());
        }
        Ok(alloc::vec![spec])
    }

    fn consume_group_list(&mut self) -> R<Vec<Vec<u8>>> {
        let mut group = Vec::new();
        self.skip_space();
        if self.consume(b';') {
            if !self.skip_cfws() {
                return Err(());
            }
            return Ok(group);
        }
        loop {
            self.skip_space();
            let addrs = self.parse_address(false)?;
            group.extend(addrs);
            if !self.skip_cfws() {
                return Err(());
            }
            if self.consume(b';') {
                if !self.skip_cfws() {
                    return Err(());
                }
                break;
            }
            if !self.consume(b',') {
                return Err(());
            }
        }
        Ok(group)
    }

    fn consume_addr_spec(&mut self) -> R<Vec<u8>> {
        let orig = self.s;
        let r = self.addr_spec_inner();
        if r.is_err() {
            self.s = orig;
        }
        r
    }

    fn addr_spec_inner(&mut self) -> R<Vec<u8>> {
        self.skip_space();
        if self.empty() {
            return Err(());
        }
        let local = if self.peek() == b'"' {
            let l = self.consume_quoted_string()?;
            if l.is_empty() {
                return Err(());
            }
            l
        } else {
            self.consume_atom(true, false)?
        };
        if !self.consume(b'@') {
            return Err(());
        }
        self.skip_space();
        if self.empty() {
            return Err(());
        }
        let domain = if self.peek() == b'[' { self.consume_domain_literal()? } else { self.consume_atom(true, false)? };
        let mut out = local;
        out.push(b'@');
        out.extend_from_slice(&domain);
        Ok(out)
    }

    fn consume_phrase(&mut self) -> R<()> {
        let mut words: Vec<Vec<u8>> = Vec::new();
        let mut err = false;
        loop {
            if !words.is_empty() && !self.skip_cfws() {
                return Err(());
            }
            self.skip_space();
            if self.empty() {
                break;
            }
            let word = if self.peek() == b'"' {
                self.consume_quoted_string()
            } else {
                self.consume_atom(true, true).and_then(|w| match decode_rfc2047_word(&w) {
                    WordResult::CharsetError => Err(()),
                    _ => Ok(w),
                })
            };
            match word {
                Ok(w) => words.push(w),
                Err(()) => {
                    err = true;
                    break;
                }
            }
        }
        if err && words.is_empty() {
            return Err(());
        }
        Ok(())
    }

    fn consume_quoted_string(&mut self) -> R<Vec<u8>> {
        let mut i = 1;
        let mut out = Vec::new();
        let mut escaped = false;
        loop {
            let (r, size) = decode_rune(&self.s[i..]);
            if size == 0 || invalid(r, size) {
                return Err(());
            }
            if escaped {
                if !is_vchar(r) && !is_wsp(r) {
                    return Err(());
                }
                out.extend_from_slice(&self.s[i..i + size]);
                escaped = false;
            } else if is_qtext(r) || is_wsp(r) {
                out.extend_from_slice(&self.s[i..i + size]);
            } else if r == u32::from(b'"') {
                break;
            } else if r == u32::from(b'\\') {
                escaped = true;
            } else {
                return Err(());
            }
            i += size;
        }
        self.s = &self.s[i + 1..];
        Ok(out)
    }

    fn consume_atom(&mut self, dot: bool, permissive: bool) -> R<Vec<u8>> {
        let mut i = 0;
        loop {
            let (r, size) = decode_rune(&self.s[i..]);
            if invalid(r, size) {
                return Err(());
            }
            if size == 0 || !is_atext(r, dot) {
                break;
            }
            i += size;
        }
        if i == 0 {
            return Err(());
        }
        let atom = self.s[..i].to_vec();
        self.s = &self.s[i..];
        if !permissive && (atom.starts_with(b".") || atom.windows(2).any(|w| w == b"..") || atom.ends_with(b".")) {
            return Err(());
        }
        Ok(atom)
    }

    fn consume_domain_literal(&mut self) -> R<Vec<u8>> {
        if !self.consume(b'[') {
            return Err(());
        }
        let mut dtext = Vec::new();
        loop {
            if self.empty() {
                return Err(());
            }
            if self.peek() == b']' {
                break;
            }
            let (r, size) = decode_rune(self.s);
            if invalid(r, size) || !is_dtext(r) {
                return Err(());
            }
            dtext.extend_from_slice(&self.s[..size]);
            self.s = &self.s[size..];
        }
        if !self.consume(b']') {
            return Err(());
        }
        let text = core::str::from_utf8(&dtext).map_err(|_| ())?;
        if !crate::ip::go_parse_ip(text) {
            return Err(());
        }
        let mut out = alloc::vec![b'['];
        out.extend_from_slice(&dtext);
        out.push(b']');
        Ok(out)
    }

    fn consume_display_name_comment(&mut self) -> R<()> {
        if !self.consume(b'(') {
            return Err(());
        }
        let comment = self.consume_comment().ok_or(())?;
        for word in comment.split(|&b| b == b' ' || b == b'\t').filter(|w| !w.is_empty()) {
            if let WordResult::CharsetError = decode_rfc2047_word(word) {
                return Err(());
            }
        }
        Ok(())
    }
}

enum WordResult {
    NotEncoded,
    Decoded,
    CharsetError,
}

/// `mime.WordDecoder.Decode` with the net/mail charset reader: only whether the
/// word decodes, and whether it failed on its charset.
fn decode_rfc2047_word(w: &[u8]) -> WordResult {
    if w.len() < 8 || !w.starts_with(b"=?") || !w.ends_with(b"?=") || w.iter().filter(|&&b| b == b'?').count() != 4 {
        return WordResult::NotEncoded;
    }
    let inner = &w[2..w.len() - 2];
    let q1 = inner.iter().position(|&b| b == b'?').unwrap();
    let charset = &inner[..q1];
    if charset.is_empty() {
        return WordResult::NotEncoded;
    }
    let rest = &inner[q1 + 1..];
    let q2 = rest.iter().position(|&b| b == b'?').unwrap();
    let encoding = &rest[..q2];
    let text = &rest[q2 + 1..];
    if encoding.len() != 1 {
        return WordResult::NotEncoded;
    }
    let ok = match encoding[0] {
        b'B' | b'b' => base64_std_valid(text),
        b'Q' | b'q' => q_valid(text),
        _ => false,
    };
    if !ok {
        return WordResult::NotEncoded;
    }
    if charset.eq_ignore_ascii_case(b"utf-8")
        || charset.eq_ignore_ascii_case(b"iso-8859-1")
        || charset.eq_ignore_ascii_case(b"us-ascii")
    {
        WordResult::Decoded
    } else {
        WordResult::CharsetError
    }
}

fn q_valid(s: &[u8]) -> bool {
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'=' {
            if i + 2 >= s.len() {
                return false;
            }
            let hex = |b: u8| b.is_ascii_digit() || (b'A'..=b'F').contains(&b) || (b'a'..=b'f').contains(&b);
            if !hex(s[i + 1]) || !hex(s[i + 2]) {
                return false;
            }
            i += 2;
        } else if !(c == b'_' || (b' '..=b'~').contains(&c) || c == b'\n' || c == b'\r' || c == b'\t') {
            return false;
        }
        i += 1;
    }
    true
}

/// `base64.StdEncoding.DecodeString` succeeds (CR and LF are skipped).
fn base64_std_valid(s: &[u8]) -> bool {
    let v: Vec<u8> = s.iter().copied().filter(|&b| b != b'\r' && b != b'\n').collect();
    let alpha = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/';
    // Go decodes in quanta of 4; padding only at the end of the final quantum.
    let mut i = 0;
    while i < v.len() {
        let q = &v[i..(i + 4).min(v.len())];
        if q.len() < 4 {
            // unpadded tail: always an error for StdEncoding (padding required),
            // except that it must still be checked character by character first
            return false;
        }
        let pad = q.iter().rev().take_while(|&&b| b == b'=').count();
        if pad > 2 || !q[..4 - pad].iter().all(|&b| alpha(b)) {
            return false;
        }
        if pad > 0 && i + 4 != v.len() {
            return false;
        }
        i += 4;
    }
    true
}

/// `mail.ParseAddress(s)`: `Address.Address`, or `None` on error.
pub fn parse_address(s: &str) -> Option<String> {
    let mut p = P { s: s.as_bytes() };
    let a = p.parse_single_address().ok()?;
    String::from_utf8(a).ok()
}
