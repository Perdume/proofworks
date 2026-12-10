//! Standard pronunciation (표준 발음법) and romanization (국어의 로마자 표기법), as far as
//! es-hangul's `standardizePronunciation` and `romanize` go.
//!
//! Rules are applied syllable by syllable, left to right, each seeing the next syllable as the
//! previous rules left it: 된소리되기 (제23-25항, optional), 제16항, 제17항 (구개음화), 제19항,
//! ㄴ/ㄹ 첨가, 제18항 (비음화), 제20항 (유음화), 제12항 (ㅎ), 제13-14항 (연음), 제9-11항
//! (받침의 대표음). Each space-separated word is read on its own.

use alloc::string::String;
use alloc::vec::Vec;

use crate::consts::{CHOSEONGS, JONGSEONGS, JUNGSEONG_JAMO, JUNGSEONGS};
use crate::error::Error;
use crate::jamo::{combine_opt, is_syllable, syllable_indexes};

/// One syllable while rules rewrite it: the parts disassembled, as in es-hangul (`ㅗㅏ`,
/// `ㄹㄱ`). The initial can be lost (`None`, JavaScript's `undefined`) by a rule that looks up a
/// spelling that is not in its table; assembling such a syllable is an error, as in es-hangul.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syl {
    pub choseong: Option<String>,
    pub jungseong: String,
    pub jongseong: String,
}

impl Syl {
    fn of(c: char) -> Option<Syl> {
        let (l, v, t) = syllable_indexes(c)?;
        Some(Syl {
            choseong: Some(String::from(CHOSEONGS[l].encode_utf8(&mut [0u8; 4]) as &str)),
            jungseong: String::from(JUNGSEONGS[v]),
            jongseong: String::from(JONGSEONGS[t]),
        })
    }

    fn cho(&self) -> Option<&str> {
        self.choseong.as_deref()
    }
}

fn has(list: &[&str], v: &str) -> bool {
    list.contains(&v)
}

fn has_opt(list: &[&str], v: Option<&str>) -> bool {
    v.is_some_and(|v| list.contains(&v))
}

