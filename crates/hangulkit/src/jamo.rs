//! Jamo: disassemble, assemble, combine, test, extract (es-hangul `core/` and `_internal/hangul`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::consts::*;
use crate::error::{Error, ErrorKind};
use crate::js::{is_blank, is_space};
use crate::nfd::nfd;

// ---------------------------------------------------------------- tests on single characters

/// A precomposed syllable `가`..=`힣`.
#[inline]
pub fn is_syllable(c: char) -> bool {
    (SYLLABLE_FIRST..=SYLLABLE_LAST).contains(&(c as u32))
}

/// A compatibility jamo `ㄱ`..=`ㅣ` (U+3131..=U+3163).
#[inline]
pub fn is_jamo(c: char) -> bool {
    ('\u{3131}'..='\u{3163}').contains(&c)
}

fn single(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// `isHangulCharacter`: `s` is exactly one precomposed syllable.
pub fn is_hangul_character(s: &str) -> bool {
    single(s).is_some_and(is_syllable)
}

/// `isHangulAlphabet`: `s` is exactly one compatibility jamo.
pub fn is_hangul_alphabet(s: &str) -> bool {
    single(s).is_some_and(is_jamo)
}

/// `isHangul`: `s` is not empty and holds only syllables, compatibility jamo and whitespace.
pub fn is_hangul(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| is_syllable(c) || is_jamo(c) || is_space(c))
}

/// `canBeChoseong`: `s` is one of the 19 initials (`ㄱ` .. `ㅎ`, tense ones included).
pub fn can_be_choseong(s: &str) -> bool {
    single(s).is_some_and(|c| CHOSEONGS.contains(&c))
}

/// `canBeJungseong`: `s` is a medial, as one jamo (`ㅘ`) or disassembled (`ㅗㅏ`).
///
/// es-hangul tests membership with the `in` operator, so it also answers `true` for the names of
/// `Object.prototype` (`"toString"`, `"constructor"`, ...); hangulkit does not.
pub fn can_be_jungseong(s: &str) -> bool {
    single(s).is_some_and(|c| JUNGSEONG_JAMO.contains(&c)) || JUNGSEONGS.contains(&s)
}

/// `canBeJongseong`: `s` is a final, disassembled (`ㄱㅅ`, not `ㄳ`), or empty (no final).
pub fn can_be_jongseong(s: &str) -> bool {
    JONGSEONGS.contains(&s)
}

// ---------------------------------------------------------------- disassembly

/// The three parts of a precomposed syllable (`disassembleCompleteCharacter`), with the medial
/// and final disassembled: `괅` is `ㄱ`, `ㅗㅏ`, `ㄹㄱ`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Syllable {
    /// Initial consonant.
    pub choseong: char,
    /// Medial vowel, disassembled (`"ㅗㅏ"`).
    pub jungseong: &'static str,
    /// Final consonant(s), disassembled (`"ㄹㄱ"`), or `""`.
    pub jongseong: &'static str,
}

/// Indexes (initial, medial, final) of a precomposed syllable.
#[inline]
pub(crate) fn syllable_indexes(c: char) -> Option<(usize, usize, usize)> {
    if !is_syllable(c) {
        return None;
    }
    let code = c as u32 - SYLLABLE_FIRST;
    let jong = code % NUMBER_OF_JONGSEONG;
    let jung = (code / NUMBER_OF_JONGSEONG) % NUMBER_OF_JUNGSEONG;
    let cho = code / NUMBER_OF_JONGSEONG / NUMBER_OF_JUNGSEONG;
    Some((cho as usize, jung as usize, jong as usize))
}

/// `disassembleCompleteCharacter`: the parts of the first character of `letter`, if it is a
/// precomposed syllable.
pub fn disassemble_complete_character(letter: &str) -> Option<Syllable> {
    let (cho, jung, jong) = syllable_indexes(letter.chars().next()?)?;
    Some(Syllable { choseong: CHOSEONGS[cho], jungseong: JUNGSEONGS[jung], jongseong: JONGSEONGS[jong] })
}

