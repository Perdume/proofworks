//! The standard Korean keyboard, 2-beolsik (KS X 5002), both ways.
//!
//! [`decode`] is what a Korean input method shows when the keys of `text` are
//! typed with Hangul on: `dkssud` → `안녕`, `tkfkdgo` → `사랑해`. [`encode`]
//! is the keys behind Hangul text: `ㅂㅈㄷㄱ` → `qwer`, `안녕` → `dkssud`.
//!
//! Keys: ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ on `qwertyuiop`, ㅁㄴㅇㄹㅎㅗㅓㅏㅣ on `asdfghjkl`,
//! ㅋㅌㅊㅍㅠㅜㅡ on `zxcvbnm`; with Shift, `QWERT` give ㅃㅉㄸㄲㅆ and `OP`
//! give ㅒㅖ, and every other capital is its small letter. Two vowel keys make
//! ㅘㅙㅚㅝㅞㅟㅢ, two consonant keys after a vowel make the final clusters
//! ㄳㄵㄶㄺㄻㄼㄽㄾㄿㅀㅄ, and a final consonant (the second of a cluster)
//! moves to the next syllable when a vowel follows: `rkfk` → `가라`, `dlfrdj`
//! → `읽어`. A consonant typed after a lone consonant starts a new letter
//! (`rt` → `ㄱㅅ`, not `ㄳ`); anything that is not a Latin letter is kept and
//! ends the syllable being typed.

use alloc::string::String;
use alloc::vec::Vec;

/// Initial consonants in syllable order (compatibility jamo).
const CHO: [char; 19] =
    ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
