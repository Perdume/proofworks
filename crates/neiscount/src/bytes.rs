//! NEIS byte counting and trimming.
//!
//! The official rule, printed under the table of maximum lengths in every edition of the
//! writing guide (2024 high school p.199, 2025 p.258, 2026 p.208; middle and elementary
//! editions alike): "교육정보시스템에서 입력 글자의 단위는 Byte이며, 한글 1자는 3Byte,
//! 영문·숫자 1자는 1Byte, 엔터(Enter)는 1Byte임." That is UTF-8 for Hangul and ASCII, and one
//! byte per line break. The guide says nothing about other characters; [`ByteRules`] counts
//! them as UTF-8 does (2 bytes for U+0080..U+07FF such as `·` U+00B7, 3 for the rest of the
//! BMP, 4 for emoji) and lets a caller match a calculator that counts differently.

/// How many bytes each kind of character costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ByteRules {
    /// One line break: `\r\n`, `\n` or `\r`. The guide: 1. Calculators that count the
    /// `\r\n` a browser sends on submit give 2.
    pub newline: u32,
    /// A character in U+0080..=U+07FF (`·` U+00B7, `×`, `é`, Greek, Cyrillic). UTF-8: 2;
    /// calculators that charge every non-ASCII BMP character 3 bytes give 3.
    pub two_byte: u32,
    /// A character outside the BMP (emoji, rare Hanja). UTF-8: 4; calculators that count
    /// UTF-16 units at 3 bytes each give 6.
    pub astral: u32,
}

impl ByteRules {
    /// The writing guide's rule (Enter = 1 byte) with UTF-8 lengths for the characters the
    /// guide does not name.
    pub const OFFICIAL: ByteRules = ByteRules { newline: 1, two_byte: 2, astral: 4 };

    /// [`ByteRules::OFFICIAL`] with 2 bytes per line break.
    pub const NEWLINE_2: ByteRules = ByteRules { newline: 2, two_byte: 2, astral: 4 };

    /// Bytes of one character that is not part of a line break.
    #[inline]
    pub fn char_bytes(&self, c: char) -> u32 {
        let u = c as u32;
        if u < 0x80 {
            1
        } else if u < 0x800 {
            self.two_byte
        } else if u < 0x10000 {
            3
        } else {
            self.astral
        }
    }
}

impl Default for ByteRules {
    fn default() -> Self {
        ByteRules::OFFICIAL
    }
}

/// The counts of [`count`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Count {
    /// NEIS bytes.
    pub bytes: usize,
    /// Characters (Unicode scalar values), a `\r\n` pair counted once.
    pub chars: usize,
    /// Lines: 0 for empty text, otherwise line breaks + 1.
    pub lines: usize,
    /// Characters whose byte cost the guide does not state: anything but Hangul syllables
    /// (U+AC00..U+D7A3), printable ASCII and line breaks. Tabs, `·`, `※`, full-width
    /// letters, Hanja, emoji and decomposed Hangul (conjoining jamo, as macOS pastes it) are
    /// counted here, so a caller can warn that NEIS may count the text differently.
    pub unspecified: usize,
}

/// Whether the guide states this character's cost (see [`Count::unspecified`]).
#[inline]
pub fn is_specified(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{AC00}'..='\u{D7A3}' | '\n' | '\r')
}

/// Counts `text` the way NEIS does under `rules`.
pub fn count(text: &str, rules: &ByteRules) -> Count {
    let mut n = Count::default();
    let mut chars = text.chars().peekable();
    let mut breaks = 0usize;
    while let Some(c) = chars.next() {
        n.chars += 1;
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                breaks += 1;
                n.bytes += rules.newline as usize;
            }
            '\n' => {
                breaks += 1;
                n.bytes += rules.newline as usize;
            }
            _ => {
                n.bytes += rules.char_bytes(c) as usize;
                if !is_specified(c) {
                    n.unspecified += 1;
                }
            }
        }
    }
    n.lines = if text.is_empty() { 0 } else { breaks + 1 };
    n
}

/// NEIS bytes of `text` under `rules` (the `bytes` of [`count`]).
pub fn bytes(text: &str, rules: &ByteRules) -> usize {
    count(text, rules).bytes
}

/// Where [`trim_to`] cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// The whole text fits.
    Whole,
    /// After the last sentence that fits.
    Sentence,
    /// After the last word that fits (no sentence end fits).
    Word,
    /// After the last character that fits (the first word alone is over the limit).
    Char,
}

impl Boundary {
    /// `whole`, `sentence`, `word` or `char`.
    pub fn as_str(self) -> &'static str {
        match self {
            Boundary::Whole => "whole",
            Boundary::Sentence => "sentence",
            Boundary::Word => "word",
            Boundary::Char => "char",
        }
    }
}

/// A suggested cut of [`trim_to`]: keep `text[..cut]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Trim {
    /// Byte index into the text (a char boundary, never inside `\r\n`).
    pub cut: usize,
    /// NEIS bytes of `text[..cut]`; at most the limit.
    pub kept: usize,
    /// NEIS bytes of the whole text.
    pub total: usize,
    /// What kind of boundary `cut` is.
    pub boundary: Boundary,
    /// The cut after the last sentence end that fits, if any.
    pub sentence: Option<usize>,
    /// The cut after the last word that fits, if any.
    pub word: Option<usize>,
    /// The longest prefix that fits, at any character.
    pub hard: usize,
}

