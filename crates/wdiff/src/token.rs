//! Tokens of a Korean document: eojeol pieces (letters with their particles), numbers with
//! their thousands separators and decimal point, brackets, single symbols, and paragraph
//! breaks. White space between tokens is not a token: it is the gap the hunk builder compares.

use alloc::vec::Vec;
use core::ops::Range;

/// What a token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// A run of letters (Hangul, Latin, Hanja, ...) with combining marks: `부가세`, `을에게`.
    /// Particles stay on the word they follow.
    Word,
    /// Digits with `,` thousands groups and one decimal part: `9,400,000`, `3.5`, `２０２６`.
    /// A dotted date `2026.12.9` is three numbers and two dots.
    Number,
    /// An opening bracket or quote: `(`, `「`, `“`, ...
    Open,
    /// A closing bracket or quote.
    Close,
    /// Any other single character: `.`, `,`, `%`, `~`, `①`, `₩`, ...
    Symbol,
    /// The white space between two paragraphs (a line break; a blank line when line breaks are
    /// ignored).
    Para,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    pub start: u32,
    pub end: u32,
    pub kind: TokenKind,
    /// Interned comparison key; [`PARA_KEY`] for every paragraph break.
    pub key: u32,
}

impl Token {
    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

pub(crate) const PARA_KEY: u32 = 0;

/// White space, including the full-width space and the invisible zero-width space, word joiner
/// and byte order mark that copy and paste leaves in documents.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}')
}

pub(crate) fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// ASCII or full-width digit.
pub(crate) fn digit_value(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '０'..='９' => Some((c as u32 - '０' as u32) as u8),
        _ => None,
    }
}

/// Combining marks, joiners and variation selectors: they stay with the character before them.
fn is_joiner(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
        | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0x200C..=0x200D | 0xE0100..=0xE01EF | 0x1F3FB..=0x1F3FF)
}

/// Circled, parenthesized and dotted numbers and letters: the item and paragraph markers of
/// Korean documents (`①`, `⑴`, `㉠`, `㉮`). Each is a token of its own.
pub(crate) fn is_enclosed(c: char) -> bool {
    matches!(c as u32, 0x2460..=0x24FF | 0x2776..=0x2793 | 0x3200..=0x321E | 0x3251..=0x327F | 0x32B1..=0x32BF)
}

fn is_letter(c: char) -> bool {
    if is_enclosed(c) || digit_value(c).is_some() {
        return false;
    }
    c.is_alphabetic() || c.is_numeric()
}

pub(crate) fn is_open(c: char) -> bool {
    matches!(
        c,
        '(' | '['
            | '{'
            | '<'
            | '（'
            | '［'
            | '｛'
            | '＜'
            | '〈'
            | '《'
            | '「'
            | '『'
            | '【'
            | '〔'
            | '〖'
            | '〘'
            | '〚'
            | '“'
            | '‘'
            | '«'
            | '‹'
    )
}

pub(crate) fn is_close(c: char) -> bool {
    matches!(
        c,
        ')' | ']'
            | '}'
            | '>'
            | '）'
            | '］'
            | '｝'
            | '＞'
            | '〉'
            | '》'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〗'
            | '〙'
            | '〛'
            | '”'
            | '’'
            | '»'
            | '›'
            | '"'
            | '\''
            | '＂'
            | '＇'
    )
}

fn char_at(s: &str, i: usize) -> Option<char> {
    s[i..].chars().next()
}

/// Byte length of the digit at `i`, if there is one.
fn digit_len(s: &str, i: usize) -> Option<usize> {
    let c = char_at(s, i)?;
    digit_value(c).map(|_| c.len_utf8())
}

fn skip_digits(s: &str, mut i: usize) -> usize {
    while let Some(l) = digit_len(s, i) {
        i += l;
    }
    i
}

/// End of the number that starts at `i` (a digit).
fn scan_number(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    let mut j = skip_digits(s, i);
    // Thousands groups: `,` and exactly three digits, then no further digit.
    while j < b.len() && b[j] == b',' {
        let mut k = j + 1;
        let mut n = 0;
        while n < 3 {
            match digit_len(s, k) {
                Some(l) => {
                    k += l;
                    n += 1;
                }
                None => break,
            }
        }
        if n == 3 && digit_len(s, k).is_none() {
            j = k;
        } else {
            break;
        }
    }
    // One decimal part, unless another `.digit` follows or `digit.` precedes (a dotted date or a
    // section number: `2026.12.9` is three numbers).
    if j < b.len() && b[j] == b'.' && digit_len(s, j + 1).is_some() {
        let k = skip_digits(s, j + 1);
        let after = k < b.len() && b[k] == b'.' && digit_len(s, k + 1).is_some();
        let before = i >= 1 && b[i - 1] == b'.' && s[..i - 1].chars().next_back().and_then(digit_value).is_some();
        let dotted = after || before;
        if !dotted {
            j = k;
        }
    }
    j
}