/// Vowels in syllable order.
const JUNG: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ',
    'ㅢ', 'ㅣ',
];
/// Final consonants in syllable order (index 0 is none).
const JONG: [char; 28] = [
    '\0', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ',
    'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];

/// (jamo, keys) for every compatibility jamo, ㄱ (U+3131) to ㅣ (U+3163).
const KEYS: [(char, &str); 51] = [
    ('ㄱ', "r"),
    ('ㄲ', "R"),
    ('ㄳ', "rt"),
    ('ㄴ', "s"),
    ('ㄵ', "sw"),
    ('ㄶ', "sg"),
    ('ㄷ', "e"),
    ('ㄸ', "E"),
    ('ㄹ', "f"),
    ('ㄺ', "fr"),
    ('ㄻ', "fa"),
    ('ㄼ', "fq"),
    ('ㄽ', "ft"),
    ('ㄾ', "fx"),
    ('ㄿ', "fv"),
    ('ㅀ', "fg"),
    ('ㅁ', "a"),
    ('ㅂ', "q"),
    ('ㅃ', "Q"),
    ('ㅄ', "qt"),
    ('ㅅ', "t"),
    ('ㅆ', "T"),
    ('ㅇ', "d"),
    ('ㅈ', "w"),
    ('ㅉ', "W"),
    ('ㅊ', "c"),
    ('ㅋ', "z"),
    ('ㅌ', "x"),
    ('ㅍ', "v"),
    ('ㅎ', "g"),
    ('ㅏ', "k"),
    ('ㅐ', "o"),
    ('ㅑ', "i"),
    ('ㅒ', "O"),
    ('ㅓ', "j"),
    ('ㅔ', "p"),
    ('ㅕ', "u"),
    ('ㅖ', "P"),
    ('ㅗ', "h"),
    ('ㅘ', "hk"),
    ('ㅙ', "ho"),
    ('ㅚ', "hl"),
    ('ㅛ', "y"),
    ('ㅜ', "n"),
    ('ㅝ', "nj"),
    ('ㅞ', "np"),
    ('ㅟ', "nl"),
    ('ㅠ', "b"),
    ('ㅡ', "m"),
    ('ㅢ', "ml"),
    ('ㅣ', "l"),
];

/// The jamo a key gives, or `None` for anything but a Latin letter.
pub fn key_jamo(key: char) -> Option<char> {
    let j = match key {
        'Q' => 'ㅃ',
        'W' => 'ㅉ',
        'E' => 'ㄸ',
        'R' => 'ㄲ',
        'T' => 'ㅆ',
        'O' => 'ㅒ',
        'P' => 'ㅖ',
        'A'..='Z' => return key_jamo(key.to_ascii_lowercase()),
        'q' => 'ㅂ',
        'w' => 'ㅈ',
        'e' => 'ㄷ',
        'r' => 'ㄱ',
        't' => 'ㅅ',
        'y' => 'ㅛ',
        'u' => 'ㅕ',
        'i' => 'ㅑ',
        'o' => 'ㅐ',
        'p' => 'ㅔ',
        'a' => 'ㅁ',
        's' => 'ㄴ',
        'd' => 'ㅇ',
        'f' => 'ㄹ',
        'g' => 'ㅎ',
        'h' => 'ㅗ',
        'j' => 'ㅓ',
        'k' => 'ㅏ',
        'l' => 'ㅣ',
        'z' => 'ㅋ',
        'x' => 'ㅌ',
        'c' => 'ㅊ',
        'v' => 'ㅍ',
        'b' => 'ㅠ',
        'n' => 'ㅜ',
        'm' => 'ㅡ',
        _ => return None,
    };
    Some(j)
}

fn is_vowel(j: char) -> bool {
    ('ㅏ'..='ㅣ').contains(&j)
}

fn index(table: &[char], c: char) -> Option<usize> {
    table.iter().position(|&x| x == c)
}

fn compound_vowel(a: char, b: char) -> Option<char> {
    Some(match (a, b) {
        ('ㅗ', 'ㅏ') => 'ㅘ',
        ('ㅗ', 'ㅐ') => 'ㅙ',
        ('ㅗ', 'ㅣ') => 'ㅚ',
        ('ㅜ', 'ㅓ') => 'ㅝ',
        ('ㅜ', 'ㅔ') => 'ㅞ',
        ('ㅜ', 'ㅣ') => 'ㅟ',
        ('ㅡ', 'ㅣ') => 'ㅢ',
        _ => return None,
    })
}

fn compound_final(a: char, b: char) -> Option<char> {
    Some(match (a, b) {
        ('ㄱ', 'ㅅ') => 'ㄳ',
        ('ㄴ', 'ㅈ') => 'ㄵ',
        ('ㄴ', 'ㅎ') => 'ㄶ',
        ('ㄹ', 'ㄱ') => 'ㄺ',
        ('ㄹ', 'ㅁ') => 'ㄻ',
        ('ㄹ', 'ㅂ') => 'ㄼ',
        ('ㄹ', 'ㅅ') => 'ㄽ',
        ('ㄹ', 'ㅌ') => 'ㄾ',
        ('ㄹ', 'ㅍ') => 'ㄿ',
        ('ㄹ', 'ㅎ') => 'ㅀ',
        ('ㅂ', 'ㅅ') => 'ㅄ',
        _ => return None,
    })
}

/// One letter of decoded text and the input characters it came from
/// (`start..end`, counted in characters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit {
    /// A Hangul syllable, a lone jamo, or an input character kept as it was.
    pub ch: char,
    /// First input character.
    pub start: usize,
    /// One past the last input character.
    pub end: usize,
}

/// The syllable being typed.
#[derive(Clone, Copy, Default)]
struct Comp {
    cho: Option<char>,
    jung: Option<char>,
    /// The final, and where its last key was typed (the key that moves to the
    /// next syllable when a vowel follows).
    jong: Option<char>,
    jong_first: Option<char>,
    jong_last: Option<char>,
    jong_at: usize,
    start: usize,
}

impl Comp {
    fn empty(&self) -> bool {
        self.cho.is_none() && self.jung.is_none()
    }

