//! zxcvbn 4.5.0's matchers (`matching.py`), match for match: the same
//! matches, in the same order, with the same fields. Differences, all outside
//! what zxcvbn's own lists and tests touch: `\d` is ASCII here (Python's
//! takes any Unicode digit), a character whose lower case is two characters
//! keeps its case (Python's `lower()` would shift every index after it), and
//! a line break is an ordinary character (Python's `$` also matches before a
//! final line break, and `int()` skips one).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::dict::Dicts;
use crate::korean::{self, Names};
use crate::{Match, Pattern, graphs, scoring};

pub(crate) struct Ctx<'a> {
    pub dicts: &'a Dicts,
    pub names: &'a Names,
    pub korean: bool,
}

pub(crate) fn token(chars: &[char], i: usize, j: usize) -> String {
    chars[i..=j].iter().collect()
}

/// Stable sort by (i, j), as Python's `sorted(..., key=lambda x: (x['i'], x['j']))`.
pub(crate) fn sort_ij(m: &mut [Match]) {
    m.sort_by_key(|x| (x.i, x.j));
}

/// All matches, sorted by (i, j); ties keep matcher order.
pub(crate) fn omnimatch(ctx: &Ctx, chars: &[char]) -> Vec<Match> {
    let mut m = dictionary_match(ctx.dicts, chars);
    m.extend(reverse_dictionary_match(ctx.dicts, chars));
    m.extend(l33t_match(ctx.dicts, chars));
    m.extend(spatial_match(chars));
    m.extend(repeat_match(ctx, chars));
    m.extend(sequence_match(chars));
    m.extend(regex_match(chars, ctx.korean));
    if ctx.korean {
        // before zxcvbn's dates, so a Korean reading wins a tie
        m.extend(korean::birthday_match(chars));
    }
    m.extend(date_match(chars));
    if ctx.korean {
        m.extend(korean::korean_match(ctx, chars));
    }
    sort_ij(&mut m);
    m
}

/// A character in lower case, when that is one character.
pub(crate) fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(a), None) => a,
        _ => c,
    }
}

/// The lower-cased text and the byte offset of every character (and the end).
fn lowered(chars: &[char]) -> (String, Vec<usize>) {
    let mut s = String::with_capacity(chars.len());
    let mut offs = Vec::with_capacity(chars.len() + 1);
    for &c in chars {
        offs.push(s.len());
        s.push(lower(c));
    }
    offs.push(s.len());
    (s, offs)
}

pub(crate) fn dictionary_match(dicts: &Dicts, chars: &[char]) -> Vec<Match> {
    let mut out = Vec::new();
    let n = chars.len();
    let (low, offs) = lowered(chars);
    for i in 0..n {
        for j in i..n.min(i + dicts.max_chars) {
            let w = &low[offs[i]..offs[j + 1]];
            for h in dicts.get(w) {
                out.push(Match {
                    pattern: Pattern::Dictionary,
                    i,
                    j,
                    token: token(chars, i, j),
                    word: String::from(w),
                    rank: h.rank,
                    dict: Some(h.dict),
                    ..Match::default()
                });
            }
        }
    }
    out
}

fn reverse_dictionary_match(dicts: &Dicts, chars: &[char]) -> Vec<Match> {
    let n = chars.len();
    let rev: Vec<char> = chars.iter().rev().copied().collect();
    let mut out = dictionary_match(dicts, &rev);
    for m in &mut out {
        let (i, j) = (n - 1 - m.j, n - 1 - m.i);
        m.i = i;
        m.j = j;
        m.token = token(chars, i, j);
        m.reversed = true;
    }
    sort_ij(&mut out);
    out
}

const L33T_TABLE: [(char, &[char]); 12] = [
    ('a', &['4', '@']),
    ('b', &['8']),
    ('c', &['(', '{', '[', '<']),
    ('e', &['3']),
    ('g', &['6', '9']),
    ('i', &['1', '!', '|']),
    ('l', &['1', '|', '7']),
    ('o', &['0']),
    ('s', &['$', '5']),
    ('t', &['+', '7']),
    ('x', &['%']),
    ('z', &['2']),
];

