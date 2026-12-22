//! The Korean patterns: Hangul on a QWERTY keyboard and the other way round,
//! Korean words and names (Hangul and romanized), Korean-order birthdays,
//! phone and resident numbers, keyboard walks, Hangul sequences.
//!
//! Each pattern sets its own guesses in `Match::pre`, counted the way zxcvbn
//! counts its patterns (how many such strings an attacker tries before this
//! one), and `estimate_guesses` floors it like any other match.

use alloc::string::String;
use alloc::vec::Vec;

use crate::beolsik;
use crate::dict::{self, Dict};
use crate::matching::{Ctx, dictionary_match, lower, number, spatial_match, token};
use crate::scoring::{REFERENCE_YEAR, spatial_guesses, uppercase_variations};
use crate::{Match, Pattern, Typed};

const SURNAMES: &str = include_str!("../data/korean_surnames.txt");
const GIVEN: &str = include_str!("../data/korean_given.txt");

/// Typing a word in the other keyboard mode doubles its guesses (the
/// attacker tries every word both ways), as zxcvbn doubles reversed words.
const OTHER_MODE: f64 = 2.0;

// ---------------------------------------------------------------- romanization

const RR_CHO: [&str; 19] =
    ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const RR_JUNG: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu",
    "ui", "i",
];
const RR_JONG: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t",
    "t", "k", "t", "p", "t",
];
/// A final before a syllable that starts with ㅇ: what stays, what moves on.
const RR_LIAISON: [(&str, &str); 28] = [
    ("", ""),
    ("", "g"),
    ("", "kk"),
    ("k", "s"),
    ("", "n"),
    ("n", "j"),
    ("", "n"),
    ("", "d"),
    ("", "r"),
    ("l", "g"),
    ("l", "m"),
    ("l", "b"),
    ("l", "s"),
    ("l", "t"),
    ("l", "p"),
    ("", "r"),
    ("", "m"),
    ("", "b"),
    ("p", "s"),
    ("", "s"),
    ("", "ss"),
    ("ng", ""),
    ("", "j"),
    ("", "ch"),
    ("", "k"),
    ("", "t"),
    ("", "p"),
    ("", ""),
];

fn syllable(c: char) -> Option<(usize, usize, usize)> {
    let u = c as u32;
    (0xAC00..=0xD7A3).contains(&u).then(|| {
        let s = (u - 0xAC00) as usize;
        (s / (21 * 28), (s / 28) % 21, s % 28)
    })
}