    fn letter(&self) -> char {
        match (self.cho, self.jung) {
            (Some(c), Some(v)) => {
                let (ci, vi) = (index(&CHO, c).unwrap_or(0), index(&JUNG, v).unwrap_or(0));
                let ti = self.jong.and_then(|t| index(&JONG, t)).unwrap_or(0);
                char::from_u32(0xAC00 + ((ci * 21 + vi) * 28 + ti) as u32).unwrap_or(c)
            }
            (Some(c), None) => c,
            (None, Some(v)) => v,
            (None, None) => '\0',
        }
    }
}

/// Decodes `keys` (characters) into units: what a 2-beolsik input method
/// shows, each unit with the characters it came from.
pub fn decode_units(keys: &[char]) -> Vec<Unit> {
    let mut out = Vec::with_capacity(keys.len());
    let mut c = Comp::default();
    let flush = |c: &mut Comp, end: usize, out: &mut Vec<Unit>| {
        if !c.empty() {
            out.push(Unit { ch: c.letter(), start: c.start, end });
        }
        *c = Comp::default();
    };
    for (at, &k) in keys.iter().enumerate() {
        let Some(j) = key_jamo(k) else {
            flush(&mut c, at, &mut out);
            out.push(Unit { ch: k, start: at, end: at + 1 });
            continue;
        };
        if is_vowel(j) {
            if c.jong.is_some() {
                // the last consonant of the final moves to a new syllable
                let (keep, moved) = match (c.jong_first, c.jong_last) {
                    (Some(a), Some(b)) => (Some(a), b),
                    _ => (None, c.jong.unwrap_or('ㅇ')),
                };
                c.jong = keep;
                let at_moved = c.jong_at;
                flush(&mut c, at_moved, &mut out);
                c.cho = Some(moved);
                c.start = at_moved;
                c.jung = Some(j);
            } else if let Some(v) = c.jung {
                match compound_vowel(v, j) {
                    Some(cv) => c.jung = Some(cv),
                    None => {
                        flush(&mut c, at, &mut out);
                        c.jung = Some(j);
                        c.start = at;
                    }
                }
            } else if c.cho.is_some() {
                c.jung = Some(j);
            } else {
                c.jung = Some(j);
                c.start = at;
            }
        } else {
            match (c.cho, c.jung, c.jong) {
                (None, None, _) => {
                    c.cho = Some(j);
                    c.start = at;
                }
                (Some(_), Some(_), None) if index(&JONG, j).is_some() => {
                    c.jong = Some(j);
                    c.jong_first = None;
                    c.jong_last = None;
                    c.jong_at = at;
                }
                (Some(_), Some(_), Some(t)) if c.jong_first.is_none() && compound_final(t, j).is_some() => {
                    c.jong = compound_final(t, j);
                    c.jong_first = Some(t);
                    c.jong_last = Some(j);
                    c.jong_at = at;
                }
                _ => {
                    flush(&mut c, at, &mut out);
                    c.cho = Some(j);
                    c.start = at;
                }
            }
        }
    }
    flush(&mut c, keys.len(), &mut out);
    out
}

/// What typing `text` with Hangul on shows: `dkssud` → `안녕`.
pub fn decode(text: &str) -> String {
    let keys: Vec<char> = text.chars().collect();
    decode_units(&keys).iter().map(|u| u.ch).collect()
}

/// The keys of one compatibility jamo (`ㄳ` → `rt`).
fn jamo_keys(j: char) -> Option<&'static str> {
    KEYS.iter().find(|(c, _)| *c == j).map(|(_, k)| *k)
}

/// The 2-beolsik keys of a Hangul syllable or compatibility jamo
/// (`각` → `rkr`, `ㅘ` → `hk`); `None` for any other character.
pub fn keys(c: char) -> Option<String> {
    let u = c as u32;
    if (0xAC00..=0xD7A3).contains(&u) {
        let s = (u - 0xAC00) as usize;
        let (ci, vi, ti) = (s / (21 * 28), (s / 28) % 21, s % 28);
        let mut k = String::new();
        k.push_str(jamo_keys(CHO[ci])?);
        k.push_str(jamo_keys(JUNG[vi])?);
        if ti > 0 {
            k.push_str(jamo_keys(JONG[ti])?);
        }
        return Some(k);
    }
    jamo_keys(c).map(String::from)
}