/// zxcvbn's `enumerate_l33t_subs`: every way to read the l33t characters of
/// the password, as (l33t character, letter) lists, deduplicated.
fn enumerate_l33t_subs(table: &[(char, Vec<char>)]) -> Vec<Vec<(char, char)>> {
    let mut subs: Vec<Vec<(char, char)>> = vec![Vec::new()];
    for (key, l33ts) in table {
        let mut next: Vec<Vec<(char, char)>> = Vec::new();
        for &l33t in l33ts {
            for sub in &subs {
                match sub.iter().position(|&(c, _)| c == l33t) {
                    None => {
                        let mut ext = sub.clone();
                        ext.push((l33t, *key));
                        next.push(ext);
                    }
                    Some(dup) => {
                        let mut alt = sub.clone();
                        alt.remove(dup);
                        alt.push((l33t, *key));
                        next.push(sub.clone());
                        next.push(alt);
                    }
                }
            }
        }
        // dedup by the sorted (letter, l33t) pairs
        let mut seen: Vec<Vec<(char, char)>> = Vec::new();
        subs = Vec::new();
        for sub in next {
            let mut label: Vec<(char, char)> = sub.iter().map(|&(v, k)| (k, v)).collect();
            label.sort();
            if !seen.contains(&label) {
                seen.push(label);
                subs.push(sub);
            }
        }
    }
    subs
}

fn l33t_match(dicts: &Dicts, chars: &[char]) -> Vec<Match> {
    let mut table: Vec<(char, Vec<char>)> = Vec::new();
    for (letter, subs) in L33T_TABLE {
        let relevant: Vec<char> = subs.iter().copied().filter(|s| chars.contains(s)).collect();
        if !relevant.is_empty() {
            table.push((letter, relevant));
        }
    }
    let mut out: Vec<Match> = Vec::new();
    for sub in enumerate_l33t_subs(&table) {
        if sub.is_empty() {
            break;
        }
        let subbed: Vec<char> =
            chars.iter().map(|c| sub.iter().find(|(l, _)| l == c).map_or(*c, |&(_, letter)| letter)).collect();
        for mut m in dictionary_match(dicts, &subbed) {
            let tok = &chars[m.i..=m.j];
            if tok.iter().map(|&c| lower(c)).eq(m.word.chars()) {
                // only matches that contain an actual substitution
                continue;
            }
            m.l33t = sub.iter().filter(|(l, _)| tok.contains(l)).copied().collect();
            m.token = tok.iter().collect();
            if tok.len() > 1 && !out.contains(&m) {
                // an identical match from another reading adds nothing
                out.push(m);
            }
        }
    }
    sort_ij(&mut out);
    out
}

/// A keyboard graph: each key's neighbours.
#[derive(Clone, Copy)]
pub(crate) enum Graph {
    Board(&'static [(char, [&'static str; 6])]),
    Pad(&'static [(char, [&'static str; 8])]),
}

impl Graph {
    fn neighbours(self, c: char) -> &'static [&'static str] {
        match self {
            Graph::Board(g) => g.binary_search_by(|(k, _)| k.cmp(&c)).map_or(&[], |i| &g[i].1[..]),
            Graph::Pad(g) => g.binary_search_by(|(k, _)| k.cmp(&c)).map_or(&[], |i| &g[i].1[..]),
        }
    }

    fn len(self) -> usize {
        match self {
            Graph::Board(g) => g.len(),
            Graph::Pad(g) => g.len(),
        }
    }

    /// zxcvbn's `calc_average_degree`.
    pub fn average_degree(self) -> f64 {
        let mut sum = 0usize;
        match self {
            Graph::Board(g) => g.iter().for_each(|(_, n)| sum += n.iter().filter(|x| !x.is_empty()).count()),
            Graph::Pad(g) => g.iter().for_each(|(_, n)| sum += n.iter().filter(|x| !x.is_empty()).count()),
        }
        sum as f64 / self.len() as f64
    }

    pub fn starting_positions(self) -> usize {
        self.len()
    }
}

pub(crate) const GRAPHS: [(&str, Graph); 4] = [
    ("qwerty", Graph::Board(graphs::QWERTY)),
    ("dvorak", Graph::Board(graphs::DVORAK)),
    ("keypad", Graph::Pad(graphs::KEYPAD)),
    ("mac_keypad", Graph::Pad(graphs::MAC_KEYPAD)),
];

