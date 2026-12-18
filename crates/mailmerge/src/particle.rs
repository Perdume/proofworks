//! Choosing the particle (조사) that follows a merged value, for anything a list cell holds.
//!
//! A Hangul word decides by its last syllable, as [`hangulkit::josa_pick`] does (the tests
//! check every syllable against it). A number is read aloud the way people say it (`3` 삼,
//! `10` 십, `1,000` 천, `100000000` 억, `3.5` 삼 점 오, `010-1234-5670` 공일공 … 칠공), where
//! es-hangul would take every digit for a vowel. Capital letters are read by their names
//! (`KT` → 티, `URL` → 엘). A bracket or quote at the end is looked past: `김민수(3반)` takes
//! the particle of `김민수`, `‘사과’` that of `사과`. Anything else (`Smith`, `金`, `!`) cannot be
//! read with certainty, and both forms are written the way Korean forms do: `이(가)`, `(으)로`.

use hangulkit::Josa;

/// How the text before a particle ends when read aloud.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    /// A vowel: `가`, `를`, `는`, `로`, `와`.
    Vowel,
    /// The final consonant ㄹ: `이`, `을`, `은`, `과`, but `로`.
    Rieul,
    /// Any other final consonant: `이`, `을`, `은`, `과`, `으로`.
    Consonant,
}

/// The two forms of a particle: (after a final consonant, after a vowel).
pub fn forms(j: Josa) -> (&'static str, &'static str) {
    let (a, b) = j.forms();
    // es-hangul spells 와/과 with the vowel form first
    if j == Josa::WaGwa { (b, a) } else { (a, b) }
}

/// Whether ㄹ takes the vowel form (`로`, `로서`, `로써`, `로부터`).
pub fn is_ro(j: Josa) -> bool {
    matches!(j, Josa::EuroRo | Josa::EuroseoRoseo | Josa::EurosseoRosseo | Josa::EurobuteoRobuteo)
}

/// The form of `j` after a word that ends in `tail`.
pub fn form_for(j: Josa, tail: Tail) -> &'static str {
    let (consonant, vowel) = forms(j);
    match tail {
        Tail::Vowel => vowel,
        Tail::Rieul if is_ro(j) => vowel,
        _ => consonant,
    }
}

/// Both forms in one, for a word that cannot be read: `이(가)`, `을(를)`, `과(와)`, `(으)로`,
/// `(이)나`.
pub fn combined(j: Josa) -> String {
    let (c, v) = forms(j);
    for lead in ["이", "으"] {
        if c.strip_prefix(lead) == Some(v) {
            return format!("({lead}){v}");
        }
    }
    format!("{c}({v})")
}

/// The form of `j` that follows `before` (the merged text so far), and whether the reading
/// is certain. When it is not, both forms are returned ([`combined`]).
pub fn choose(before: &str, j: Josa) -> (String, bool) {
    match tail_of(before) {
        Some(t) => (String::from(form_for(j, t)), true),
        None => (combined(j), false),
    }
}

fn syllable_tail(c: char) -> Option<Tail> {
    let cp = c as u32;
    if !(0xAC00..=0xD7A3).contains(&cp) {
        return None;
    }
    Some(match (cp - 0xAC00) % 28 {
        0 => Tail::Vowel,
        8 => Tail::Rieul,
        _ => Tail::Consonant,
    })
}

/// The name of a digit read on its own (`0` as 공) or as the last digit of a number (`0` is
/// never last there).
fn digit_tail(d: u8) -> Tail {
    match d {
        b'1' | b'7' | b'8' => Tail::Rieul,     // 일 칠 팔
        b'0' | b'3' | b'6' => Tail::Consonant, // 공/영 삼 육
        _ => Tail::Vowel,                      // 이 사 오 구
    }
}

/// The last syllable of a whole number read aloud, from its digits (no sign, no commas).
fn number_tail(digits: &[u8]) -> Option<Tail> {
    let digits = {
        let start = digits.iter().position(|&d| d != b'0').unwrap_or(digits.len());
        &digits[start..]
    };
    if digits.is_empty() {
        return Some(Tail::Consonant); // 영
    }
    let zeros = digits.iter().rev().take_while(|&&d| d == b'0').count();
    Some(match zeros {
        0 => digit_tail(digits[digits.len() - 1]),
        1..=3 => Tail::Consonant,   // 십 백 천
        4..=7 => Tail::Consonant,   // 만
        8..=11 => Tail::Consonant,  // 억
        12..=15 => Tail::Vowel,     // 조
        16..=19 => Tail::Consonant, // 경
        _ => return None,
    })
}

/// How a run of digits at the end of the text is read: a number (`1,000` 천, `3.5` 삼 점
/// 오) or digit by digit (`010`, the parts of a phone number).
fn numeric_tail(t: &str) -> Option<Tail> {
    let b = t.as_bytes();
    let mut i = b.len();
    while i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b',' || b[i - 1] == b'.') {
        i -= 1;
    }
    let token = &t[i..];
    let before = &t[..i];
    let token = token.trim_start_matches([',', '.']);
    if let Some((int, frac)) = token.rsplit_once('.') {
        if !frac.is_empty() && frac.bytes().all(|d| d.is_ascii_digit()) && !int.contains('.') {
            // decimal: the fraction is read digit by digit (삼 점 일사)
            return Some(digit_tail(*frac.as_bytes().last()?));
        }
        return None;
    }
    let digits: Vec<u8> = token.bytes().filter(u8::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let grouped = token.contains(',');
    // a part of a phone number or a code after a hyphen, or a leading zero: digit by digit
    let after_hyphen = before.ends_with('-') && before[..before.len() - 1].ends_with(|c: char| c.is_ascii_digit());
    if !grouped && (after_hyphen || (digits.len() > 1 && digits[0] == b'0')) {
        return Some(digit_tail(digits[digits.len() - 1]));
    }
    if digits.len() > 20 {
        return None;
    }
    number_tail(&digits)
}

