//! Small character and line helpers shared by the rules.

use alloc::vec::Vec;

/// A precomposed Hangul syllable (가..힣).
pub fn is_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// Any Hangul letter: syllables and compatibility jamo.
pub fn is_hangul(c: char) -> bool {
    is_syllable(c)
        || ('\u{3131}'..='\u{318E}').contains(&c)
        || ('\u{1100}'..='\u{11FF}').contains(&c)
}

/// Final consonant index of a syllable (0 = none, 4 = ㄴ, 8 = ㄹ).
pub fn jong(c: char) -> u32 {
    if is_syllable(c) {
        (c as u32 - 0xAC00) % 28
    } else {
        0
    }
}

/// Builds a syllable from choseong, jungseong (Unicode order) and no final.
pub fn syllable(cho: u32, jung: u32) -> char {
    char::from_u32(0xAC00 + (cho * 21 + jung) * 28).unwrap_or('?')
}

/// Horizontal white space inside a line: space, tab, ideographic space, NBSP.
pub fn is_hspace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{3000}' | '\u{a0}')
}

pub fn prev_char(t: &str, i: usize) -> Option<char> {
    t[..i].chars().next_back()
}

pub fn next_char(t: &str, i: usize) -> Option<char> {
    t[i..].chars().next()
}

/// Number of ASCII digits starting at `i`.
pub fn digits_at(b: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    j - i
}

/// Parses `len` ASCII digits at `i` (at most 18).
pub fn num(b: &[u8], i: usize, len: usize) -> u64 {
    let mut v = 0u64;
    for &d in &b[i..i + len] {
        v = v * 10 + u64::from(d - b'0');
    }
    v
}

/// Skips `' '` (only the ASCII space) up to `max` times; returns the new index.
pub fn skip_spaces(b: &[u8], mut i: usize, max: usize) -> usize {
    let mut n = 0;
    while i < b.len() && b[i] == b' ' && n < max {
        i += 1;
        n += 1;
    }
    i
}

/// Skips horizontal white space of any kind; returns the new index.
pub fn skip_hspace(t: &str, mut i: usize) -> usize {
    while let Some(c) = next_char(t, i) {
        if !is_hspace(c) {
            break;
        }
        i += c.len_utf8();
    }
    i
}

/// Moves back over horizontal white space; returns the new index.
pub fn back_hspace(t: &str, mut i: usize) -> usize {
    while let Some(c) = prev_char(t, i) {
        if !is_hspace(c) {
            break;
        }
        i -= c.len_utf8();
    }
    i
}

/// One line of the text: `start..end` excludes the line break (`\n` or `\r\n`).
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub start: usize,
    pub end: usize,
}

pub fn lines(t: &str) -> Vec<Line> {
    let mut v = Vec::new();
    let mut start = 0;
    let b = t.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' {
            let end = if i > start && b[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            v.push(Line { start, end });
            start = i + 1;
        }
    }
    let mut end = b.len();
    if end > start && b[end - 1] == b'\r' {
        end -= 1;
    }
    v.push(Line { start, end });
    v
}

impl Line {
    pub fn text<'a>(&self, t: &'a str) -> &'a str {
        &t[self.start..self.end]
    }
    /// First byte after leading horizontal white space.
    pub fn content_start(&self, t: &str) -> usize {
        skip_hspace(&t[..self.end], self.start)
    }
    /// End of the line without trailing horizontal white space.
    pub fn content_end(&self, t: &str) -> usize {
        let s = back_hspace(&t[..self.end], self.end);
        if s < self.start { self.start } else { s }
    }
    pub fn is_blank(&self, t: &str) -> bool {
        self.content_start(t) >= self.end
    }
}

/// The line that holds byte `i` (binary search over `lines`).
pub fn line_of(lines: &[Line], i: usize) -> usize {
    match lines.binary_search_by(|l| l.start.cmp(&i)) {
        Ok(k) => k,
        Err(k) => k.saturating_sub(1),
    }
}

/// Groups digits by three with commas: 113560 -> "113,560".
pub fn commas(n: u64) -> alloc::string::String {
    let s = alloc::format!("{n}");
    let mut out = alloc::string::String::with_capacity(s.len() + s.len() / 3);
    let first = s.len() % 3;
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (k + 3 - first) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Hangul characters that can start a particle or ending right after a noun.
pub fn particle_start(c: char) -> bool {
    matches!(
        c,
        '은' | '는'
            | '이'
            | '가'
            | '을'
            | '를'
            | '의'
            | '에'
            | '으'
            | '로'
            | '과'
            | '와'
            | '도'
            | '만'
            | '부'
            | '까'
            | '께'
            | '나'
            | '며'
            | '랑'
            | '보'
            | '처'
            | '씩'
            | '조'
            | '마'
            | '뿐'
            | '라'
            | '야'
            | '여'
            | '입'
            | '인'
            | '일'
            | '임'
    )
}