/// Push the jamo of one character (`disassembleToGroups` for one letter).
pub(crate) fn disassemble_char_into(c: char, out: &mut Vec<char>) {
    if let Some((cho, jung, jong)) = syllable_indexes(c) {
        out.push(CHOSEONGS[cho]);
        out.extend(JUNGSEONGS[jung].chars());
        out.extend(JONGSEONGS[jong].chars());
    } else if ('\u{3131}'..='\u{314E}').contains(&c) {
        out.extend(CONSONANT_PARTS[c as usize - 0x3131].chars());
    } else if ('\u{314F}'..='\u{3163}').contains(&c) {
        out.extend(JUNGSEONGS[c as usize - 0x314F].chars());
    } else {
        out.push(c);
    }
}

/// `disassembleToGroups`: every character as the list of its jamo. Syllables and compound
/// jamo come apart (`값` → `ㄱ ㅏ ㅂ ㅅ`, `ㅘ` → `ㅗ ㅏ`); anything else stays as it is.
pub fn disassemble_to_groups(s: &str) -> Vec<Vec<char>> {
    s.chars()
        .map(|c| {
            let mut g = Vec::with_capacity(5);
            disassemble_char_into(c, &mut g);
            g
        })
        .collect()
}

/// `disassemble`: [`disassemble_to_groups`] flattened into one string (`값` → `ㄱㅏㅂㅅ`).
pub fn disassemble(s: &str) -> String {
    let mut buf = Vec::with_capacity(s.len());
    for c in s.chars() {
        disassemble_char_into(c, &mut buf);
    }
    buf.into_iter().collect()
}

// ---------------------------------------------------------------- combination

/// es-hangul's `combineCharacter` error message.
fn invalid_jamo(cho: Option<&str>, jung: Option<&str>, jong: &str) -> Error {
    let mut m = String::from("Invalid hangul Characters: ");
    m.push_str(cho.unwrap_or("undefined"));
    m.push_str(", ");
    m.push_str(jung.unwrap_or("undefined"));
    m.push_str(", ");
    m.push_str(jong);
    Error::new(ErrorKind::InvalidJamo, m)
}

/// `combineCharacter` with JavaScript's `undefined` as `None` (a missing final defaults to none).
pub(crate) fn combine_opt(cho: Option<&str>, jung: Option<&str>, jong: Option<&str>) -> Result<char, Error> {
    let jong = jong.unwrap_or("");
    let (Some(c), Some(v)) = (cho, jung) else { return Err(invalid_jamo(cho, jung, jong)) };
    if !can_be_choseong(c) || !can_be_jungseong(v) || !can_be_jongseong(jong) {
        return Err(invalid_jamo(cho, jung, jong));
    }
    let ci = CHOSEONGS.iter().position(|x| single(c) == Some(*x)).unwrap_or(0);
    // es-hangul looks the medial up among the disassembled spellings only, so a one-jamo compound
    // vowel (`ㅘ`) gets index -1 and a wrong character (`combineCharacter('ㄱ','ㅘ')` is `ꯤ`).
    // hangulkit accepts both spellings.
    let vi = JUNGSEONGS
        .iter()
        .position(|x| *x == v)
        .or_else(|| JUNGSEONG_JAMO.iter().position(|x| single(v) == Some(*x)))
        .unwrap_or(0);
    let ti = JONGSEONGS.iter().position(|x| *x == jong).unwrap_or(0);
    let code = SYLLABLE_FIRST + (ci as u32 * 21 + vi as u32) * 28 + ti as u32;
    char::from_u32(code).ok_or_else(|| invalid_jamo(cho, jung, jong))
}

/// `combineCharacter`: build a syllable from an initial, a medial (one jamo or disassembled)
/// and a final (disassembled, `""` for none).
///
/// ```
/// assert_eq!(hangulkit::combine_character("ㄱ", "ㅗㅏ", "ㄹㄱ").unwrap(), '괅');
/// assert!(hangulkit::combine_character("ㄱ", "ㄱ", "").is_err());
/// ```
pub fn combine_character(choseong: &str, jungseong: &str, jongseong: &str) -> Result<char, Error> {
    combine_opt(Some(choseong), Some(jungseong), Some(jongseong))
}

