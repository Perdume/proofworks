//! Jamo tables, in es-hangul's order and spelling (`_internal/constants.ts`).
//!
//! es-hangul works with Hangul Compatibility Jamo (U+3131..U+3163, `ㄱ`, `ㅏ`) and writes the
//! parts of a syllable "disassembled": a compound vowel or final as two jamo (`ㅘ` is `"ㅗㅏ"`,
//! `ㄳ` is `"ㄱㅅ"`), a tense consonant as one (`ㄲ`).

/// The 19 initial consonants, in Unicode syllable order (`CHOSEONGS`).
pub const CHOSEONGS: [char; 19] =
    ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];

/// The 21 medial vowels as single compatibility jamo, in Unicode syllable order.
pub const JUNGSEONG_JAMO: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ',
    'ㅢ', 'ㅣ',
];

/// The 21 medial vowels disassembled (`JUNGSEONGS`): `ㅘ` is `"ㅗㅏ"`.
pub const JUNGSEONGS: [&str; 21] = [
    "ㅏ", "ㅐ", "ㅑ", "ㅒ", "ㅓ", "ㅔ", "ㅕ", "ㅖ", "ㅗ", "ㅗㅏ", "ㅗㅐ", "ㅗㅣ", "ㅛ", "ㅜ", "ㅜㅓ", "ㅜㅔ", "ㅜㅣ",
    "ㅠ", "ㅡ", "ㅡㅣ", "ㅣ",
];

/// The 28 finals (index 0 = none) disassembled (`JONGSEONGS`): `ㄳ` is `"ㄱㅅ"`, `ㄲ` stays `"ㄲ"`.
pub const JONGSEONGS: [&str; 28] = [
    "", "ㄱ", "ㄲ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ",
    "ㅁ", "ㅂ", "ㅂㅅ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];

/// The 28 finals as single compatibility jamo (index 0 = none).
pub const JONGSEONG_JAMO: [&str; 28] = [
    "", "ㄱ", "ㄲ", "ㄳ", "ㄴ", "ㄵ", "ㄶ", "ㄷ", "ㄹ", "ㄺ", "ㄻ", "ㄼ", "ㄽ", "ㄾ", "ㄿ", "ㅀ", "ㅁ", "ㅂ", "ㅄ",
    "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];

/// Disassembly of the 30 compatibility consonants U+3131..=U+314E
/// (`DISASSEMBLED_CONSONANTS_BY_CONSONANT`), indexed by `c - 0x3131`.
pub const CONSONANT_PARTS: [&str; 30] = [
    "ㄱ", "ㄲ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄸ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ",
    "ㅁ", "ㅂ", "ㅃ", "ㅂㅅ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅉ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
];

/// First and last precomposed syllable (`가`, `힣`).
pub const SYLLABLE_FIRST: u32 = 0xAC00;
/// Last precomposed syllable.
pub const SYLLABLE_LAST: u32 = 0xD7A3;
/// Number of finals including none.
pub const NUMBER_OF_JONGSEONG: u32 = 28;
/// Number of medials.
pub const NUMBER_OF_JUNGSEONG: u32 = 21;

/// Large-number units, every 10^4 (`HANGUL_DIGITS`).
pub const HANGUL_DIGITS: [&str; 20] = [
    "",
    "만",
    "억",
    "조",
    "경",
    "해",
    "자",
    "양",
    "구",
    "간",
    "정",
    "재",
    "극",
    "항하사",
    "아승기",
    "나유타",
    "불가사의",
    "무량대수",
    "겁",
    "업",
];
/// Longest integer part `amountToHangul` accepts (`HANGUL_DIGITS_MAX`).
pub const HANGUL_DIGITS_MAX: usize = HANGUL_DIGITS.len() * 4;
/// Sino-Korean digits with an empty zero (`HANGUL_NUMBERS`).
pub const HANGUL_NUMBERS: [&str; 10] = ["", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
/// Sino-Korean digits with zero spelled `영` (`HANGUL_NUMBERS_FOR_DECIMAL`).
pub const HANGUL_NUMBERS_FOR_DECIMAL: [&str; 10] = ["영", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
/// Places inside a group of four (`HANGUL_CARDINAL`).
pub const HANGUL_CARDINAL: [&str; 4] = ["", "십", "백", "천"];

/// Korean reading of the last letter of an all-capitals word (`ALPHABET_TO_KOREAN`), `A`..=`Z`.
pub const ALPHABET_TO_KOREAN: [&str; 26] = [
    "에이",
    "비",
    "씨",
    "디",
    "이",
    "에프",
    "지",
    "에이치",
    "아이",
    "제이",
    "케이",
    "엘",
    "엠",
    "엔",
    "오",
    "피",
    "큐",
    "알",
    "에스",
    "티",
    "유",
    "브이",
    "더블유",
    "엑스",
    "와이",
    "지",
];