fn lookup(table: &[(&str, &'static str)], k: &str) -> Option<&'static str> {
    table.iter().find(|(a, _)| *a == k).map(|(_, b)| *b)
}

fn set(s: &mut Option<String>, v: &str) {
    *s = Some(String::from(v));
}

fn without_h(jong: &str) -> String {
    jong.replacen('ㅎ', "", 1)
}

fn first_char(s: &str) -> String {
    s.chars().next().map(String::from).unwrap_or_default()
}

const SILENT: &str = "ㅇ";
const CLUSTERS: [&str; 11] = ["ㄹㅁ", "ㄱㅅ", "ㄹㄱ", "ㄹㅂ", "ㄹㅅ", "ㅂㅅ", "ㄴㅈ", "ㄴㅎ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ"];
const CLUSTER_RESULT: [(&str, &str); 11] = [
    ("ㄱㅅ", "ㄱ"),
    ("ㄴㅈ", "ㄴ"),
    ("ㄴㅎ", "ㄴ"),
    ("ㄹㄱ", "ㄱ"),
    ("ㄹㅁ", "ㅁ"),
    ("ㄹㅂ", "ㄹ"),
    ("ㄹㅅ", "ㄹ"),
    ("ㄹㅌ", "ㄹ"),
    ("ㄹㅍ", "ㄹ"),
    ("ㄹㅎ", "ㄹ"),
    ("ㅂㅅ", "ㅂ"),
];

/// 된소리되기 (제23-25항).
#[doc(hidden)]
pub fn transform_hard_conversion(current: &Syl, next: &Syl) -> Syl {
    const TENSE: [(&str, &str); 5] = [("ㄱ", "ㄲ"), ("ㄷ", "ㄸ"), ("ㅂ", "ㅃ"), ("ㅅ", "ㅆ"), ("ㅈ", "ㅉ")];
    const FINALS_23: [&str; 16] =
        ["ㄱ", "ㄲ", "ㅋ", "ㄱㅅ", "ㄹㄱ", "ㄷ", "ㅅ", "ㅆ", "ㅈ", "ㅊ", "ㅌ", "ㅂ", "ㅍ", "ㄹㅂ", "ㄹㅍ", "ㅂㅅ"];
    const STEM_FINALS: [&str; 6] = ["ㄴ", "ㄴㅈ", "ㅁ", "ㄹㅁ", "ㄹㅂ", "ㄹㅌ"];
    let mut next = next.clone();
    if let Some(t) = next.cho().and_then(|c| lookup(&TENSE, c)) {
        if has(&CLUSTERS, &next.jongseong) {
            return next;
        }
        let r23 = has(&FINALS_23, &current.jongseong);
        let r2425 = has(&STEM_FINALS, &current.jongseong) && next.cho() != Some("ㅂ");
        if r23 || r2425 {
            set(&mut next.choseong, t);
        }
    }
    next
}

/// Index into a phrase by UTF-16 code unit, like `phrase[i]` in JavaScript.
fn pair_is(units: &[u16], index: usize, word: &str) -> bool {
    if index == 0 {
        return false; // phrase[-1] is undefined
    }
    let mut w = word.encode_utf16();
    match (units.get(index - 1), units.get(index), w.next(), w.next(), w.next()) {
        (Some(a), Some(b), Some(x), Some(y), None) => *a == x && *b == y,
        _ => false,
    }
}

/// 제16항: the names of the letters (`디귿이` → `디그시`, `기역이` → `기여기`).
///
/// es-hangul compares the phrase's code units at the *syllable* index, so text other than
/// syllables earlier in the phrase shifts what it compares; hangulkit does the same.
#[doc(hidden)]
pub fn transform16th(current: &Syl, next: &Syl, units: &[u16], index: usize) -> (Syl, Syl) {
    const SPECIAL: [&str; 7] = ["디귿", "지읒", "치읓", "키읔", "티읕", "피읖", "히읗"];
    const SPECIAL_SOUND: [(&str, &str); 7] =
        [("ㄷ", "ㅅ"), ("ㅈ", "ㅅ"), ("ㅊ", "ㅅ"), ("ㅌ", "ㅅ"), ("ㅎ", "ㅅ"), ("ㅋ", "ㄱ"), ("ㅍ", "ㅂ")];
    const PLAIN: [&str; 7] = ["기역", "니은", "리을", "미음", "비읍", "시옷", "이응"];
    let (mut cur, mut next) = (current.clone(), next.clone());
    if cur.jongseong.is_empty() || next.cho() != Some(SILENT) {
        return (cur, next);
    }
    if SPECIAL.iter().any(|w| pair_is(units, index, w)) {
        next.choseong = lookup(&SPECIAL_SOUND, &cur.jongseong).map(String::from);
        cur.jongseong.clear();
    }
    if PLAIN.iter().any(|w| pair_is(units, index, w)) {
        next.choseong = Some(cur.jongseong.clone());
        if cur.jongseong != SILENT {
            cur.jongseong.clear();
        }
    }
    (cur, next)
}

/// 제17항: 구개음화 (`굳이` → `구지`, `같이` → `가치`, `굳히다` → `구치다`).
#[doc(hidden)]
pub fn transform17th(current: &Syl, next: &Syl) -> (Syl, Syl) {
    const ASSIMILATED: [(&str, &str); 3] = [("ㄷ", "ㅈ"), ("ㅌ", "ㅊ"), ("ㄹㅌ", "ㅊ")];
    let (mut cur, mut next) = (current.clone(), next.clone());
    if next.jungseong != "ㅣ" {
        return (cur, next);
    }
    if next.cho() == Some("ㅇ") {
        if let Some(c) = lookup(&ASSIMILATED, &cur.jongseong) {
            set(&mut next.choseong, c);
            cur.jongseong = String::from(if cur.jongseong == "ㄹㅌ" { "ㄹ" } else { "" });
        }
    }
    if next.cho() == Some("ㅎ") && cur.jongseong == "ㄷ" {
        set(&mut next.choseong, "ㅊ");
        cur.jongseong.clear();
    }
    (cur, next)
}

/// 제19항: `ㄹ` after `ㅁ ㅇ ㄱ ㅂ` is read `ㄴ` (`담력` → `담녁`).
#[doc(hidden)]
pub fn transform19th(current: &Syl, next: &Syl) -> Syl {
    let mut next = next.clone();
    if has(&["ㅁ", "ㅇ", "ㄱ", "ㅂ"], &current.jongseong) && next.cho() == Some("ㄹ") {
        set(&mut next.choseong, "ㄴ");
    }
    next
}

/// ㄴ/ㄹ 첨가 (제29항 and the 연음 it otherwise gives way to).
#[doc(hidden)]
pub fn transform_nl_assimilation(current: &Syl, next: &Syl) -> (Syl, Syl) {
    // es-hangul lists `ㅟ` as one jamo while medials here are disassembled (`ㅜㅣ`), so it never
    // matches; kept as is.
    const ADDING_VOWELS: [&str; 7] = ["ㅏ", "ㅐ", "ㅓ", "ㅔ", "ㅗ", "ㅜ", "ㅟ"];
    const NEXT_VOWELS: [&str; 7] = ["ㅑ", "ㅕ", "ㅛ", "ㅠ", "ㅣ", "ㅒ", "ㅖ"];
    const TO_N: [&str; 6] = ["ㄱ", "ㄴ", "ㄷ", "ㅁ", "ㅂ", "ㅇ"];
    let (mut cur, mut next) = (current.clone(), next.clone());
    let cond = !cur.jongseong.is_empty() && next.cho() == Some("ㅇ") && has(&NEXT_VOWELS, &next.jungseong);
    let is_i = next.cho() == Some(SILENT)
        && next.jungseong == "ㅣ"
        && next.jongseong.is_empty()
        && !has(&CLUSTERS, &cur.jongseong);
    if !cond || is_i {
        return (cur, next);
    }
    if has(&ADDING_VOWELS, &cur.jungseong) {
        if has(&TO_N, &cur.jongseong) {
            if cur.jongseong == "ㄱ" {
                cur.jongseong = String::from("ㅇ");
            }
            set(&mut next.choseong, "ㄴ");
        }
        if cur.jongseong == "ㄹ" {
            set(&mut next.choseong, "ㄹ");
        }
    } else if let Some(r) = lookup(&CLUSTER_RESULT, &cur.jongseong).filter(|_| has(&CLUSTERS, &cur.jongseong)) {
        cur.jongseong = String::from(r);
    } else {
        next.choseong = Some(cur.jongseong.clone());
    }
    (cur, next)
}

/// 제18항: 비음화 (`먹는` → `멍는`, `닫는` → `단는`, `밥물` → `밤물`).
#[doc(hidden)]
pub fn transform18th(current: &Syl, next: &Syl) -> Syl {
    let mut cur = current.clone();
    if cur.jongseong.is_empty() || !has_opt(&["ㄴ", "ㅁ"], next.cho()) {
        return cur;
    }
    if has(&["ㄱ", "ㄲ", "ㅋ", "ㄱㅅ", "ㄹㄱ"], &cur.jongseong) {
        cur.jongseong = String::from("ㅇ");
    }
    if has(&["ㄷ", "ㅅ", "ㅆ", "ㅈ", "ㅊ", "ㅌ", "ㅎ"], &cur.jongseong) {
        cur.jongseong = String::from("ㄴ");
    }
    if has(&["ㅂ", "ㅍ", "ㄹㅂ", "ㄹㅍ", "ㅂㅅ"], &cur.jongseong) {
        cur.jongseong = String::from("ㅁ");
    }
    cur
}

/// 제20항: 유음화 (`신라` → `실라`, `칼날` → `칼랄`).
#[doc(hidden)]
pub fn transform20th(current: &Syl, next: &Syl) -> (Syl, Syl) {
    let (mut cur, mut next) = (current.clone(), next.clone());
    if cur.jongseong == "ㄴ" && next.cho() == Some("ㄹ") {
        cur.jongseong = String::from("ㄹ");
    }
    if next.cho() == Some("ㄴ") && (cur.jongseong == "ㄹ" || has(&["ㄹㅎ", "ㄹㅌ"], &cur.jongseong)) {
        set(&mut next.choseong, "ㄹ");
    }
    (cur, next)
}

/// 제12항: 받침 `ㅎ` (`놓고` → `노코`, `않는` → `안는`, `닳아` → `다라`, `숱하다` → `수타다`).
#[doc(hidden)]
pub fn transform12th(current: &Syl, next: Option<&Syl>) -> (Syl, Option<Syl>) {
    const H_FINALS: [&str; 3] = ["ㅎ", "ㄴㅎ", "ㄹㅎ"];
    const H_ASPIRATE: [(&str, &str); 4] = [("ㄱ", "ㅋ"), ("ㄷ", "ㅌ"), ("ㅈ", "ㅊ"), ("ㅅ", "ㅆ")];
    const BEFORE_H: [(&str, &str); 7] =
        [("ㄱ", "ㅋ"), ("ㄹㄱ", "ㅋ"), ("ㄷ", "ㅌ"), ("ㅂ", "ㅍ"), ("ㄹㅂ", "ㅍ"), ("ㅈ", "ㅊ"), ("ㄴㅈ", "ㅊ")];
    const T_LIKE: [&str; 4] = ["ㅅ", "ㅆ", "ㅊ", "ㅌ"];
    let mut cur = current.clone();
    let mut next = next.cloned();
    if cur.jongseong.is_empty() {
        return (cur, next);
    }
    if has(&H_FINALS, &cur.jongseong) {
        if let Some(n) = next.as_mut() {
            if let Some(a) = n.cho().and_then(|c| lookup(&H_ASPIRATE, c)) {
                set(&mut n.choseong, a);
                cur.jongseong = without_h(&cur.jongseong);
            }
            if n.cho() == Some("ㄴ") && has(&["ㄴㅎ", "ㄹㅎ"], &cur.jongseong) {
                cur.jongseong = without_h(&cur.jongseong);
            }
            if n.cho() == Some(SILENT) {
                if has(&["ㄴㅎ", "ㄹㅎ"], &cur.jongseong) {
                    cur.jongseong = without_h(&cur.jongseong);
                } else {
                    cur.jongseong.clear();
                }
            } else {
                cur.jongseong = without_h(&cur.jongseong);
            }
        } else {
            cur.jongseong = without_h(&cur.jongseong);
        }
    }
    let next_is_h = next.as_ref().is_some_and(|n| n.cho() == Some("ㅎ"));
    if let (Some(a), true) = (lookup(&BEFORE_H, &cur.jongseong), next_is_h) {
        if let Some(n) = next.as_mut() {
            set(&mut n.choseong, a);
        }
        cur.jongseong = if cur.jongseong.chars().count() == 1 { String::new() } else { first_char(&cur.jongseong) };
    } else if has(&T_LIKE, &cur.jongseong) && next_is_h {
        if let Some(n) = next.as_mut() {
            set(&mut n.choseong, "ㅌ");
        }
        cur.jongseong.clear();
    }
    (cur, next)
}

/// 제13-14항: 연음 (`옷이` → `오시`, `값을` → `갑쓸`).
#[doc(hidden)]
pub fn transform13and14th(current: &Syl, next: &Syl) -> (Syl, Syl) {
    let (mut cur, mut next) = (current.clone(), next.clone());
    if cur.jongseong.is_empty() || next.cho() != Some(SILENT) {
        return (cur, next);
    }
    let parts: Vec<char> = cur.jongseong.chars().collect();
    let single_or_double = parts.len() == 1 || (parts.len() == 2 && parts[0] == parts[1]);
    if !has(&["ㅇ", ""], &cur.jongseong) && single_or_double {
        next.choseong = Some(cur.jongseong.clone());
        cur.jongseong.clear();
    }
    let parts: Vec<char> = cur.jongseong.chars().collect();
    if parts.len() == 2 && parts[0] != parts[1] {
        next.choseong = Some(if parts[1] == 'ㅅ' { String::from("ㅆ") } else { String::from(parts[1]) });
        cur.jongseong = cur.jongseong.replacen(parts[1], "", 1);
    }
    (cur, next)
}

/// 제9-11항: 받침의 대표음 (`닭` → `닥`, `옷` → `옫`, `값` → `갑`).
#[doc(hidden)]
pub fn transform9and10and11th(current: &Syl, next: Option<&Syl>) -> Syl {
    const REPRESENTATIVE: [(&str, &str); 17] = [
        ("ㄲ", "ㄱ"),
        ("ㅋ", "ㄱ"),
        ("ㄱㅅ", "ㄱ"),
        ("ㄹㄱ", "ㄱ"),
        ("ㅅ", "ㄷ"),
        ("ㅆ", "ㄷ"),
        ("ㅈ", "ㄷ"),
        ("ㅊ", "ㄷ"),
        ("ㅌ", "ㄷ"),
        ("ㅍ", "ㅂ"),
        ("ㅂㅅ", "ㅂ"),
        ("ㄹㅍ", "ㅂ"),
        ("ㄴㅈ", "ㄴ"),
        ("ㄹㅂ", "ㄹ"),
        ("ㄹㅅ", "ㄹ"),
        ("ㄹㅌ", "ㄹ"),
        ("ㄹㅁ", "ㅁ"),
    ];
    let mut cur = current.clone();
    let final_ = !cur.jongseong.is_empty() && next.is_none();
    let before_sound = !cur.jongseong.is_empty() && next.and_then(Syl::cho) != Some(SILENT);
    if final_ || before_sound {
        if let Some(r) = lookup(&REPRESENTATIVE, &cur.jongseong) {
            cur.jongseong = String::from(r);
        }
    }
    cur
}

fn apply_rules(current: &Syl, next: Option<&Syl>, units: &[u16], index: usize, hard: bool) -> (Syl, Option<Syl>) {
    let mut cur = current.clone();
    let mut next = next.cloned();
    if let Some(n) = next.as_mut() {
        if hard {
            *n = transform_hard_conversion(&cur, n);
        }
        (cur, *n) = transform16th(&cur, n, units, index);
        (cur, *n) = transform17th(&cur, n);
        *n = transform19th(&cur, n);
        (cur, *n) = transform_nl_assimilation(&cur, n);
        cur = transform18th(&cur, n);
        (cur, *n) = transform20th(&cur, n);
    }
    (cur, next) = transform12th(&cur, next.as_ref());
    if let Some(n) = next.as_mut() {
        (cur, *n) = transform13and14th(&cur, n);
    }
    cur = transform9and10and11th(&cur, next.as_ref());
    (cur, next)
}

fn transform_phrase(phrase: &str, hard: bool) -> Result<String, Error> {
    let chars: Vec<char> = phrase.chars().collect();
    let mut others: Vec<(usize, char)> = Vec::new();
    let mut syllables: Vec<Syl> = Vec::new();
    for (i, c) in chars.iter().enumerate() {
        match Syl::of(*c) {
            Some(s) if is_syllable(*c) => syllables.push(s),
            _ => others.push((i, *c)),
        }
    }
    let units: Vec<u16> = phrase.encode_utf16().collect();
    let mut out: Vec<Syl> = Vec::with_capacity(syllables.len());
    for index in 0..syllables.len() {
        let next = syllables.get(index + 1).cloned();
        let (cur, next) = apply_rules(&syllables[index], next.as_ref(), &units, index, hard);
        if let Some(n) = next {
            syllables[index + 1] = n;
        }
        out.push(cur);
    }
    let mut pieces: Vec<char> = Vec::with_capacity(chars.len());
    for s in &out {
        pieces.push(combine_opt(s.cho(), Some(&s.jungseong), Some(&s.jongseong))?);
    }
    for (i, c) in others {
        let at = i.min(pieces.len());
        pieces.insert(at, c);
    }
    Ok(pieces.into_iter().collect())
}

/// Words es-hangul reads from a list instead of by rule: 사이시옷 (`깻잎` → `깬닙`) and `전역`.
const EXCEPTIONS: [(&str, &str); 6] = [
    ("베갯잇", "베갠닏"),
    ("깻잎", "깬닙"),
    ("나뭇잎", "나문닙"),
    ("도리깻열", "도리깬녈"),
    ("뒷윷", "뒨뉻"),
    ("전역", "저녁"),
];

/// `standardizePronunciation`: how the text is pronounced by 표준 발음법
/// (`디귿이` → `디그시`, `굳이` → `구지`, `먹는` → `멍는`, `신라` → `실라`); `hard_conversion`
/// also applies 된소리되기 (`잡고` → `잡꼬`), es-hangul's default.
///
/// Fails only where es-hangul throws: a rule left a syllable without a valid initial.
pub fn standardize_pronunciation(hangul: &str, hard_conversion: bool) -> Result<String, Error> {
    if hangul.is_empty() {
        return Ok(String::new());
    }
    if let Some(r) = lookup(&EXCEPTIONS, hangul) {
        return Ok(String::from(r));
    }
    let mut out = String::with_capacity(hangul.len());
    for (i, phrase) in hangul.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&transform_phrase(phrase, hard_conversion)?);
    }
    Ok(out)
}

fn roman_initial(c: char) -> Option<&'static str> {
    const R: [&str; 19] =
        ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
    CHOSEONGS.iter().position(|x| *x == c).map(|i| R[i])
}