const SHIFTED: &str = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?";

pub(crate) fn spatial_match(chars: &[char]) -> Vec<Match> {
    let mut out = Vec::new();
    for (name, graph) in GRAPHS {
        spatial_helper(chars, graph, name, &mut out);
    }
    sort_ij(&mut out);
    out
}

fn spatial_helper(chars: &[char], graph: Graph, name: &'static str, out: &mut Vec<Match>) {
    let n = chars.len();
    let board = matches!(graph, Graph::Board(_));
    let mut i = 0;
    while i + 1 < n {
        let mut j = i + 1;
        let mut last_direction: Option<usize> = None;
        let mut turns = 0;
        let mut shifted_count = u32::from(board && SHIFTED.contains(chars[i]));
        loop {
            let adjacents = graph.neighbours(chars[j - 1]);
            let mut found = false;
            if j < n {
                let cur = chars[j];
                for (dir, adj) in adjacents.iter().enumerate() {
                    if !adj.is_empty() && adj.contains(cur) {
                        found = true;
                        if adj.chars().position(|c| c == cur) == Some(1) {
                            shifted_count += 1;
                        }
                        if last_direction != Some(dir) {
                            turns += 1;
                            last_direction = Some(dir);
                        }
                        break;
                    }
                }
            }
            if found {
                j += 1;
            } else {
                if j - i > 2 {
                    out.push(Match {
                        pattern: Pattern::Spatial,
                        i,
                        j: j - 1,
                        token: token(chars, i, j - 1),
                        kind: name,
                        turns,
                        shifted_count,
                        ..Match::default()
                    });
                }
                i = j;
                break;
            }
        }
    }
}

/// Does a repetition of `chars[s..s+l]` follow it? (`.` never matches a line break.)
fn square(chars: &[char], s: usize, l: usize) -> bool {
    s + 2 * l <= chars.len() && chars[s..s + l] == chars[s + l..s + 2 * l]
}

/// Repetitions of `chars[s..s+l]` right after it.
fn reps(chars: &[char], s: usize, l: usize) -> usize {
    let mut k = 0;
    while s + (k + 2) * l <= chars.len() && chars[s + (k + 1) * l..s + (k + 2) * l] == chars[s..s + l] {
        k += 1;
    }
    k
}

/// zxcvbn's repeat matcher: the regexes `(.+)\1+` (greedy) and `(.+?)\1+`
/// (lazy) searched from where the last repeat ended; the longer wins, and the
/// repeated text is the shortest unit of the winner.
fn repeat_match(ctx: &Ctx, chars: &[char]) -> Vec<Match> {
    let n = chars.len();
    let mut out = Vec::new();
    let mut last = 0;
    'search: while last < n {
        for s in last..n {
            // the group may not run over a line break
            let room = chars[s..].iter().position(|&c| c == '\n').unwrap_or(n - s);
            let Some(lazy) = (1..=room / 2).find(|&l| square(chars, s, l)) else { continue };
            let greedy = (1..=room / 2).rev().find(|&l| square(chars, s, l)).unwrap_or(lazy);
            let glen = greedy * (1 + reps(chars, s, greedy));
            let llen = lazy * (1 + reps(chars, s, lazy));
            let (len, base_len) = if glen > llen {
                // the shortest unit that the greedy match is a repetition of
                let t = &chars[s..s + glen];
                let unit = (1..=glen / 2).find(|&u| glen % u == 0 && (u..glen).all(|x| t[x] == t[x % u]));
                (glen, unit.unwrap_or(greedy))
            } else {
                (llen, lazy)
            };
            let (i, j) = (s, s + len - 1);
            let base: Vec<char> = chars[s..s + base_len].to_vec();
            let base_matches = omnimatch(ctx, &base);
            let analysis = scoring::most_guessable(ctx, &base, base_matches);
            out.push(Match {
                pattern: Pattern::Repeat,
                i,
                j,
                token: token(chars, i, j),
                base_token: base.iter().collect(),
                base_matches: analysis.sequence,
                base_guesses: analysis.guesses,
                repeat_count: len as f64 / base_len as f64,
                ..Match::default()
            });
            last = j + 1;
            continue 'search;
        }
        break;
    }
    out
}

const MAX_DELTA: i64 = 5;