fn skip_joiners(s: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(s, i) {
        if !is_joiner(c) {
            break;
        }
        i += c.len_utf8();
    }
    i
}

/// Tokens of `text` without keys (kind and byte range).
pub(crate) fn scan(text: &str, ignore_line_breaks: bool) -> Vec<(u32, u32, TokenKind)> {
    let s = text;
    let mut out: Vec<(u32, u32, TokenKind)> = Vec::with_capacity(s.len() / 3 + 1);
    let mut i = 0;
    let need = if ignore_line_breaks { 2 } else { 1 };
    while i < s.len() {
        let c = char_at(s, i).unwrap_or(' ');
        if is_space(c) {
            let start = i;
            let mut breaks = 0;
            let mut prev_cr = false;
            while let Some(c) = char_at(s, i) {
                if !is_space(c) {
                    break;
                }
                if is_line_break(c) && !(c == '\n' && prev_cr) {
                    breaks += 1;
                }
                prev_cr = c == '\r';
                i += c.len_utf8();
            }
            if breaks >= need && !out.is_empty() && i < s.len() {
                out.push((start as u32, i as u32, TokenKind::Para));
            }
            continue;
        }
        let start = i;
        let kind;
        if digit_value(c).is_some() {
            i = scan_number(s, i);
            let j = skip_joiners(s, i);
            // A keycap or a digit with a mark is not a plain number.
            kind = if j > i { TokenKind::Word } else { TokenKind::Number };
            i = j;
        } else if is_letter(c) || is_joiner(c) {
            i += c.len_utf8();
            while let Some(c) = char_at(s, i) {
                if !(is_letter(c) || is_joiner(c)) {
                    break;
                }
                i += c.len_utf8();
            }
            kind = TokenKind::Word;
        } else {
            i = skip_joiners(s, i + c.len_utf8());
            kind = if is_open(c) {
                TokenKind::Open
            } else if is_close(c) {
                TokenKind::Close
            } else {
                TokenKind::Symbol
            };
        }
        out.push((start as u32, i as u32, kind));
    }
    out
}