fn roman_medial(c: char) -> Option<&'static str> {
    const R: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu",
        "eu", "ui", "i",
    ];
    JUNGSEONG_JAMO.iter().position(|x| *x == c).map(|i| R[i])
}

fn roman_final(t: usize) -> &'static str {
    // Only ㄱ ㄴ ㄷ ㄹ ㅁ ㅂ ㅇ survive standardization; anything else (not reached) writes nothing.
    match t {
        1 => "k",
        4 => "n",
        7 => "t",
        8 => "l",
        16 => "m",
        17 => "p",
        21 => "ng",
        _ => "",
    }
}

/// `romanize`: Revised Romanization of the pronounced text, lower case
/// (`백마` → `baengma`, `신라` → `silla`, `해돋이` → `haedoji`, `울릉` → `ulleung`).
///
/// As in es-hangul, 된소리 is not written (`압구정` → `apgujeong`) and nouns are not told from
/// verbs (`묵호` → `muko`, not `Mukho`); letters, digits and the rest pass through.
pub fn romanize(hangul: &str) -> Result<String, Error> {
    let changed = standardize_pronunciation(hangul, false)?;
    let chars: Vec<char> = changed.chars().collect();
    let mut out = String::with_capacity(changed.len() * 2);
    for (i, c) in chars.iter().enumerate() {
        if let Some((l, v, t)) = syllable_indexes(*c) {
            let lc = CHOSEONGS[l];
            let mut initial = roman_initial(lc).unwrap_or("");
            if lc == 'ㄹ' && i > 0 {
                if let Some((_, _, pt)) = syllable_indexes(chars[i - 1]) {
                    if JONGSEONGS[pt] == "ㄹ" {
                        initial = "l";
                    }
                }
            }
            out.push_str(initial);
            out.push_str(roman_medial(JUNGSEONG_JAMO[v]).unwrap_or(""));
            out.push_str(roman_final(t));
        } else if let Some(r) = roman_medial(*c) {
            out.push_str(r);
        } else if let Some(r) = roman_initial(*c) {
            out.push_str(r);
        } else {
            out.push(*c);
        }
    }
    Ok(out)
}