/// `combineVowels`: two vowels as one compound vowel jamo when they form one (`ㅗ`+`ㅏ` → `ㅘ`),
/// else the two side by side.
pub fn combine_vowels(vowel1: &str, vowel2: &str) -> String {
    let mut s = String::with_capacity(vowel1.len() + vowel2.len());
    s.push_str(vowel1);
    s.push_str(vowel2);
    match JUNGSEONGS.iter().position(|x| *x == s) {
        Some(i) => String::from(JUNGSEONG_JAMO[i]),
        None => s,
    }
}

// ---------------------------------------------------------------- batchim

/// Which finals [`has_batchim`] counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BatchimKind {
    /// Any final.
    #[default]
    Any,
    /// A one-jamo final (`ㄱ`, and tense `ㄲ` `ㅆ`).
    Single,
    /// A two-jamo final (`ㄳ`, `ㄺ`, ...).
    Double,
}

/// `hasBatchim`: the last character is a syllable with a final of the given kind.
pub fn has_batchim(s: &str, only: BatchimKind) -> bool {
    let Some((_, _, jong)) = s.chars().next_back().and_then(syllable_indexes) else { return false };
    let len = JONGSEONGS[jong].chars().count();
    match only {
        BatchimKind::Single => len == 1,
        BatchimKind::Double => len == 2,
        BatchimKind::Any => jong > 0,
    }
}

// ---------------------------------------------------------------- removeLastCharacter

/// `removeLastCharacter`: drop the last jamo of the text (`일요일` → `일요이`, `값` → `갑`,
/// `ㅘ` → `ㅗ`); a non-Hangul last character goes entirely.
///
/// es-hangul indexes UTF-16 code units, so for a last character outside the BMP (an emoji) it
/// leaves half of a surrogate pair behind; hangulkit drops the whole character.
pub fn remove_last_character(words: &str) -> String {
    let Some(last) = words.chars().next_back() else { return String::new() };
    let mut out = String::from(&words[..words.len() - last.len_utf8()]);
    let mut g = Vec::with_capacity(5);
    disassemble_char_into(last, &mut g);
    g.pop();
    let s = |i: usize| {
        g.get(i).map(|c| {
            let mut b = [0u8; 4];
            String::from(c.encode_utf8(&mut b) as &str)
        })
    };
    // Every branch below gets well-formed jamo (they come from one character), so combining
    // cannot fail; a failure would fall back to the bare initial.
    let tail: Option<String> = if g.len() <= 3 {
        match (s(0), s(1), s(2)) {
            (first, Some(middle), last) => {
                let r = match last {
                    Some(l) if can_be_jungseong(&l) => {
                        let v = [middle.as_str(), l.as_str()].concat();
                        combine_opt(first.as_deref(), Some(&v), None)
                    }
                    l => combine_opt(first.as_deref(), Some(&middle), l.as_deref()),
                };
                r.ok().map(String::from).or(first)
            }
            (first, None, _) => first,
        }
    } else {
        let v = [s(1).unwrap_or_default(), s(2).unwrap_or_default()].concat();
        combine_opt(s(0).as_deref(), Some(&v), s(3).as_deref()).ok().map(String::from).or(s(0))
    };
    if let Some(t) = tail {
        out.push_str(&t);
    }
    out
}

// ---------------------------------------------------------------- assembly

fn cat(a: Option<&str>, b: Option<&str>) -> Option<String> {
    Some([a?, b?].concat())
}

fn char_str(c: char) -> String {
    let mut b = [0u8; 4];
    String::from(c.encode_utf8(&mut b) as &str)
}

/// `binaryAssembleAlphabets`: two jamo, no syllables.
fn binary_assemble_alphabets(source: &str, next: &str) -> Result<String, Error> {
    let both = [source, next].concat();
    if can_be_jungseong(&both) {
        return Ok(combine_vowels(source, next));
    }
    if !can_be_jungseong(source) && can_be_jungseong(next) {
        return combine_opt(Some(source), Some(next), None).map(char_str);
    }
    Ok(both)
}

