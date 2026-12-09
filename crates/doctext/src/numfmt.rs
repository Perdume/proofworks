//! List and heading number styles shared by the three formats.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// A number style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fmt {
    Decimal,
    DecimalZero,
    FullWidth,
    UpperRoman,
    LowerRoman,
    /// Latin letters; `sync` repeats one letter (AA, BB) like Word, otherwise AA, AB like ODF.
    UpperLetter {
        sync: bool,
    },
    LowerLetter {
        sync: bool,
    },
    /// 가 나 다 … 하
    Ganada,
    /// ㄱ ㄴ ㄷ … ㅎ
    Chosung,
    /// 일 이 삼 … 십일
    KoreanDigital,
    /// 하나 둘 셋 … 열하나
    KoreanCounting,
    /// 一 二 三 … 十一
    Ideograph,
    CircledDigit,
    CircledGanada,
    CircledChosung,
    CircledUpper,
    CircledLower,
    Ordinal,
    /// A bullet: the label is the level text itself.
    Bullet,
    /// No number.
    None,
}

const GANADA: [char; 14] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하'];
const CHOSUNG: [char; 14] = ['ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];

impl Fmt {
    /// Word `w:numFmt/@w:val`.
    pub fn word(s: &str) -> Fmt {
        match s {
            "decimal" | "decimalHalfWidth" | "arabicAbjad" => Fmt::Decimal,
            "decimalZero" => Fmt::DecimalZero,
            "decimalFullWidth" | "decimalFullWidth2" => Fmt::FullWidth,
            "upperRoman" => Fmt::UpperRoman,
            "lowerRoman" => Fmt::LowerRoman,
            "upperLetter" => Fmt::UpperLetter { sync: true },
            "lowerLetter" => Fmt::LowerLetter { sync: true },
            "ganada" => Fmt::Ganada,
            "chosung" => Fmt::Chosung,
            "koreanDigital" => Fmt::KoreanDigital,
            "koreanCounting" | "koreanLegal" => Fmt::KoreanCounting,
            "koreanDigital2"
            | "chineseCounting"
            | "chineseCountingThousand"
            | "ideographDigital"
            | "japaneseCounting"
            | "taiwaneseCounting" => Fmt::Ideograph,
            "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" => Fmt::CircledDigit,
            "ordinal" => Fmt::Ordinal,
            "bullet" => Fmt::Bullet,
            "none" => Fmt::None,
            _ => Fmt::Decimal,
        }
    }

    /// HWPX `numFormat` (also `hp:autoNumFormat/@type`).
    pub fn hwp(s: &str) -> Fmt {
        match s {
            "DIGIT" => Fmt::Decimal,
            "CIRCLED_DIGIT" => Fmt::CircledDigit,
            "ROMAN_CAPITAL" => Fmt::UpperRoman,
            "ROMAN_SMALL" => Fmt::LowerRoman,
            "LATIN_CAPITAL" => Fmt::UpperLetter { sync: true },
            "LATIN_SMALL" => Fmt::LowerLetter { sync: true },
            "CIRCLED_LATIN_CAPITAL" => Fmt::CircledUpper,
            "CIRCLED_LATIN_SMALL" => Fmt::CircledLower,
            "HANGUL_SYLLABLE" => Fmt::Ganada,
            "CIRCLED_HANGUL_SYLLABLE" => Fmt::CircledGanada,
            "HANGUL_JAMO" => Fmt::Chosung,
            "CIRCLED_HANGUL_JAMO" => Fmt::CircledChosung,
            "HANGUL_PHONETIC" => Fmt::KoreanDigital,
            "IDEOGRAPH" | "CIRCLED_IDEOGRAPH" => Fmt::Ideograph,
            _ => Fmt::Decimal,
        }
    }

    /// ODF `style:num-format` (with `style:num-letter-sync`).
    pub fn odf(s: &str, letter_sync: bool) -> Fmt {
        let first = s.chars().next();
        match first {
            None => Fmt::None,
            Some('1') => {
                if s.starts_with("1st") {
                    Fmt::Ordinal
                } else {
                    Fmt::Decimal
                }
            }
            Some('a') => Fmt::LowerLetter { sync: letter_sync },
            Some('A') => Fmt::UpperLetter { sync: letter_sync },
            Some('i') => Fmt::LowerRoman,
            Some('I') => Fmt::UpperRoman,
            Some('가') => Fmt::Ganada,
            Some('ㄱ') => Fmt::Chosung,
            Some('일') => Fmt::KoreanDigital,
            Some('하') => Fmt::KoreanCounting,
            Some('一') => Fmt::Ideograph,
            Some('①') => Fmt::CircledDigit,
            Some('㉮') => Fmt::CircledGanada,
            Some('㉠') => Fmt::CircledChosung,
            Some('Ⓐ') => Fmt::CircledUpper,
            Some('ⓐ') => Fmt::CircledLower,
            Some('１') => Fmt::FullWidth,
            _ => Fmt::Decimal,
        }
    }

    /// `n` in this style.
    pub fn format(self, n: i64, out: &mut String) {
        if n <= 0 && !matches!(self, Fmt::Decimal | Fmt::DecimalZero | Fmt::None | Fmt::Bullet) {
            let _ = write!(out, "{n}");
            return;
        }
        let u = n.unsigned_abs();
        match self {
            Fmt::Decimal => {
                let _ = write!(out, "{n}");
            }
            Fmt::DecimalZero => {
                if (0..10).contains(&n) {
                    out.push('0');
                }
                let _ = write!(out, "{n}");
            }
            Fmt::FullWidth => {
                let mut s = String::new();
                let _ = write!(s, "{n}");
                for c in s.chars() {
                    out.push(c.to_digit(10).and_then(|d| char::from_u32(0xFF10 + d)).unwrap_or(c));
                }
            }
            Fmt::UpperRoman | Fmt::LowerRoman => {
                if u >= 4000 {
                    let _ = write!(out, "{n}");
                    return;
                }
                let s = roman(u);
                if self == Fmt::LowerRoman {
                    out.push_str(&s.to_ascii_lowercase());
                } else {
                    out.push_str(&s);
                }
            }
            Fmt::UpperLetter { sync } | Fmt::LowerLetter { sync } => {
                let base = if matches!(self, Fmt::UpperLetter { .. }) { b'A' } else { b'a' };
                if sync {
                    let reps = (u - 1) / 26 + 1;
                    let c = (base + ((u - 1) % 26) as u8) as char;
                    for _ in 0..reps.min(64) {
                        out.push(c);
                    }
                } else {
                    // bijective base 26: A..Z, AA, AB, ...
                    let mut v = u;
                    let mut buf = Vec::new();
                    while v > 0 {
                        v -= 1;
                        buf.push((base + (v % 26) as u8) as char);
                        v /= 26;
                    }
                    out.extend(buf.iter().rev());
                }
            }
            Fmt::Ganada => cycle(&GANADA, u, out),
            Fmt::Chosung => cycle(&CHOSUNG, u, out),
            Fmt::KoreanDigital => {
                sino(u, &['일', '이', '삼', '사', '오', '육', '칠', '팔', '구'], ['십', '백', '천', '만'], out)
            }
            Fmt::Ideograph => {
                sino(u, &['一', '二', '三', '四', '五', '六', '七', '八', '九'], ['十', '百', '千', '萬'], out)
            }
            Fmt::KoreanCounting => {
                if u >= 100 {
                    let _ = write!(out, "{n}");
                    return;
                }
                const ONES: [&str; 9] = ["하나", "둘", "셋", "넷", "다섯", "여섯", "일곱", "여덟", "아홉"];
                const TENS: [&str; 9] = ["열", "스물", "서른", "마흔", "쉰", "예순", "일흔", "여든", "아흔"];
                if u >= 10 {
                    out.push_str(TENS[(u / 10 - 1) as usize]);
                }
                if u % 10 != 0 {
                    out.push_str(ONES[(u % 10 - 1) as usize]);
                }
            }
            Fmt::CircledDigit => {
                let c = match u {
                    1..=20 => char::from_u32(0x2460 + u as u32 - 1),
                    21..=35 => char::from_u32(0x3251 + u as u32 - 21),
                    36..=50 => char::from_u32(0x32B1 + u as u32 - 36),
                    _ => None,
                };
                match c {
                    Some(c) => out.push(c),
                    None => {
                        let _ = write!(out, "{n}");
                    }
                }
            }
            Fmt::CircledGanada => circled(0x326E, 14, u, out),
            Fmt::CircledChosung => circled(0x3260, 14, u, out),
            Fmt::CircledUpper => circled(0x24B6, 26, u, out),
            Fmt::CircledLower => circled(0x24D0, 26, u, out),
            Fmt::Ordinal => {
                let suffix = match (u % 10, u % 100) {
                    (_, 11..=13) => "th",
                    (1, _) => "st",
                    (2, _) => "nd",
                    (3, _) => "rd",
                    _ => "th",
                };
                let _ = write!(out, "{n}{suffix}");
            }
            Fmt::Bullet | Fmt::None => {}
        }
    }
}

fn roman(mut u: u64) -> String {
    const T: [(u64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for (v, r) in T {
        while u >= v {
            s.push_str(r);
            u -= v;
        }
    }
    s
}

/// 가..하, then 가가.. (one syllable repeated), like Word's letters.
fn cycle(set: &[char], u: u64, out: &mut String) {
    let len = set.len() as u64;
    let reps = (u - 1) / len + 1;
    for _ in 0..reps.min(64) {
        out.push(set[((u - 1) % len) as usize]);
    }
}

fn circled(base: u32, len: u64, u: u64, out: &mut String) {
    if u <= len {
        if let Some(c) = char::from_u32(base + u as u32 - 1) {
            out.push(c);
            return;
        }
    }
    let _ = write!(out, "{u}");
}

/// Sino-Korean / Chinese counting below 100,000: 십일, 이십, 백, 천이백.
fn sino(u: u64, digits: &[char; 9], units: [char; 4], out: &mut String) {
    if u >= 100_000 {
        let _ = write!(out, "{u}");
        return;
    }
    let parts = [
        (u / 10_000, Some(units[3])),
        (u / 1000 % 10, Some(units[2])),
        (u / 100 % 10, Some(units[1])),
        (u / 10 % 10, Some(units[0])),
        (u % 10, None),
    ];
    for (d, unit) in parts {
        if d == 0 {
            continue;
        }
        if d != 1 || unit.is_none() {
            out.push(digits[(d - 1) as usize]);
        }
        if let Some(c) = unit {
            out.push(c);
        }
    }
}

/// A bullet's text as shown. Word stores symbol-font bullets as U+F0xx code
/// points (the font's own encoding): those of the Symbol and Wingdings fonts
/// are mapped to the Unicode characters they draw.
pub(crate) fn bullet(text: &str, font: Option<&str>) -> String {
    let font = font.unwrap_or("").to_ascii_lowercase();
    let mut out = String::new();
    for c in text.chars() {
        let code = c as u32;
        let byte = if (0xF020..=0xF0FF).contains(&code) {
            Some((code - 0xF000) as u8)
        } else if code < 0x100 && (font == "symbol" || font.starts_with("wingdings")) {
            Some(code as u8)
        } else {
            None
        };
        let Some(b) = byte else {
            out.push(c);
            continue;
        };
        let mapped = if font.starts_with("wingdings") {
            match b {
                0x6C => '●',
                0x6E => '■',
                0x6F => '□',
                0x71 => '❑',
                0x75 => '◆',
                0x76 => '❖',
                0x77 => '⬥',
                0x9F => '•',
                0xA7 => '▪',
                0xA8 => '◻',
                0xD8 => '➢',
                0xE0 => '➔',
                0xE8 => '➔',
                0xFB => '✗',
                0xFC => '✓',
                0xFE => '☑',
                _ => '•',
            }
        } else if font == "symbol" || code >= 0xF000 {
            match b {
                0x2D => '−',
                0x2A => '∗',
                0x6F => 'ο',
                0xA7 => '♣',
                0xA8 => '♦',
                0xA9 => '♥',
                0xAA => '♠',
                0xAE => '→',
                0xB0 => '°',
                0xB7 => '•',
                0xD8 => '¬',
                0xDE => '⇒',
                0xE0 => '◊',
                0x21..=0x2C | 0x2E..=0x40 | 0x5B..=0x5F | 0x7B..=0x7E => b as char,
                _ => '•',
            }
        } else {
            c
        };
        out.push(mapped);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(fmt: Fmt, n: i64) -> String {
        let mut s = String::new();
        fmt.format(n, &mut s);
        s
    }

    #[test]
    fn styles() {
        assert_eq!(f(Fmt::LowerRoman, 14), "xiv");
        assert_eq!(f(Fmt::UpperLetter { sync: true }, 28), "BB");
        assert_eq!(f(Fmt::UpperLetter { sync: false }, 28), "AB");
        assert_eq!(f(Fmt::Ganada, 3), "다");
        assert_eq!(f(Fmt::Chosung, 14), "ㅎ");
        assert_eq!(f(Fmt::KoreanDigital, 21), "이십일");
        assert_eq!(f(Fmt::KoreanDigital, 110), "백십");
        assert_eq!(f(Fmt::KoreanCounting, 21), "스물하나");
        assert_eq!(f(Fmt::Ideograph, 12), "十二");
        assert_eq!(f(Fmt::CircledDigit, 21), "㉑");
        assert_eq!(f(Fmt::CircledGanada, 2), "㉯");
        assert_eq!(f(Fmt::DecimalZero, 7), "07");
        assert_eq!(f(Fmt::Ordinal, 12), "12th");
        assert_eq!(f(Fmt::FullWidth, 10), "１０");
    }
}