/// How many keys a character takes: its 2-beolsik keys for Hangul, else 1.
pub fn key_count(c: char) -> usize {
    let u = c as u32;
    if (0xAC00..=0xD7A3).contains(&u) {
        let s = (u - 0xAC00) as usize;
        let (ci, vi, ti) = (s / (21 * 28), (s / 28) % 21, s % 28);
        let n = |j: char| jamo_keys(j).map_or(1, str::len);
        n(CHO[ci]) + n(JUNG[vi]) + if ti > 0 { n(JONG[ti]) } else { 0 }
    } else {
        jamo_keys(c).map_or(1, str::len)
    }
}

/// True for a Hangul syllable (가..힣) or a compatibility jamo (ㄱ..ㅣ).
pub fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0xAC00..=0xD7A3 | 0x3131..=0x3163)
}

/// The keys behind `text`: Hangul syllables and jamo become the keys that type
/// them, everything else stays. `ㅂㅈㄷㄱ` → `qwer`, `안녕` → `dkssud`.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match keys(c) {
            Some(k) => out.push_str(&k),
            None => out.push(c),
        }
    }
    out
}

/// Syllable parts: (initial, vowel, final or `None`) as compatibility jamo.
pub fn parts(c: char) -> Option<(char, char, Option<char>)> {
    let u = c as u32;
    if !(0xAC00..=0xD7A3).contains(&u) {
        return None;
    }
    let s = (u - 0xAC00) as usize;
    let (ci, vi, ti) = (s / (21 * 28), (s / 28) % 21, s % 28);
    Some((CHO[ci], JUNG[vi], if ti > 0 { Some(JONG[ti]) } else { None }))
}

/// The syllable of an initial, a vowel and a final (`None` when a part
/// cannot stand there).
pub fn compose(cho: char, jung: char, jong: Option<char>) -> Option<char> {
    let ci = index(&CHO, cho)?;
    let vi = index(&JUNG, jung)?;
    let ti = match jong {
        None => 0,
        Some(t) => index(&JONG[1..], t)? + 1,
    };
    char::from_u32(0xAC00 + ((ci * 21 + vi) * 28 + ti) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(decode("dkssud"), "안녕");
        assert_eq!(decode("tkfkdgo"), "사랑해");
        assert_eq!(decode("dkssudgktpdy"), "안녕하세요");
        assert_eq!(decode("rlaalstn"), "김민수");
        assert_eq!(decode("dlfrdj"), "읽어");
        assert_eq!(decode("qnpfr"), "뷁");
        assert_eq!(decode("rt"), "ㄱㅅ");
        assert_eq!(decode("zzz"), "ㅋㅋㅋ");
        assert_eq!(decode("hk"), "ㅘ");
        assert_eq!(decode("Rhcl1"), "꼬치1");
        assert_eq!(decode("gksrmf!"), "한글!");
        assert_eq!(encode("ㅂㅈㄷㄱ쇼"), "qwerty");
        assert_eq!(encode("안녕a1"), "dkssuda1");
        assert_eq!(key_count('뷁'), 5);
        assert_eq!(key_count('a'), 1);
        assert_eq!(compose('ㄱ', 'ㅏ', Some('ㄳ')), Some('갃'));
        assert_eq!(parts('닭'), Some(('ㄷ', 'ㅏ', Some('ㄺ'))));
    }

    #[test]
    fn units_carry_their_keys() {
        let keys: Vec<char> = "dkssud1rk".chars().collect();
        let u = decode_units(&keys);
        let got: Vec<(char, usize, usize)> = u.iter().map(|u| (u.ch, u.start, u.end)).collect();
        assert_eq!(got, [('안', 0, 3), ('녕', 3, 6), ('1', 6, 7), ('가', 7, 9)]);
    }
}