/// `linkHangulCharacters`: move the final of `source` onto the vowel `next` (`갑`+`ㅏ` → `가바`).
fn link_hangul_characters(source: &str, next: &str) -> Result<String, Error> {
    let jamo = disassemble_to_groups(source).into_iter().next().unwrap_or_default();
    let last = jamo.last().map(|c| char_str(*c));
    let mut out = remove_last_character(source);
    out.push(combine_opt(last.as_deref(), Some(next), None)?);
    Ok(out)
}

/// `binaryAssembleCharacters`: add one jamo to one syllable or jamo.
///
/// ```
/// use hangulkit::binary_assemble_characters as b;
/// assert_eq!(b("ㄱ", "ㅏ").unwrap(), "가");
/// assert_eq!(b("가", "ㅇ").unwrap(), "강");
/// assert_eq!(b("갑", "ㅅ").unwrap(), "값");
/// assert_eq!(b("깎", "ㅏ").unwrap(), "까까");
/// ```
pub fn binary_assemble_characters(source: &str, next: &str) -> Result<String, Error> {
    if !(is_hangul_character(source) || is_hangul_alphabet(source)) {
        let mut m = String::from("Invalid source character: ");
        m.push_str(source);
        m.push_str(". Source must be one character.");
        return Err(Error::new(ErrorKind::InvalidSource, m));
    }
    if !is_hangul_alphabet(next) {
        let mut m = String::from("Invalid next character: ");
        m.push_str(next);
        m.push_str(". Next character must be one of the choseong, jungseong, or jongseong.");
        return Err(Error::new(ErrorKind::InvalidNext, m));
    }
    let jamo: Vec<String> =
        disassemble_to_groups(source).into_iter().next().unwrap_or_default().into_iter().map(char_str).collect();
    if jamo.len() == 1 {
        return binary_assemble_alphabets(&jamo[0], next);
    }
    let (last, rest) = match jamo.split_last() {
        Some((l, r)) => (l.as_str(), r),
        None => ("", &jamo[..]),
    };
    let secondary_last = rest.last().map(String::as_str).unwrap_or("");
    let rest_at = |i: usize| rest.get(i).map(String::as_str);

    if can_be_choseong(last) && can_be_jungseong(next) {
        return link_hangul_characters(source, next);
    }
    let last_next = [last, next].concat();
    if can_be_jungseong(&last_next) {
        return combine_opt(rest_at(0), Some(&last_next), None).map(char_str);
    }
    let sec_last = [secondary_last, last].concat();
    if can_be_jungseong(&sec_last) && can_be_jongseong(next) {
        return combine_opt(rest_at(0), Some(&sec_last), Some(next)).map(char_str);
    }
    if can_be_jungseong(last) && can_be_jongseong(next) {
        return combine_opt(rest_at(0), Some(last), Some(next)).map(char_str);
    }
    let pair = cat(rest_at(1), rest_at(2));
    let vowel = match pair {
        Some(p) if can_be_jungseong(&p) => Some(p),
        _ => rest_at(1).map(String::from),
    };
    if has_batchim(source, BatchimKind::Single) && can_be_jongseong(&last_next) {
        return combine_opt(rest_at(0), vowel.as_deref(), Some(&last_next)).map(char_str);
    }
    Ok([source, next].concat())
}

/// `binaryAssemble`: add one character to a text, combining it with the text's last character
/// when both are Hangul (`좋아합닏` + `ㅏ` → `좋아합니다`); when they cannot combine, the
/// character is appended.
pub fn binary_assemble(source: &str, next: &str) -> Result<String, Error> {
    let (rest, last) = match source.chars().next_back() {
        Some(c) => source.split_at(source.len() - c.len_utf8()),
        None => ("", ""),
    };
    let join = is_blank(last)
        || is_blank(next)
        || !(is_hangul_character(last) || is_hangul_alphabet(last))
        || !is_hangul_alphabet(next);
    if join {
        return Ok([source, next].concat());
    }
    match binary_assemble_characters(last, next) {
        Ok(s) => Ok([rest, &s].concat()),
        // es-hangul throws here when a syllable-less compound vowel meets a consonant
        // (`ㅞ` + `ㄷ`, so `convertQwertyToHangul('npe')` throws); hangulkit writes them side by side.
        Err(e) if e.kind() == ErrorKind::InvalidJamo => Ok([source, next].concat()),
        Err(e) => Err(e),
    }
}

