//! Typing on a QWERTY keyboard set to 두벌식 (es-hangul `keyboard/`): `dkssud` ↔ `안녕`.

use alloc::string::String;

use crate::jamo::{assemble_str, disassemble};

/// The jamo a QWERTY key types in 두벌식; Shift gives the tense consonant or `ㅒ`/`ㅖ` on the five
/// keys that have one, and the same jamo elsewhere.
pub fn qwerty_key_to_jamo(c: char) -> Option<char> {
    Some(match c {
        'q' => 'ㅂ',
        'Q' => 'ㅃ',
        'w' => 'ㅈ',
        'W' => 'ㅉ',
        'e' => 'ㄷ',
        'E' => 'ㄸ',
        'r' => 'ㄱ',
        'R' => 'ㄲ',
        't' => 'ㅅ',
        'T' => 'ㅆ',
        'y' | 'Y' => 'ㅛ',
        'u' | 'U' => 'ㅕ',
        'i' | 'I' => 'ㅑ',
        'o' => 'ㅐ',
        'O' => 'ㅒ',
        'p' => 'ㅔ',
        'P' => 'ㅖ',
        'a' | 'A' => 'ㅁ',
        's' | 'S' => 'ㄴ',
        'd' | 'D' => 'ㅇ',
        'f' | 'F' => 'ㄹ',
        'g' | 'G' => 'ㅎ',
        'h' | 'H' => 'ㅗ',
        'j' | 'J' => 'ㅓ',
        'k' | 'K' => 'ㅏ',
        'l' | 'L' => 'ㅣ',
        'z' | 'Z' => 'ㅋ',
        'x' | 'X' => 'ㅌ',
        'c' | 'C' => 'ㅊ',
        'v' | 'V' => 'ㅍ',
        'b' | 'B' => 'ㅠ',
        'n' | 'N' => 'ㅜ',
        'm' | 'M' => 'ㅡ',
        _ => return None,
    })
}

/// The QWERTY key that types a basic jamo in 두벌식 (`ㄲ` → `R`).
pub fn jamo_to_qwerty_key(c: char) -> Option<char> {
    Some(match c {
        'ㄱ' => 'r',
        'ㄲ' => 'R',
        'ㄴ' => 's',
        'ㄷ' => 'e',
        'ㄸ' => 'E',
        'ㄹ' => 'f',
        'ㅁ' => 'a',
        'ㅂ' => 'q',
        'ㅃ' => 'Q',
        'ㅅ' => 't',
        'ㅆ' => 'T',
        'ㅇ' => 'd',
        'ㅈ' => 'w',
        'ㅉ' => 'W',
        'ㅊ' => 'c',
        'ㅋ' => 'z',
        'ㅌ' => 'x',
        'ㅍ' => 'v',
        'ㅎ' => 'g',
        'ㅏ' => 'k',
        'ㅐ' => 'o',
        'ㅑ' => 'i',
        'ㅒ' => 'O',
        'ㅓ' => 'j',
        'ㅔ' => 'p',
        'ㅕ' => 'u',
        'ㅖ' => 'P',
        'ㅗ' => 'h',
        'ㅛ' => 'y',
        'ㅜ' => 'n',
        'ㅠ' => 'b',
        'ㅡ' => 'm',
        'ㅣ' => 'l',
        _ => return None,
    })
}

/// `convertQwertyToAlphabet`: each QWERTY letter as the jamo it types (`abc` → `ㅁㅠㅊ`);
/// everything else unchanged.
pub fn convert_qwerty_to_alphabet(word: &str) -> String {
    word.chars().map(|c| qwerty_key_to_jamo(c).unwrap_or(c)).collect()
}

/// `convertQwertyToHangul`: what the keys type, composed (`dkssud` → `안녕`, `1qkr2dlf` → `1박2일`).
pub fn convert_qwerty_to_hangul(word: &str) -> String {
    if word.is_empty() {
        return String::new();
    }
    // Not empty, so assembling cannot fail.
    assemble_str(&convert_qwerty_to_alphabet(word)).unwrap_or_default()
}

/// `convertHangulToQwerty`: the keys that type the text (`안녕` → `dkssud`, `FE개발!` → `FEroqkf!`).
pub fn convert_hangul_to_qwerty(word: &str) -> String {
    disassemble(word).chars().map(|c| jamo_to_qwerty_key(c).unwrap_or(c)).collect()
}
