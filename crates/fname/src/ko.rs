//! Korean particles that depend on the last sound of a word (은/는, 이/가, 을/를, 과/와,
//! 으로/로), so messages read naturally whatever name they quote.

/// Whether `word` ends in a final consonant when read aloud, and whether that consonant is
/// ㄹ. Digits are read as Sino-Korean numbers (일, 이, 삼, ...) and Latin letters by their
/// names (엘, 엠, 엔, 알 end in a consonant); other characters are skipped from the end.
fn last_sound(word: &str) -> (bool, bool) {
    for c in word.chars().rev() {
        let cp = c as u32;
        if (0xAC00..=0xD7A3).contains(&cp) {
            let t = (cp - 0xAC00) % 28;
            return (t != 0, t == 8);
        }
        if let Some(d) = c.to_digit(10) {
            return match d {
                1 | 7 | 8 => (true, true),
                0 | 3 | 6 => (true, false),
                _ => (false, false),
            };
        }
        if c.is_ascii_alphabetic() {
            return match c.to_ascii_lowercase() {
                'l' | 'r' => (true, true),
                'm' | 'n' => (true, false),
                _ => (false, false),
            };
        }
    }
    (false, false)
}

/// Topic particle: 은 or 는.
pub(crate) fn eun(word: &str) -> &'static str {
    if last_sound(word).0 { "은" } else { "는" }
}

/// Subject particle: 이 or 가.
pub(crate) fn i(word: &str) -> &'static str {
    if last_sound(word).0 { "이" } else { "가" }
}

/// Object particle: 을 or 를.
pub(crate) fn eul(word: &str) -> &'static str {
    if last_sound(word).0 { "을" } else { "를" }
}

/// "and/with": 과 or 와.
pub(crate) fn gwa(word: &str) -> &'static str {
    if last_sound(word).0 { "과" } else { "와" }
}

/// Direction particle: 으로 or 로 (로 after ㄹ and after a vowel).
pub(crate) fn ro(word: &str) -> &'static str {
    match last_sound(word) {
        (true, false) => "으로",
        _ => "로",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles() {
        assert_eq!(eun("마침표"), "는");
        assert_eq!(eun("공백"), "은");
        assert_eq!(i("이민수"), "가");
        assert_eq!(i("이민"), "이");
        assert_eq!(eun("CON"), "은");
        assert_eq!(eun("PRN.txt"), "는");
        assert_eq!(ro("보고서_2.hwp"), "로");
        assert_eq!(ro("사진_10.jpg"), "로");
        assert_eq!(ro("보고서 최종"), "으로");
        assert_eq!(ro("10201"), "로");
        assert_eq!(gwa("보고서.hwp"), "와");
        assert_eq!(eul("{학번}"), "을");
    }
}