/// `assemble`: join the fragments and compose the jamo into syllables
/// (`["아버지가", " ", "방ㅇ", "ㅔ ", "들ㅇ", "ㅓ갑니다"]` → `아버지가 방에 들어갑니다`).
///
/// Empty input is an error, as in es-hangul (`reduce` of an empty array). Jamo that cannot
/// combine stay as they are (`ㅞㄷ`), where es-hangul throws.
pub fn assemble<S: AsRef<str>>(fragments: &[S]) -> Result<String, Error> {
    let mut joined = String::new();
    for f in fragments {
        joined.push_str(f.as_ref());
    }
    assemble_str(&joined)
}

/// [`assemble`] of one string.
pub fn assemble_str(s: &str) -> Result<String, Error> {
    let d = disassemble(s);
    let mut it = d.chars();
    let Some(first) = it.next() else {
        return Err(Error::new(ErrorKind::EmptyInput, "Reduce of empty array with no initial value"));
    };
    let mut acc = char_str(first);
    let mut buf = [0u8; 4];
    for c in it {
        acc = binary_assemble(&acc, c.encode_utf8(&mut buf))?;
    }
    Ok(acc)
}

// ---------------------------------------------------------------- extraction (NFD based)

const L_FIRST: char = '\u{1100}';
const L_LAST: char = '\u{1112}';
const V_FIRST: char = '\u{1161}';
const V_LAST: char = '\u{1175}';
const T_FIRST: char = '\u{11A8}';
const T_LAST: char = '\u{11C2}';

/// `getChoseong`: the initials of every syllable, keeping compatibility consonants and
/// whitespace (`띄어 쓰기` → `ㄸㅇ ㅆㄱ`).
///
/// With `keep_non_hangul`, everything that is not a Hangul vowel or final stays, in NFD like
/// es-hangul returns it (`é` becomes `e` + U+0301).
pub fn get_choseong(word: &str, keep_non_hangul: bool) -> String {
    let d = nfd(word);
    let mut out = String::with_capacity(d.len());
    for c in d.chars() {
        if (L_FIRST..=L_LAST).contains(&c) {
            out.push(CHOSEONGS[c as usize - L_FIRST as usize]);
        } else if keep_non_hangul {
            if !((V_FIRST..=V_LAST).contains(&c) || (T_FIRST..=T_LAST).contains(&c)) {
                out.push(c);
            }
        } else if ('ㄱ'..='ㅎ').contains(&c) || is_space(c) {
            out.push(c);
        }
    }
    out
}

/// `getJungseong`: the medials of every syllable as one jamo each, keeping compatibility vowels
/// and whitespace (`사과` → `ㅏㅘ`).
pub fn get_jungseong(word: &str) -> String {
    let d = nfd(word);
    let mut out = String::with_capacity(d.len());
    for c in d.chars() {
        if (V_FIRST..=V_LAST).contains(&c) {
            out.push(JUNGSEONG_JAMO[c as usize - V_FIRST as usize]);
        } else if ('ㅏ'..='ㅣ').contains(&c) || is_space(c) {
            out.push(c);
        }
    }
    out
}

/// `getJongseong`: the finals of every syllable as one jamo each, keeping whitespace
/// (`값싼 옷` → `ㅄㄴ ㅅ`).
pub fn get_jongseong(word: &str) -> String {
    let d = nfd(word);
    let mut out = String::with_capacity(d.len());
    for c in d.chars() {
        if (T_FIRST..=T_LAST).contains(&c) {
            out.push_str(JONGSEONG_JAMO[c as usize - T_FIRST as usize + 1]);
        } else if is_space(c) {
            out.push(c);
        }
    }
    out
}