/// A Korean word in the Revised Romanization, with the sound changes people
/// spell: liaison (한국어 → hangugeo), nasals (감사합니다 → gamsahamnida),
/// ㄹ (설날 → seollal, 신라 → silla, 종로 → jongno).
pub(crate) fn romanize(word: &str) -> String {
    let syl: Vec<Option<(usize, usize, usize)>> = word.chars().map(syllable).collect();
    let chars: Vec<char> = word.chars().collect();
    let mut init: Vec<String> = syl.iter().map(|s| s.map_or(String::new(), |(c, _, _)| RR_CHO[c].into())).collect();
    let mut fin: Vec<String> = syl.iter().map(|s| s.map_or(String::new(), |(_, _, t)| RR_JONG[t].into())).collect();
    let k_class = |t: usize| matches!(t, 1 | 2 | 3 | 9 | 24);
    let t_class = |t: usize| matches!(t, 7 | 19 | 20 | 22 | 23 | 25 | 27);
    let p_class = |t: usize| matches!(t, 14 | 17 | 18 | 26);
    for k in 0..syl.len().saturating_sub(1) {
        let (Some((_, _, t)), Some((nc, _, _))) = (syl[k], syl[k + 1]) else { continue };
        if t == 0 {
            continue;
        }
        match nc {
            11 => {
                let (stay, moved) = RR_LIAISON[t];
                fin[k] = stay.into();
                if !moved.is_empty() {
                    init[k + 1] = moved.into();
                }
            }
            2 | 6 => {
                if k_class(t) {
                    fin[k] = "ng".into();
                } else if t_class(t) {
                    fin[k] = "n".into();
                } else if p_class(t) {
                    fin[k] = "m".into();
                } else if t == 8 && nc == 2 {
                    init[k + 1] = "l".into();
                }
            }
            5 => {
                if t == 8 || t == 4 {
                    fin[k] = "l".into();
                    init[k + 1] = "l".into();
                } else if t == 16 || t == 21 {
                    init[k + 1] = "n".into();
                } else if k_class(t) {
                    fin[k] = "ng".into();
                    init[k + 1] = "n".into();
                } else if p_class(t) {
                    fin[k] = "m".into();
                    init[k + 1] = "n".into();
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    for (k, s) in syl.iter().enumerate() {
        match s {
            Some((_, v, _)) => {
                out += &init[k];
                out += RR_JUNG[*v];
                out += &fin[k];
            }
            None => out.push(chars[k]),
        }
    }
    out
}

// ---------------------------------------------------------------- names

struct Part {
    hangul: &'static str,
    /// The keys that type it.
    keys: String,
    rank: u32,
}

/// How the names in a text are written.
#[derive(Clone, Copy, PartialEq)]
enum Script {
    /// 김민수
    Hangul,
    /// `kimminsu`
    Latin,
    /// `rlaalstn`: the Hangul typed with the keyboard in English mode
    Keys,
}

/// Korean surnames and given-name syllables, in Hangul and in Latin letters.
pub(crate) struct Names {
    surnames: Vec<Part>,
    given: Vec<Part>,
    /// (spelling, index into `surnames`, spelling number from 0), sorted.
    sur_latin: Vec<(&'static str, usize, u32)>,
    given_latin: Vec<(&'static str, usize, u32)>,
}

fn parts(text: &'static str) -> (Vec<Part>, Vec<(&'static str, usize, u32)>) {
    let mut ps = Vec::new();
    let mut latin = Vec::new();
    for (k, line) in dict::lines(text).enumerate() {
        let (h, spellings) = line.split_once('\t').unwrap_or((line, ""));
        for (v, s) in spellings.split_whitespace().enumerate() {
            latin.push((s, k, v as u32));
        }
        ps.push(Part { hangul: h, keys: beolsik::encode(h), rank: k as u32 + 1 });
    }
    latin.sort();
    (ps, latin)
}

impl Names {
    pub fn new() -> Names {
        let (surnames, sur_latin) = parts(SURNAMES);
        let (given, given_latin) = parts(GIVEN);
        Names { surnames, given, sur_latin, given_latin }
    }

    /// (surname index, weight, length) of every surname spelled at `at`.
    fn latin_at(
        list: &[(&'static str, usize, u32)],
        parts: &[Part],
        low: &[char],
        at: usize,
    ) -> Vec<(usize, f64, usize)> {
        let mut out = Vec::new();
        let Some(&first) = low.get(at) else { return out };
        let start = list.partition_point(|(s, _, _)| s.chars().next().is_some_and(|c| c < first));
        for &(s, k, v) in &list[start..] {
            if !s.starts_with(first) {
                break;
            }
            let n = s.chars().count();
            if at + n <= low.len() && s.chars().eq(low[at..at + n].iter().copied()) {
                out.push((k, parts[k].rank as f64 * (v as f64 + 1.0), n));
            }
        }
        out
    }

    fn hangul_at(parts: &[Part], text: &[char], at: usize) -> Vec<(usize, f64, usize)> {
        let mut out = Vec::new();
        for (k, p) in parts.iter().enumerate() {
            let n = p.hangul.chars().count();
            if at + n <= text.len() && p.hangul.chars().eq(text[at..at + n].iter().copied()) {
                out.push((k, p.rank as f64, n));
            }
        }
        out
    }

    fn keys_at(parts: &[Part], text: &[char], at: usize) -> Vec<(usize, f64, usize)> {
        let hits = parts.iter().enumerate().filter(|(_, p)| typed_at(&text[at..], &p.keys));
        hits.map(|(k, p)| (k, p.rank as f64, p.keys.len())).collect()
    }
}

/// A name found at `start..end` of the text searched: guesses and the name in Hangul.
struct NameHit {
    start: usize,
    end: usize,
    guesses: f64,
    hangul: String,
    kind: &'static str,
}

/// Names in `text` (for [`Script::Latin`] in lower case): surname + two
/// given-name syllables, two syllables + surname (Latin only), or two
/// given-name syllables alone. Keeps the cheapest reading of each span.
fn find_names(names: &Names, text: &[char], script: Script) -> Vec<NameHit> {
    let latin = script == Script::Latin;
    let at = |list_latin: &[(&'static str, usize, u32)], ps: &[Part], p: usize| match script {
        Script::Hangul => Names::hangul_at(ps, text, p),
        Script::Latin => Names::latin_at(list_latin, ps, text, p),
        Script::Keys => Names::keys_at(ps, text, p),
    };
    let sur = |p: usize| at(&names.sur_latin, &names.surnames, p);
    let giv = |p: usize| at(&names.given_latin, &names.given, p);
    let mut hits: Vec<NameHit> = Vec::new();
    let mut add = |start: usize, end: usize, guesses: f64, hangul: String, kind: &'static str| {
        if let Some(h) = hits.iter_mut().find(|h| h.start == start && h.end == end) {
            if guesses < h.guesses {
                *h = NameHit { start, end, guesses, hangul, kind };
            }
        } else {
            hits.push(NameHit { start, end, guesses, hangul, kind });
        }
    };
    let min_given = if latin { 4 } else { 2 };
    for s in 0..text.len() {
        for (g1, w1, n1) in giv(s) {
            for (g2, w2, n2) in giv(s + n1) {
                let end = s + n1 + n2;
                let given: String = [names.given[g1].hangul, names.given[g2].hangul].concat();
                if end - s >= min_given {
                    add(s, end, w1 * w2, given.clone(), "given");
                }
                if latin {
                    for (sk, ws, ns) in sur(end) {
                        // "minsukim": shown as the name is written, 김민수
                        add(
                            s,
                            end + ns,
                            2.0 * ws * w1 * w2,
                            [names.surnames[sk].hangul, given.as_str()].concat(),
                            "given-surname",
                        );
                    }
                }
            }
        }
        for (sk, ws, ns) in sur(s) {
            for (g1, w1, n1) in giv(s + ns) {
                for (g2, w2, n2) in giv(s + ns + n1) {
                    let name = [names.surnames[sk].hangul, names.given[g1].hangul, names.given[g2].hangul].concat();
                    add(s, s + ns + n1 + n2, ws * w1 * w2, name, "full");
                }
            }
        }
    }
    hits
}

// ---------------------------------------------------------------- matches

pub(crate) fn korean_match(ctx: &Ctx, chars: &[char]) -> Vec<Match> {
    let mut out = Vec::new();
    typed_view(ctx, chars, &mut out);
    encoded_view(ctx, chars, &mut out);
    latin_names(ctx.names, chars, &mut out);
    for h in find_names(ctx.names, chars, Script::Hangul) {
        out.push(Match {
            pattern: Pattern::Name,
            i: h.start,
            j: h.end - 1,
            token: token(chars, h.start, h.end - 1),
            word: h.hangul,
            kind: h.kind,
            pre: h.guesses,
            ..Match::default()
        });
    }
    walk_match(chars, &mut out);
    hangul_sequences(chars, &mut out);
    numbers(chars, &mut out);
    out
}

/// Does `text` start with `keys`, the keys of a Korean word? On Q W E R T O P
/// Shift types another jamo (`R` ㄲ), so a capital there is either that jamo or
/// a small letter written as a capital, and does for both.
fn typed_at(text: &[char], keys: &str) -> bool {
    text.len() >= keys.len() && keys.chars().zip(text).all(|(k, &c)| c == k || c.to_ascii_lowercase() == k)
}

/// Case variations of the Latin letters `t` typed for the Hangul `word`: the
/// Shift that types a jamo of the word (ㅃ ㅉ ㄸ ㄲ ㅆ ㅒ ㅖ) is part of it, any
/// other capital is a variation the attacker has to try.
fn typed_case_variations(t: &str, word: &str) -> f64 {
    let shift = |k: char| k.is_ascii_uppercase();
    let neutral: String =
        t.chars().zip(beolsik::encode(word).chars()).map(|(c, k)| if shift(k) { '1' } else { c }).collect();
    uppercase_variations(&neutral)
}

/// Latin letters typed for Hangul: Korean words and names by the keys that
/// type them, and Hangul sequences in what a run of letters spells.
///
/// Words are not looked up in the decoded text, because letters after a word
/// change its last syllable there (`dkssudk` is 안녀아, 안녕 and one more key).
fn typed_view(ctx: &Ctx, chars: &[char], out: &mut Vec<Match>) {
    let n = chars.len();
    let typed = |i: usize, j: usize, pattern: Pattern, word: String, kind: &'static str, g: f64| {
        let tok = token(chars, i, j);
        let case = typed_case_variations(&tok, &word);
        Match {
            pattern,
            i,
            j,
            word,
            kind,
            typed: Typed::HangulOnQwerty,
            uppercase_variations: case,
            pre: g * case * OTHER_MODE,
            token: tok,
            ..Match::default()
        }
    };
    for i in 0..n {
        for (keys, word, rank) in &ctx.dicts.typed {
            if typed_at(&chars[i..], keys) {
                let g = *rank as f64;
                let mut m = typed(i, i + keys.len() - 1, Pattern::Dictionary, String::from(*word), "", g);
                m.dict = Some(Dict::KoreanWords);
                m.rank = *rank;
                m.base_guesses = g;
                out.push(m);
            }
        }
    }
    for h in find_names(ctx.names, chars, Script::Keys) {
        out.push(typed(h.start, h.end - 1, Pattern::Name, h.hangul, h.kind, h.guesses));
    }
    let mut s = 0;
    while s < n {
        if !chars[s].is_ascii_alphabetic() {
            s += 1;
            continue;
        }
        let e = (s..n).find(|&k| !chars[k].is_ascii_alphabetic()).unwrap_or(n);
        let run = &chars[s..e];
        let low: Vec<char> = run.iter().map(char::to_ascii_lowercase).collect();
        let mut seqs: Vec<Match> = Vec::new();
        // with every capital a Shift jamo where the key has one, then with none
        for keys in [run, &low[..]] {
            let units = beolsik::decode_units(keys);
            let hs: Vec<char> = units.iter().map(|u| u.ch).collect();
            if !hs.iter().any(|&h| syllable(h).is_some()) {
                continue;
            }
            for (a, b, g, kind) in hangul_sequence_spans(&hs) {
                let (i, j) = (s + units[a].start, s + units[b].end - 1);
                if !seqs.iter().any(|m| (m.i, m.j) == (i, j)) {
                    seqs.push(typed(i, j, Pattern::HangulSequence, hs[a..=b].iter().collect(), kind, g));
                }
            }
        }
        out.append(&mut seqs);
        s = e;
    }
}

/// Hangul typed for Latin keys: encode the password to its keys and look
/// for keyboard patterns, walks and English words there.
fn encoded_view(ctx: &Ctx, chars: &[char], out: &mut Vec<Match>) {
    if !chars.iter().any(|&c| beolsik::is_hangul(c)) {
        return;
    }
    let mut enc: Vec<char> = Vec::with_capacity(chars.len() * 3);
    let mut start_of: Vec<Option<usize>> = Vec::new(); // enc index -> char starting there
    let mut end_of: Vec<Option<usize>> = Vec::new(); // enc index -> char ending there
    for (k, &c) in chars.iter().enumerate() {
        let keys: Vec<char> = beolsik::keys(c).map_or_else(|| alloc::vec![c], |s| s.chars().collect());
        for (x, kc) in keys.iter().enumerate() {
            enc.push(*kc);
            start_of.push((x == 0).then_some(k));
            end_of.push((x + 1 == keys.len()).then_some(k));
        }
    }
    let map = |vi: usize, vj: usize| -> Option<(usize, usize)> {
        let (i, j) = (start_of[vi]?, end_of[vj]?);
        chars[i..=j].iter().any(|&c| beolsik::is_hangul(c)).then_some((i, j))
    };
    let typed = |i: usize, j: usize, v: &Match, g: f64| Match {
        i,
        j,
        token: token(chars, i, j),
        typed: Typed::QwertyInHangul,
        pre: g * OTHER_MODE,
        ..v.clone()
    };
    for v in spatial_match(&enc) {
        if let Some((i, j)) = map(v.i, v.j) {
            let mut m = typed(i, j, &v, spatial_guesses(&v));
            m.word = v.token.clone();
            out.push(m);
        }
    }
    for v in dictionary_match(ctx.dicts, &enc) {
        if v.dict.is_some_and(Dict::is_korean) {
            continue;
        }
        if let Some((i, j)) = map(v.i, v.j) {
            let case = uppercase_variations(&v.token);
            let mut m = typed(i, j, &v, v.rank as f64 * case);
            m.uppercase_variations = case;
            m.base_guesses = v.rank as f64;
            out.push(m);
        }
    }
    let mut walks = Vec::new();
    walk_match(&enc, &mut walks);
    for v in walks {
        if let Some((i, j)) = map(v.i, v.j) {
            let mut m = typed(i, j, &v, v.pre);
            m.word = v.token.clone();
            out.push(m);
        }
    }
}

/// Romanized names in runs of Latin letters.
fn latin_names(names: &Names, chars: &[char], out: &mut Vec<Match>) {
    let n = chars.len();
    let mut s = 0;
    while s < n {
        if !chars[s].is_ascii_alphabetic() {
            s += 1;
            continue;
        }
        let e = (s..n).find(|&k| !chars[k].is_ascii_alphabetic()).unwrap_or(n);
        let low: Vec<char> = chars[s..e].iter().map(|&c| lower(c)).collect();
        for h in find_names(names, &low, Script::Latin) {
            let (i, j) = (s + h.start, s + h.end - 1);
            let tok = token(chars, i, j);
            let case = uppercase_variations(&tok);
            out.push(Match {
                pattern: Pattern::Name,
                i,
                j,
                token: tok,
                word: h.hangul,
                kind: h.kind,
                uppercase_variations: case,
                pre: h.guesses * case,
                ..Match::default()
            });
        }
        s = e;
    }
}

// ---------------------------------------------------------------- walks

const ROWS: [&str; 5] = ["1234567890", "qwertyuiop", "asdfghjkl;", "zxcvbnm,./", "!@#$%^&*()"];
/// Row orders a column walk can take (top row is 0).
const COLUMN_ROWS: [&[usize]; 12] = [
    &[0, 1],
    &[1, 0],
    &[1, 2],
    &[2, 1],
    &[2, 3],
    &[3, 2],
    &[0, 1, 2],
    &[2, 1, 0],
    &[1, 2, 3],
    &[3, 2, 1],
    &[0, 1, 2, 3],
    &[3, 2, 1, 0],
];

fn key_pos(c: char) -> Option<(usize, i64)> {
    let c = c.to_ascii_lowercase();
    ROWS.iter().enumerate().find_map(|(r, row)| row.chars().position(|k| k == c).map(|p| (r, p as i64)))
}

fn key_at(row: usize, col: i64) -> Option<char> {
    if col < 0 {
        return None;
    }
    ROWS[row].chars().nth(col as usize)
}

/// Keyboard walks Korean users favour: down the columns (`1q2w3e4r`,
/// `1qaz2wsx`, `zaq1xsw2`) and blocks of rows (`qwer1234`, `asdfqwer`,
/// `qwer!@#$`). zxcvbn's keyboard graph sees the first as a path with a turn
/// at every key, and the second as two unrelated patterns.
fn walk_match(chars: &[char], out: &mut Vec<Match>) {
    let n = chars.len();
    let mut best: Vec<(usize, usize, f64, &'static str)> = Vec::new();
    let mut keep = |i: usize, j: usize, g: f64, kind: &'static str| match best.iter_mut().find(|b| b.0 == i && b.1 == j)
    {
        Some(b) if g < b.2 => *b = (i, j, g, kind),
        Some(_) => {}
        None => best.push((i, j, g, kind)),
    };
    let same = |c: char, k: Option<char>| k.is_some_and(|k| k == c.to_ascii_lowercase());
    for s in 0..n {
        let Some((r0, c0)) = key_pos(chars[s]) else { continue };
        // columns
        for rows in COLUMN_ROWS {
            if rows[0] != r0 {
                continue;
            }
            for dir in [1i64, -1] {
                let p = rows.len();
                let mut len = 0;
                while s + len < n && same(chars[s + len], key_at(rows[len % p], c0 + dir * (len / p) as i64)) {
                    len += 1;
                }
                if len >= 4.max(2 * p) {
                    keep(s, s + len - 1, 10.0 * 12.0 * 2.0 * len as f64, "columns");
                }
            }
        }
        // blocks of rows
        for k in 3..=10usize {
            for dir in [1i64, -1] {
                let seg = |at: usize, row: usize| {
                    (0..k).all(|x| at + x < n && same(chars[at + x], key_at(row, c0 + dir * x as i64)))
                };
                if !seg(s, r0) {
                    continue;
                }
                let mut rows = alloc::vec![r0];
                while let Some(r) = (0..ROWS.len()).find(|&r| seg(s + rows.len() * k, r)) {
                    rows.push(r);
                }
                if rows.len() >= 2 && rows.iter().any(|&r| r != r0) {
                    let g = 10.0 * 8.0 * 2.0 * crate::math::powi(5.0, rows.len() as u32);
                    keep(s, s + rows.len() * k - 1, g, "rows");
                }
            }
        }
    }
    for (i, j, g, kind) in best {
        let tok = token(chars, i, j);
        let case = uppercase_variations(&tok);
        out.push(Match {
            pattern: Pattern::Walk,
            i,
            j,
            word: tok.to_ascii_lowercase(),
            token: tok,
            kind,
            uppercase_variations: case,
            pre: g * case,
            ..Match::default()
        });
    }
}

// ---------------------------------------------------------------- Hangul sequences

const CONSONANTS: [char; 14] = ['ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
const VOWELS: [char; 10] = ['ㅏ', 'ㅑ', 'ㅓ', 'ㅕ', 'ㅗ', 'ㅛ', 'ㅜ', 'ㅠ', 'ㅡ', 'ㅣ'];
const NUMERALS: [char; 10] = ['일', '이', '삼', '사', '오', '육', '칠', '팔', '구', '십'];

/// Places of a character in the Hangul orders: (order, place). 이 is both
/// the numeral two and ㅇ+ㅣ, so a letter can have two.
fn orders(c: char) -> Vec<(u32, usize)> {
    let mut v = Vec::new();
    if let Some(p) = CONSONANTS.iter().position(|&x| x == c) {
        v.push((0, p));
    }
    if let Some(p) = VOWELS.iter().position(|&x| x == c) {
        v.push((1, p));
    }
    if let Some(p) = NUMERALS.iter().position(|&x| x == c) {
        v.push((2, p));
    }
    // 가나다라..하 with one vowel and no final: one order per vowel
    if let Some((cho, jung, None)) = beolsik::parts(c) {
        if let Some(p) = CONSONANTS.iter().position(|&x| x == cho) {
            v.push((jung as u32, p));
        }
    }
    v
}

/// The order and step that lead from `a` to `b`, if any (`want` asks for one).
fn step(a: char, b: char, want: Option<(u32, i64)>) -> Option<(u32, i64, usize)> {
    for (oa, pa) in orders(a) {
        for (ob, pb) in orders(b) {
            let st = pb as i64 - pa as i64;
            if oa == ob && st.abs() == 1 && want.is_none_or(|w| w == (oa, st)) {
                return Some((oa, st, pa));
            }
        }
    }
    None
}

/// Runs of three or more letters one step apart in a Hangul order
/// (가나다라, 거너더러, ㄱㄴㄷ, ㅏㅑㅓ, 일이삼사, and backwards):
/// (first, last, guesses, kind).
fn hangul_sequence_spans(text: &[char]) -> Vec<(usize, usize, f64, &'static str)> {
    let mut out = Vec::new();
    let mut s = 0;
    while s + 1 < text.len() {
        let Some((o, st, p)) = step(text[s], text[s + 1], None) else {
            s += 1;
            continue;
        };
        let mut e = s + 1;
        while e + 1 < text.len() && step(text[e], text[e + 1], Some((o, st))).is_some() {
            e += 1;
        }
        if e - s + 1 >= 3 {
            let (space, kind) = match o {
                0 => (14.0, "consonants"),
                1 => (10.0, "vowels"),
                2 => (10.0, "numerals"),
                _ => (14.0, "syllables"),
            };
            let first = (st > 0 && p == 0) || (st < 0 && p as f64 == space - 1.0);
            let mut base = if first { 4.0 } else { space };
            if st < 0 {
                base *= 2.0;
            }
            out.push((s, e, base * (e - s + 1) as f64, kind));
        }
        s = e;
    }
    out
}

fn hangul_sequences(chars: &[char], out: &mut Vec<Match>) {
    for (a, b, g, kind) in hangul_sequence_spans(chars) {
        out.push(Match {
            pattern: Pattern::HangulSequence,
            i: a,
            j: b,
            token: token(chars, a, b),
            word: token(chars, a, b),
            kind,
            pre: g,
            ..Match::default()
        });
    }
}

// ---------------------------------------------------------------- dates and numbers

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// A real calendar day (`y` 0 for a day of any year, so 2/29 counts).
pub(crate) fn valid_date(y: i64, m: i64, d: i64) -> bool {
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y == 0 || leap(y) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d)
}

fn year_space(y: i64) -> f64 {
    (y - REFERENCE_YEAR).abs().max(20) as f64
}

fn full_year(yy: i64) -> i64 {
    if yy >= 30 { 1900 + yy } else { 2000 + yy }
}

fn birthday(
    chars: &[char],
    i: usize,
    j: usize,
    y: i64,
    m: i64,
    d: i64,
    sep: &str,
    kind: &'static str,
    g: f64,
) -> Match {
    Match {
        pattern: Pattern::Birthday,
        i,
        j,
        token: token(chars, i, j),
        word: match (y, m) {
            (0, _) => alloc::format!("{m:02}-{d:02}"),
            (_, 0) => alloc::format!("{y:04}"),
            _ => alloc::format!("{y:04}-{m:02}-{d:02}"),
        },
        separator: sep.into(),
        year: y as i32,
        month: m as u32,
        day: d as u32,
        kind,
        pre: g,
        ..Match::default()
    }
}

/// Korean-order dates: YYYYMMDD and YYMMDD (also with `.`, `-`, `/` or a
/// space between the parts), MMDD, and 1995년 3월 15일, 3월15일, 95년생.
/// A date inside a longer one is dropped, as zxcvbn drops its dates.
pub(crate) fn birthday_match(chars: &[char]) -> Vec<Match> {
    let n = chars.len();
    let mut found: Vec<Match> = Vec::new();
    let digits = |a: usize, b: usize| a < b && b <= n && chars[a..b].iter().all(char::is_ascii_digit);
    for i in 0..n {
        // without separators
        for len in [8usize, 6, 4] {
            if !digits(i, i + len) {
                continue;
            }
            let t = &chars[i..i + len];
            let (y, m, d) = match len {
                8 => (number(&t[..4]), number(&t[4..6]), number(&t[6..])),
                6 => (full_year(number(&t[..2])), number(&t[2..4]), number(&t[4..])),
                _ => (0, number(&t[..2]), number(&t[2..])),
            };
            if (len == 8 && !(1900..=2099).contains(&y)) || !valid_date(y, m, d) {
                continue;
            }
            let (kind, g) = match len {
                8 => ("yyyymmdd", year_space(y) * 365.0),
                6 => ("yymmdd", year_space(y) * 365.0),
                _ => ("mmdd", 366.0),
            };
            found.push(birthday(chars, i, i + len - 1, y, m, d, "", kind, g));
        }
        // with separators: YYYY.M.D or YY.M.D
        for ylen in [4usize, 2] {
            if !digits(i, i + ylen) || i + ylen >= n {
                continue;
            }
            let sep = chars[i + ylen];
            if !matches!(sep, '.' | '-' | '/' | ' ') {
                continue;
            }
            let a = i + ylen + 1;
            let ml = (a..n.min(a + 2)).take_while(|&k| chars[k].is_ascii_digit()).count();
            if ml == 0 || a + ml >= n || chars[a + ml] != sep {
                continue;
            }
            let b = a + ml + 1;
            let dl = (b..n.min(b + 2)).take_while(|&k| chars[k].is_ascii_digit()).count();
            if dl == 0 {
                continue;
            }
            let yv = number(&chars[i..i + ylen]);
            let y = if ylen == 4 { yv } else { full_year(yv) };
            let (m, d) = (number(&chars[a..a + ml]), number(&chars[b..b + dl]));
            if (ylen == 4 && !(1900..=2099).contains(&y)) || !valid_date(y, m, d) {
                continue;
            }
            let mut s = String::new();
            s.push(sep);
            found.push(birthday(chars, i, b + dl - 1, y, m, d, &s, "separated", year_space(y) * 365.0 * 4.0));
        }
        // Hangul: [YY|YYYY]년 [M월 D일] | M월 D일 | YY년생
        if let Some(m) = hangul_date(chars, i) {
            found.push(m);
        }
    }
    let keep: Vec<bool> =
        found.iter().map(|m| !found.iter().any(|o| (o.i, o.j) != (m.i, m.j) && o.i <= m.i && o.j >= m.j)).collect();
    found.into_iter().zip(keep).filter(|(_, k)| *k).map(|(m, _)| m).collect()
}

/// Digits at `at` (one to `max` of them) then `unit`: (value, how many
/// digits, where the unit is, where the next part starts after any spaces).
fn number_then(chars: &[char], at: usize, max: usize, unit: char) -> Option<(i64, usize, usize, usize)> {
    let n = chars.len();
    let len = (at..n.min(at + max)).take_while(|&k| chars[k].is_ascii_digit()).count();
    if len == 0 || at + len >= n || chars[at + len] != unit {
        return None;
    }
    let unit_at = at + len;
    let mut next = unit_at + 1;
    while next < n && chars[next] == ' ' {
        next += 1;
    }
    Some((number(&chars[at..unit_at]), len, unit_at, next))
}

fn hangul_date(chars: &[char], i: usize) -> Option<Match> {
    if i > 0 && chars[i - 1].is_ascii_digit() {
        return None;
    }
    if let Some((yv, ylen, year_at, after_year)) = number_then(chars, i, 4, '년') {
        if ylen != 2 && ylen != 4 {
            return None;
        }
        let y = if ylen == 4 { yv } else { full_year(yv) };
        if !(1900..=2099).contains(&y) {
            return None;
        }
        if let Some((m, _, _, after_month)) = number_then(chars, after_year, 2, '월') {
            let (d, _, day_at, _) = number_then(chars, after_month, 2, '일')?;
            return valid_date(y, m, d)
                .then(|| birthday(chars, i, day_at, y, m, d, "", "hangul", year_space(y) * 365.0));
        }
        if chars.get(year_at + 1) == Some(&'생') {
            return Some(birthday(chars, i, year_at + 1, y, 0, 0, "", "hangul-year", year_space(y)));
        }
        return None;
    }
    let (m, _, _, after_month) = number_then(chars, i, 2, '월')?;
    let (d, _, day_at, _) = number_then(chars, after_month, 2, '일')?;
    valid_date(0, m, d).then(|| birthday(chars, i, day_at, 0, m, d, "", "hangul", 366.0))
}

/// Personal numbers count as known to whoever targets the person: 10⁴
/// guesses, like a password from the top ten thousand.
const KNOWN: f64 = 10_000.0;

/// Korean mobile numbers (010-1234-5678, 01012345678, 010-1234), landline
/// numbers written with separators (02-123-4567), and resident registration
/// numbers (YYMMDD-NNNNNNN with a real date and a valid sex/century digit).
fn numbers(chars: &[char], out: &mut Vec<Match>) {
    let n = chars.len();
    let dig = |k: usize| k < n && chars[k].is_ascii_digit();
    let run = |at: usize, max: usize| (at..n.min(at + max)).take_while(|&k| chars[k].is_ascii_digit()).count();
    let push = |out: &mut Vec<Match>, i: usize, j: usize, pattern: Pattern, kind: &'static str| {
        let word: String = chars[i..=j].iter().filter(|c| c.is_ascii_digit()).collect();
        out.push(Match { pattern, i, j, token: token(chars, i, j), word, kind, pre: KNOWN, ..Match::default() });
    };
    for i in 0..n {
        if i > 0 && dig(i - 1) {
            continue;
        }
        // mobile: 01[016789] sep? 3-4 digits sep? 4 digits, or the first two parts
        if i + 3 <= n && chars[i] == '0' && chars[i + 1] == '1' && "016789".contains(chars[i + 2]) {
            let mut a = i + 3;
            let sep = (a < n && matches!(chars[a], '-' | '.' | ' ')).then(|| chars[a]);
            if sep.is_some() {
                a += 1;
            }
            let mid = run(a, 4);
            if mid >= 3 {
                let mut b = a + mid;
                let sep_ok = match sep {
                    Some(s) => b < n && chars[b] == s,
                    None => true,
                };
                if sep.is_some() && sep_ok {
                    b += 1;
                }
                if sep_ok && run(b, 4) == 4 && !dig(b + 4) {
                    push(out, i, b + 3, Pattern::Phone, "mobile");
                } else if sep.is_none() && mid == 4 && run(a + 3, 4) == 4 && !dig(a + 7) {
                    push(out, i, a + 6, Pattern::Phone, "mobile");
                } else if mid == 4 && !dig(a + 4) {
                    push(out, i, a + 3, Pattern::Phone, "mobile-part");
                }
            }
        }
        // landline with separators: 02-123-4567, 031-123-4567
        if chars[i] == '0' {
            let area = run(i, 3);
            if (2..=3).contains(&area) && i + area < n && matches!(chars[i + area], '-' | ')' | '.' | ' ') {
                let a = i + area + 1;
                let mid = run(a, 4);
                let b = a + mid;
                if mid >= 3 && b < n && matches!(chars[b], '-' | '.' | ' ') && run(b + 1, 4) == 4 && !dig(b + 5) {
                    let code = number(&chars[i..i + area]);
                    let real = matches!(code, 2 | 31..=33 | 41..=44 | 51..=55 | 61..=64 | 70);
                    if real {
                        push(out, i, b + 4, Pattern::Phone, "landline");
                    }
                }
            }
        }
        // resident registration number: YYMMDD -? [1-8] NNNNNN
        if run(i, 6) == 6 {
            let mut a = i + 6;
            if a < n && chars[a] == '-' {
                a += 1;
            }
            if run(a, 7) == 7 && !dig(a + 7) {
                let yy = number(&chars[i..i + 2]);
                let (m, d) = (number(&chars[i + 2..i + 4]), number(&chars[i + 4..i + 6]));
                let century = match chars[a] {
                    '1' | '2' | '5' | '6' => Some(1900),
                    '3' | '4' | '7' | '8' => Some(2000),
                    '9' | '0' => Some(1800),
                    _ => None,
                };
                if let Some(c) = century {
                    if valid_date(c + yy, m, d) {
                        push(out, i, a + 6, Pattern::Rrn, "rrn");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn romanization() {
        for (h, r) in [
            ("사랑해", "saranghae"),
            ("안녕하세요", "annyeonghaseyo"),
            ("대한민국", "daehanminguk"),
            ("감사합니다", "gamsahamnida"),
            ("한국어", "hangugeo"),
            ("좋아", "joa"),
            ("설날", "seollal"),
            ("신라", "silla"),
            ("종로", "jongno"),
            ("국립", "gungnip"),
            ("독도", "dokdo"),
            ("고양이", "goyangi"),
            ("없어", "eopseo"),
            ("읽어", "ilgeo"),
        ] {
            assert_eq!(romanize(h), r, "{h}");
        }
    }

    #[test]
    fn dates() {
        assert!(valid_date(2000, 2, 29));
        assert!(!valid_date(1900, 2, 29));
        assert!(valid_date(0, 2, 29));
        assert!(!valid_date(2024, 4, 31));
    }
}