/// Full-width ASCII to ASCII.
pub(crate) fn fold_width(c: char) -> char {
    match c as u32 {
        0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// Appends `c` to `out`, composing conjoining Hangul jamo into syllables (the Hangul part of
/// Unicode canonical composition, which is all a Korean document needs to compare text saved
/// as NFD, as macOS does, with NFC text).
pub(crate) fn push_composed(out: &mut alloc::string::String, c: char) {
    let u = c as u32;
    if let Some(last) = out.chars().next_back() {
        let l = last as u32;
        let len = last.len_utf8();
        if (0x1100..=0x1112).contains(&l) && (0x1161..=0x1175).contains(&u) {
            let s = 0xAC00 + ((l - 0x1100) * 21 + (u - 0x1161)) * 28;
            out.truncate(out.len() - len);
            out.push(char::from_u32(s).unwrap_or(c));
            return;
        }
        if (0xAC00..=0xD7A3).contains(&l) && (l - 0xAC00) % 28 == 0 && (0x11A8..=0x11C2).contains(&u) {
            out.truncate(out.len() - len);
            out.push(char::from_u32(l + (u - 0x11A7)).unwrap_or(c));
            return;
        }
    }
    out.push(c);
}

/// The comparison key of a token: numbers by value (`1,000` = `1000` = `1000.0` = `01000`),
/// everything else with full-width letters folded and Hangul jamo composed.
pub(crate) fn key_text(text: &str, kind: TokenKind, out: &mut alloc::string::String) {
    out.clear();
    match kind {
        TokenKind::Number => {
            out.push('#');
            let (int, frac) = match text.find('.') {
                Some(p) => (&text[..p], &text[p + 1..]),
                None => (text, ""),
            };
            let mut seen = false;
            for c in int.chars() {
                if let Some(d) = digit_value(c) {
                    if d != 0 || seen {
                        seen = true;
                        out.push((b'0' + d) as char);
                    }
                }
            }
            if !seen {
                out.push('0');
            }
            let mut f = alloc::string::String::new();
            for c in frac.chars() {
                if let Some(d) = digit_value(c) {
                    f.push((b'0' + d) as char);
                }
            }
            let f = f.trim_end_matches('0');
            if !f.is_empty() {
                out.push('.');
                out.push_str(f);
            }
        }
        _ => {
            out.push(match kind {
                TokenKind::Word => 'w',
                _ => 's',
            });
            for c in text.chars() {
                push_composed(out, fold_width(c));
            }
        }
    }
}

/// String interner: equal keys get equal ids, ids are dense from 0.
pub(crate) struct Interner {
    slots: Vec<u32>,
    spans: Vec<(u32, u32)>,
    hashes: Vec<u64>,
    bytes: Vec<u8>,
}

fn hash_bytes(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h ^ (h >> 29)
}

impl Interner {
    pub fn new() -> Interner {
        Interner { slots: alloc::vec![0; 64], spans: Vec::new(), hashes: Vec::new(), bytes: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn intern(&mut self, key: &[u8]) -> u32 {
        let h = hash_bytes(key);
        let mask = self.slots.len() - 1;
        let mut p = (h as usize) & mask;
        loop {
            let s = self.slots[p];
            if s == 0 {
                break;
            }
            let id = (s - 1) as usize;
            if self.hashes[id] == h {
                let (o, l) = self.spans[id];
                if &self.bytes[o as usize..(o + l) as usize] == key {
                    return id as u32;
                }
            }
            p = (p + 1) & mask;
        }
        let id = self.spans.len() as u32;
        self.spans.push((self.bytes.len() as u32, key.len() as u32));
        self.hashes.push(h);
        self.bytes.extend_from_slice(key);
        self.slots[p] = id + 1;
        if self.spans.len() * 2 > self.slots.len() {
            self.grow();
        }
        id
    }

    fn grow(&mut self) {
        let n = self.slots.len() * 2;
        let mut slots = alloc::vec![0u32; n];
        let mask = n - 1;
        for (id, &h) in self.hashes.iter().enumerate() {
            let mut p = (h as usize) & mask;
            while slots[p] != 0 {
                p = (p + 1) & mask;
            }
            slots[p] = id as u32 + 1;
        }
        self.slots = slots;
    }
}

/// Tokens of `text` with keys from `interner` (shared by both documents).
pub(crate) fn tokenize(text: &str, ignore_line_breaks: bool, interner: &mut Interner) -> Vec<Token> {
    if interner.len() == 0 {
        interner.intern(b"\x00para");
    }
    let mut buf = alloc::string::String::new();
    scan(text, ignore_line_breaks)
        .into_iter()
        .map(|(start, end, kind)| {
            let key = if kind == TokenKind::Para {
                PARA_KEY
            } else {
                key_text(&text[start as usize..end as usize], kind, &mut buf);
                interner.intern(buf.as_bytes())
            };
            Token { start, end, kind, key }
        })
        .collect()
}

/// The tokens of `text`: byte range and kind. Paragraph breaks are line breaks, or blank lines
/// when `ignore_line_breaks`. White space between tokens is not a token.
pub fn tokens(text: &str, ignore_line_breaks: bool) -> Vec<(Range<usize>, TokenKind)> {
    scan(text, ignore_line_breaks).into_iter().map(|(s, e, k)| (s as usize..e as usize, k)).collect()
}

/// Number of characters that are not white space.
pub(crate) fn visible_chars(s: &str) -> usize {
    s.chars().filter(|&c| !is_space(c)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn toks(s: &str) -> Vec<(&str, TokenKind)> {
        tokens(s, false).into_iter().map(|(r, k)| (&s[r], k)).collect()
    }

    #[test]
    fn korean_tokens() {
        use TokenKind::*;
        assert_eq!(
            toks("금 9,400,000원(부가세 별도)을"),
            [
                ("금", Word),
                ("9,400,000", Number),
                ("원", Word),
                ("(", Open),
                ("부가세", Word),
                ("별도", Word),
                (")", Close),
                ("을", Word)
            ]
        );
        assert_eq!(
            toks("2026.12.9."),
            [("2026", Number), (".", Symbol), ("12", Number), (".", Symbol), ("9", Number), (".", Symbol)]
        );
        assert_eq!(toks("3.5%"), [("3.5", Number), ("%", Symbol)]);
        assert_eq!(toks("1,2,3"), [("1", Number), (",", Symbol), ("2", Number), (",", Symbol), ("3", Number)]);
        assert_eq!(toks("①제5조"), [("①", Symbol), ("제", Word), ("5", Number), ("조", Word)]);
        assert_eq!(toks("가\r\n\r\n나"), [("가", Word), ("\r\n\r\n", Para), ("나", Word)]);
        assert_eq!(tokens("가\n나", true).len(), 2);
        assert_eq!(tokens("가\n\n나", true).len(), 3);
        assert!(toks("  가  ").len() == 1);
    }

    #[test]
    fn keys() {
        let mut s = String::new();
        let mut k = |t: &str, kind| {
            key_text(t, kind, &mut s);
            s.clone()
        };
        assert_eq!(k("1,000,000", TokenKind::Number), k("1000000", TokenKind::Number));
        assert_eq!(k("０５", TokenKind::Number), k("5", TokenKind::Number));
        assert_eq!(k("3.50", TokenKind::Number), k("3.5", TokenKind::Number));
        assert_eq!(k("3.0", TokenKind::Number), "#3");
        assert_ne!(k("3.05", TokenKind::Number), k("3.5", TokenKind::Number));
        assert_eq!(k("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}", TokenKind::Word), k("한글", TokenKind::Word));
        assert_eq!(k("（", TokenKind::Open), k("(", TokenKind::Open));
    }
}