fn sequence_match(chars: &[char]) -> Vec<Match> {
    let n = chars.len();
    let mut out = Vec::new();
    if n <= 1 {
        return out;
    }
    let mut update = |i: usize, j: usize, delta: i64| {
        if (j - i > 1 || delta.abs() == 1) && 0 < delta.abs() && delta.abs() <= MAX_DELTA {
            let t = &chars[i..=j];
            let (name, space) = if t.iter().all(char::is_ascii_lowercase) {
                ("lower", 26)
            } else if t.iter().all(char::is_ascii_uppercase) {
                ("upper", 26)
            } else if t.iter().all(char::is_ascii_digit) {
                ("digits", 10)
            } else {
                ("unicode", 26)
            };
            out.push(Match {
                pattern: Pattern::Sequence,
                i,
                j,
                token: t.iter().collect(),
                kind: name,
                sequence_space: space,
                ascending: delta > 0,
                ..Match::default()
            });
        }
    };
    let mut i = 0;
    let mut last_delta: Option<i64> = None;
    for k in 1..n {
        let delta = chars[k] as i64 - chars[k - 1] as i64;
        let ld = *last_delta.get_or_insert(delta);
        if delta == ld {
            continue;
        }
        let j = k - 1;
        update(i, j, ld);
        i = j;
        last_delta = Some(delta);
    }
    update(i, n - 1, last_delta.unwrap_or(0));
    out
}

/// zxcvbn's recent years, `19\d\d|200\d|201\d`, leftmost first, without
/// overlaps. The Korean profile adds 2020 to 2029, wherever they are, so that
/// they hide none of zxcvbn's.
fn regex_match(chars: &[char], korean: bool) -> Vec<Match> {
    let mut out = Vec::new();
    let d = |c: char| c.is_ascii_digit();
    let mut free = 0; // where zxcvbn's last year ended
    for (s, t) in chars.windows(4).enumerate() {
        let zxcvbn = s >= free
            && ((t[0] == '1' && t[1] == '9' && d(t[2]) && d(t[3]))
                || (t[0] == '2' && t[1] == '0' && (t[2] == '0' || t[2] == '1') && d(t[3])));
        if zxcvbn {
            free = s + 4;
        }
        if zxcvbn || (korean && t[0] == '2' && t[1] == '0' && t[2] == '2' && d(t[3])) {
            out.push(Match {
                pattern: Pattern::Regex,
                i: s,
                j: s + 3,
                token: t.iter().collect(),
                kind: "recent_year",
                year: number(t) as i32,
                ..Match::default()
            });
        }
    }
    out
}

pub(crate) fn number(digits: &[char]) -> i64 {
    digits.iter().fold(0i64, |a, &c| a.saturating_mul(10).saturating_add(c as i64 - '0' as i64))
}

pub(crate) const DATE_MIN_YEAR: i64 = 1000;
pub(crate) const DATE_MAX_YEAR: i64 = 2050;

const DATE_SPLITS: [&[(usize, usize)]; 5] = [
    &[(1, 2), (2, 3)],                 // 4
    &[(1, 3), (2, 3)],                 // 5
    &[(1, 2), (2, 4), (4, 5)],         // 6
    &[(1, 3), (2, 3), (4, 5), (4, 6)], // 7
    &[(2, 4), (4, 6)],                 // 8
];

/// Python's `\s` (Unicode whitespace, including U+001C..U+001F).
pub(crate) fn py_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{1c}'..='\u{1f}' | ' ')
        || (!c.is_ascii() && c.is_whitespace())
}

fn date_sep(c: char) -> bool {
    py_space(c) || matches!(c, '/' | '\\' | '_' | '.' | '-')
}

