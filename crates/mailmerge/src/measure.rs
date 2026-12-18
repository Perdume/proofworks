//! Message size as Korean text-message services count it, and the characters that do not
//! survive the trip.
//!
//! Services count EUC-KR bytes: a Hangul syllable or any other non-ASCII character is 2 bytes,
//! a letter, digit, space or line break 1. Up to 90 bytes goes as a short message (SMS), up
//! to 2,000 bytes as a long one (LMS, with a subject of up to 40 bytes); more cannot go in
//! one message. An emoji makes the send fail, and a character outside CP949 cannot be sent
//! at all. Syllables CP949 adds to KS X 1001 (`똠`, `햏`, `뷁`) go through but some phones and
//! older services show `?` for them.

use hanenc::cp949;

/// Longest short message (SMS), in bytes.
pub const SMS_MAX: usize = 90;
/// Longest long message (LMS), in bytes.
pub const LMS_MAX: usize = 2_000;
/// Longest LMS subject, in bytes.
pub const SUBJECT_MAX: usize = 40;

/// How a text message goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Up to 90 bytes.
    Sms,
    /// 91 to 2,000 bytes.
    Lms,
    /// Over 2,000 bytes: does not fit one message.
    TooLong,
}

impl Kind {
    /// `sms`, `lms`, `too-long`.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Sms => "sms",
            Kind::Lms => "lms",
            Kind::TooLong => "too-long",
        }
    }

    /// `단문(SMS)`, `장문(LMS)`, `너무 긺`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Sms => "단문(SMS)",
            Kind::Lms => "장문(LMS)",
            Kind::TooLong => "너무 긺",
        }
    }

    /// The kind of a message of `bytes` bytes.
    pub fn of(bytes: usize) -> Kind {
        if bytes <= SMS_MAX {
            Kind::Sms
        } else if bytes <= LMS_MAX {
            Kind::Lms
        } else {
            Kind::TooLong
        }
    }
}

/// What [`measure`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    /// EUC-KR bytes (a character CP949 cannot hold counts 2).
    pub bytes: usize,
    /// Characters (Unicode scalar values).
    pub chars: usize,
    /// Emoji, each with what follows it in the same picture (skin tone, joiner, variation
    /// selector), in order of first appearance, without repeats.
    pub emoji: Vec<String>,
    /// Other characters CP949 cannot hold.
    pub unencodable: Vec<String>,
    /// Characters CP949 holds but KS X 1001 does not (`똠`).
    pub non_ksx: Vec<String>,
}

/// Bytes of `text` as a text-message service counts them.
pub fn bytes_of(text: &str) -> usize {
    text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// Whether `c` is part of an emoji (a picture, a flag letter, a skin tone, the joiner or
/// the emoji variation selector). Only characters CP949 cannot hold are asked about.
pub fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x2300..=0x23FF | 0x2190..=0x21FF
        | 0x2900..=0x297F | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x00A9 | 0x00AE | 0x203C | 0x2049
        | 0x2122 | 0x2139 | 0x24C2 | 0x25AA..=0x25FE | 0xFE0F | 0x200D | 0x20E3 | 0xE0020..=0xE007F)
}

fn joins(c: char) -> bool {
    matches!(c as u32, 0xFE0F | 0x200D | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn push_new(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

/// Size and problem characters of `text` (line breaks already `\n`).
pub fn measure(text: &str) -> Measure {
    let mut m = Measure { bytes: bytes_of(text), chars: text.chars().count(), ..Measure::default() };
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_ascii() {
            continue;
        }
        if cp949::can_encode(c) {
            if !cp949::is_ksx1001(c) {
                push_new(&mut m.non_ksx, c.to_string());
            }
            continue;
        }
        if is_emoji(c) {
            let mut pic = c.to_string();
            // a joiner glues the next picture on; keycaps start with an ASCII digit or #
            while let Some(&n) = it.peek() {
                if joins(n) {
                    pic.push(n);
                    it.next();
                    if n == '\u{200D}' {
                        if let Some(&m2) = it.peek() {
                            pic.push(m2);
                            it.next();
                        }
                    }
                } else if (0x1F1E6..=0x1F1FF).contains(&(c as u32))
                    && (0x1F1E6..=0x1F1FF).contains(&(n as u32))
                    && pic.chars().count() == 1
                {
                    pic.push(n);
                    it.next();
                } else {
                    break;
                }
            }
            push_new(&mut m.emoji, pic);
        } else {
            push_new(&mut m.unencodable, c.to_string());
        }
    }
    m
}

/// A look-alike CP949 holds for `pic` (`⭐` → `☆`, `❤️` → `♡`), `""` for an invisible
/// character, or `None`.
pub fn similar(pic: &str) -> Option<String> {
    cp949::similar(pic)
}

/// `text` with every emoji and character CP949 cannot hold replaced by its look-alike, or
/// removed when it has none; the replacements made, as (from, to).
pub fn replace_unsendable(text: &str) -> (String, Vec<(String, String)>) {
    let m = measure(text);
    if m.emoji.is_empty() && m.unencodable.is_empty() {
        return (String::from(text), Vec::new());
    }
    let mut out = String::from(text);
    let mut done = Vec::new();
    let mut all: Vec<&String> = m.emoji.iter().chain(m.unencodable.iter()).collect();
    // longer pictures first, so a joined picture is replaced before its parts
    all.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    for p in all {
        let to = similar(p).unwrap_or_default();
        out = out.replace(p.as_str(), &to);
        done.push((p.clone(), to));
    }
    (out, done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_euc_kr() {
        assert_eq!(bytes_of("abc 123\n"), 8);
        assert_eq!(bytes_of("안녕하세요"), 10);
        assert_eq!(bytes_of("똠"), 2);
        assert_eq!(Kind::of(90), Kind::Sms);
        assert_eq!(Kind::of(91), Kind::Lms);
        assert_eq!(Kind::of(2000), Kind::Lms);
        assert_eq!(Kind::of(2001), Kind::TooLong);
        assert_eq!(Kind::of(bytes_of(&"가".repeat(45))), Kind::Sms);
        assert_eq!(Kind::of(bytes_of(&("가".repeat(45) + "a"))), Kind::Lms);
    }

    #[test]
    fn problem_characters() {
        let m = measure("축하해요🎉 똠과 밥 ❤️ 👍🏽 👨‍👩‍👧 🇰🇷 \u{200B}끝 ☆♡");
        assert_eq!(m.emoji, ["🎉", "❤\u{FE0F}", "👍🏽", "👨\u{200D}👩\u{200D}👧", "🇰🇷"]);
        assert_eq!(m.unencodable, ["\u{200B}"]);
        assert_eq!(m.non_ksx, ["똠"]);
        let (fixed, made) = replace_unsendable("좋아요👍 ⭐ 감사❤️\u{200B}");
        assert!(measure(&fixed).emoji.is_empty() && measure(&fixed).unencodable.is_empty(), "{fixed}");
        assert!(fixed.contains('☆') && fixed.contains('♡'), "{fixed} {made:?}");
    }
}