/// Characters that end a sentence. `.` between two ASCII digits (`3.5`) does not.
#[inline]
pub(crate) fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '…' | '．')
}

/// Closing quotes and brackets that stay with the sentence they close.
#[inline]
pub(crate) fn is_closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'' | '”' | '’' | '」' | '』' | '）' | '］' | '〉' | '》')
}

/// Suggests where to cut `text` so it fits in `limit` NEIS bytes: after the last whole
/// sentence that fits, else after the last whole word, else at the last character. Trailing
/// spaces and line breaks are left out of the kept part. Runs in one pass.
pub fn trim_to(text: &str, limit: usize, rules: &ByteRules) -> Trim {
    let s = text.as_bytes();
    let mut used = 0usize;
    let mut hard = 0usize; // end of the longest fitting prefix
    let mut sentence: Option<usize> = None;
    let mut word: Option<usize> = None;
    let mut over = false;
    let mut prev: Option<char> = None;
    // A pending sentence end: after a terminator we keep absorbing closers.
    let mut pending_end: Option<usize> = None;
    let mut i = 0usize;
    let mut total = 0usize;
    while i < s.len() {
        let c = text[i..].chars().next().unwrap_or('\0');
        let mut len = c.len_utf8();
        let cost = if c == '\r' {
            if s.get(i + 1) == Some(&b'\n') {
                len = 2;
            }
            rules.newline as usize
        } else if c == '\n' {
            rules.newline as usize
        } else {
            rules.char_bytes(c) as usize
        };
        total += cost;
        if !over {
            // Sentence and word ends are positions *before* this character.
            if let Some(end) = pending_end {
                if !is_closer(c) {
                    sentence = Some(end);
                    pending_end = None;
                }
            }
            if c.is_whitespace() {
                if let Some(p) = prev {
                    if !p.is_whitespace() {
                        word = Some(i);
                    }
                }
                if c == '\n' || c == '\r' {
                    // A line break ends the line's last sentence even without a period.
                    if let Some(p) = prev {
                        if !p.is_whitespace() {
                            sentence = Some(i);
                        }
                    }
                }
            }
            if used + cost > limit {
                over = true;
                if let Some(end) = pending_end {
                    sentence = Some(end);
                }
            } else {
                used += cost;
                hard = i + len;
                if is_terminator(c) {
                    let next = text[i + len..].chars().next();
                    let decimal = c == '.'
                        && prev.is_some_and(|p| p.is_ascii_digit())
                        && next.is_some_and(|n| n.is_ascii_digit());
                    if !decimal {
                        pending_end = Some(i + len);
                    }
                } else if is_closer(c) {
                    if pending_end.is_some() {
                        pending_end = Some(i + len);
                    }
                } else if !c.is_whitespace() {
                    pending_end = None;
                }
            }
        }
        prev = Some(c);
        i += len;
    }
    if !over {
        let end = trim_end(text, s.len());
        return Trim {
            cut: s.len(),
            kept: total,
            total,
            boundary: Boundary::Whole,
            sentence: Some(end),
            word: Some(end),
            hard: s.len(),
        };
    }
    // If the text ran out right after the hard cut, the pending end is a sentence end too.
    let sentence = sentence.map(|e| trim_end(text, e)).filter(|&e| e > 0);
    let word = word.map(|e| trim_end(text, e)).filter(|&e| e > 0);
    let (cut, boundary) = match (sentence, word) {
        (Some(e), _) => (e, Boundary::Sentence),
        (None, Some(w)) => (w, Boundary::Word),
        (None, None) => (trim_end(text, hard), Boundary::Char),
    };
    Trim { cut, kept: bytes(&text[..cut], rules), total, boundary, sentence, word, hard }
}

/// `end` moved back over trailing whitespace.
fn trim_end(text: &str, end: usize) -> usize {
    text[..end].trim_end().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_rule() {
        let r = ByteRules::OFFICIAL;
        assert_eq!(count("가", &r).bytes, 3);
        assert_eq!(count("a1 ", &r).bytes, 3);
        assert_eq!(count("가\n나", &r), Count { bytes: 7, chars: 3, lines: 2, unspecified: 0 });
        assert_eq!(count("가\r\n나", &r), Count { bytes: 7, chars: 3, lines: 2, unspecified: 0 });
        assert_eq!(count("가\r\n나", &ByteRules::NEWLINE_2).bytes, 8);
        assert_eq!(count("", &r), Count::default());
        assert_eq!(count("·", &r), Count { bytes: 2, chars: 1, lines: 1, unspecified: 1 });
        assert_eq!(count("😀", &r).bytes, 4);
    }

    #[test]
    fn trim_prefers_sentences() {
        let r = ByteRules::OFFICIAL;
        let t = "가나. 다라마바.";
        let x = trim_to(t, 12, &r);
        assert_eq!((x.boundary, &t[..x.cut]), (Boundary::Sentence, "가나."));
        let x = trim_to(t, 100, &r);
        assert_eq!((x.boundary, x.cut), (Boundary::Whole, t.len()));
        let x = trim_to("가나다 라마바", 12, &r);
        assert_eq!((x.boundary, x.cut), (Boundary::Word, "가나다".len()));
        let x = trim_to("가나다라마바", 7, &r);
        assert_eq!((x.boundary, x.cut, x.kept), (Boundary::Char, 6, 6));
        // A decimal point is not a sentence end.
        let x = trim_to("점수는 3.5점 정도임", 10, &r);
        assert_eq!(x.boundary, Boundary::Word);
    }
}