/// Letter names: `L` 엘, `M` 엠, `N` 엔, `R` 알; every other letter ends in a vowel.
fn letter_tail(c: char) -> Tail {
    match c {
        'L' | 'R' => Tail::Rieul,
        'M' | 'N' => Tail::Consonant,
        _ => Tail::Vowel,
    }
}

const CLOSERS: &[(char, char)] = &[(')', '('), (']', '['), ('）', '（'), ('】', '【'), ('〕', '〔')];
const QUOTES: &[char] = &['"', '\'', '”', '’', '」', '』', '》', '〉', '`'];

/// How `text` ends when read aloud, or `None` when that cannot be told.
pub fn tail_of(text: &str) -> Option<Tail> {
    let mut t = text.trim_end();
    // closing quotes: the particle follows the quoted word
    while let Some(q) = t.chars().next_back().filter(|c| QUOTES.contains(c)) {
        t = t[..t.len() - q.len_utf8()].trim_end();
    }
    let last = t.chars().next_back()?;
    if let Some(&(close, open)) = CLOSERS.iter().find(|(c, _)| *c == last) {
        // `김민수(3반)`: the particle agrees with the word before the brackets
        let inner_end = t.len() - close.len_utf8();
        let mut depth = 0usize;
        for (i, c) in t[..inner_end].char_indices().rev() {
            if c == close {
                depth += 1;
            } else if c == open {
                if depth == 0 {
                    let head = t[..i].trim_end();
                    return if head.is_empty() { tail_of(&t[i + open.len_utf8()..inner_end]) } else { tail_of(head) };
                }
                depth -= 1;
            }
        }
        return None;
    }
    if let Some(s) = syllable_tail(last) {
        return Some(s);
    }
    if last.is_ascii_digit() {
        return numeric_tail(t);
    }
    if last.is_ascii_alphabetic() {
        let word: &str = &t[t.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len()..];
        return if word.bytes().all(|b| b.is_ascii_uppercase()) { Some(letter_tail(last)) } else { None };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_syllable_agrees_with_hangulkit() {
        for cp in 0xAC00u32..=0xD7A3 {
            let w = char::from_u32(cp).unwrap().to_string();
            for j in Josa::ALL {
                let (form, sure) = choose(&w, j);
                assert!(sure);
                assert_eq!(form, hangulkit::josa_pick(&w, j), "{w} {j}");
            }
        }
    }

    #[test]
    fn numbers_read_like_hangulkit() {
        // the last syllable of hangulkit's reading decides the particle
        let check = |n: u64| {
            let reading = hangulkit::number_to_hangul(n as f64, false).unwrap(); // exact below 2^53
            let last = reading.trim_end().chars().last().unwrap();
            let want = syllable_tail(last).unwrap();
            assert_eq!(tail_of(&n.to_string()), Some(want), "{n} {reading}");
        };
        for n in 1..=120_000u64 {
            check(n);
        }
        for p in 0..16 {
            for k in [1u64, 2, 3, 7, 10, 25, 99] {
                if let Some(n) = k.checked_mul(10u64.pow(p)) {
                    check(n);
                }
            }
        }
        assert_eq!(tail_of("0"), Some(Tail::Consonant));
        assert_eq!(tail_of("50,000"), Some(Tail::Consonant)); // 오만
        assert_eq!(tail_of("1,234"), Some(Tail::Vowel)); // 천이백삼십사
    }

    #[test]
    fn particles_after_other_endings() {
        let pick = |w: &str, j: Josa| choose(w, j).0;
        assert_eq!(pick("한별", Josa::EuroRo), "로");
        assert_eq!(pick("한솔", Josa::IGa), "이");
        assert_eq!(pick("김민수(3반)", Josa::IGa), "가");
        assert_eq!(pick("(주)한빛", Josa::EunNeun), "은");
        assert_eq!(pick("‘사과’", Josa::EulReul), "를");
        assert_eq!(pick("KT", Josa::IGa), "가");
        assert_eq!(pick("URL", Josa::EuroRo), "로");
        assert_eq!(pick("3", Josa::IGa), "이");
        assert_eq!(pick("2", Josa::IGa), "가");
        assert_eq!(pick("10", Josa::EuroRo), "으로");
        assert_eq!(pick("1", Josa::EuroRo), "로");
        assert_eq!(pick("3.5", Josa::IGa), "가");
        assert_eq!(pick("010-1234-5670", Josa::EuroRo), "으로");
        assert_eq!(pick("010", Josa::EuroRo), "으로");
        assert_eq!(pick("100000000", Josa::WaGwa), "과");
        assert_eq!(pick("1000000000000", Josa::WaGwa), "와");
        assert_eq!(pick("Smith", Josa::IGa), "이(가)");
        assert_eq!(pick("iPhone", Josa::EuroRo), "(으)로");
        assert_eq!(pick("金", Josa::WaGwa), "과(와)");
        assert_eq!(pick("", Josa::INaNa), "(이)나");
        assert_eq!(pick("민수 ", Josa::AYa), "야");
        assert_eq!(combined(Josa::IeyoYeyo), "이에요(예요)");
        assert_eq!(combined(Josa::EurobuteoRobuteo), "(으)로부터");
    }
}