fn date_match(chars: &[char]) -> Vec<Match> {
    let n = chars.len();
    let mut matches: Vec<Match> = Vec::new();
    // without separator: 4 to 8 digits
    for i in 0..n.saturating_sub(3) {
        for j in i + 3..i + 8 {
            if j >= n {
                break;
            }
            let t = &chars[i..=j];
            if !t.iter().all(char::is_ascii_digit) {
                continue;
            }
            let mut best: Option<(i64, i64, i64)> = None;
            let mut best_d = 0;
            for &(k, l) in DATE_SPLITS[t.len() - 4] {
                if let Some(dmy) = map_ints_to_dmy([number(&t[..k]), number(&t[k..l]), number(&t[l..])]) {
                    let d = (dmy.0 - scoring::REFERENCE_YEAR).abs();
                    if best.is_none() || d < best_d {
                        best = Some(dmy);
                        best_d = d;
                    }
                }
            }
            if let Some((year, month, day)) = best {
                matches.push(Match {
                    pattern: Pattern::Date,
                    i,
                    j,
                    token: t.iter().collect(),
                    year: year as i32,
                    month: month as u32,
                    day: day as u32,
                    ..Match::default()
                });
            }
        }
    }
    // with separators: 6 to 10 characters, d{1,4} s d{1,2} s d{1,4}
    for i in 0..n.saturating_sub(5) {
        for j in i + 5..i + 10 {
            if j >= n {
                break;
            }
            let t = &chars[i..=j];
            let Some((a, sep, b, c)) = split_separated(t) else { continue };
            if let Some((year, month, day)) = map_ints_to_dmy([a, b, c]) {
                matches.push(Match {
                    pattern: Pattern::Date,
                    i,
                    j,
                    token: t.iter().collect(),
                    separator: sep.into(),
                    year: year as i32,
                    month: month as u32,
                    day: day as u32,
                    ..Match::default()
                });
            }
        }
    }
    // drop dates inside other dates
    let keep: Vec<bool> =
        matches.iter().map(|m| !matches.iter().any(|o| (o.i, o.j) != (m.i, m.j) && o.i <= m.i && o.j >= m.j)).collect();
    let mut out: Vec<Match> = matches.into_iter().zip(keep).filter(|(_, k)| *k).map(|(m, _)| m).collect();
    sort_ij(&mut out);
    out
}

/// `^(\d{1,4})([\s/\\_.-])(\d{1,2})\2(\d{1,4})$`
fn split_separated(t: &[char]) -> Option<(i64, char, i64, i64)> {
    let a = t.iter().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=4).contains(&a) || a >= t.len() || !date_sep(t[a]) {
        return None;
    }
    let sep = t[a];
    let rest = &t[a + 1..];
    let b = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=2).contains(&b) || b >= rest.len() || rest[b] != sep {
        return None;
    }
    let last = &rest[b + 1..];
    if !(1..=4).contains(&last.len()) || !last.iter().all(char::is_ascii_digit) {
        return None;
    }
    Some((number(&t[..a]), sep, number(&rest[..b]), number(last)))
}

/// zxcvbn's `map_ints_to_dmy`: (year, month, day) or nothing.
pub(crate) fn map_ints_to_dmy(ints: [i64; 3]) -> Option<(i64, i64, i64)> {
    if ints[1] > 31 || ints[1] <= 0 {
        return None;
    }
    let (mut over_12, mut over_31, mut under_1) = (0, 0, 0);
    for &x in &ints {
        if (99 < x && x < DATE_MIN_YEAR) || x > DATE_MAX_YEAR {
            return None;
        }
        over_31 += (x > 31) as u32;
        over_12 += (x > 12) as u32;
        under_1 += (x <= 0) as u32;
    }
    if over_31 >= 2 || over_12 == 3 || under_1 >= 2 {
        return None;
    }
    let splits = [(ints[2], [ints[0], ints[1]]), (ints[0], [ints[1], ints[2]])];
    for (y, rest) in splits {
        if (DATE_MIN_YEAR..=DATE_MAX_YEAR).contains(&y) {
            return map_ints_to_dm(rest).map(|(d, m)| (y, m, d));
        }
    }
    for (y, rest) in splits {
        if let Some((d, m)) = map_ints_to_dm(rest) {
            return Some((two_to_four_digit_year(y), m, d));
        }
    }
    None
}

fn map_ints_to_dm(ints: [i64; 2]) -> Option<(i64, i64)> {
    for (d, m) in [(ints[0], ints[1]), (ints[1], ints[0])] {
        if (1..=31).contains(&d) && (1..=12).contains(&m) {
            return Some((d, m));
        }
    }
    None
}

fn two_to_four_digit_year(y: i64) -> i64 {
    if y > 99 {
        y
    } else if y > 50 {
        y + 1900
    } else {
        y + 2000
    }
}
