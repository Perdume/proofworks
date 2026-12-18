//! zxcvbn 4.5.0's search for the cheapest cover (`scoring.py`): the same
//! dynamic program over (end, number of matches), with Python's dict order
//! kept (it decides ties), and the same guess estimates. Python counts in
//! `Decimal` (28 digits), pwko in `f64`, so guesses agree to about 15 digits.

use alloc::vec::Vec;

use crate::beolsik;
use crate::matching::{Ctx, GRAPHS, lower, token};
use crate::math::{factorial, n_ck, pow10, powi};
use crate::{Match, Pattern, Typed};

pub(crate) const REFERENCE_YEAR: i64 = 2017;
const MIN_YEAR_SPACE: i64 = 20;
const MIN_GUESSES_BEFORE_GROWING_SEQUENCE: f64 = 10000.0;
const MIN_SUBMATCH_GUESSES_SINGLE_CHAR: f64 = 10.0;
const MIN_SUBMATCH_GUESSES_MULTI_CHAR: f64 = 50.0;

pub(crate) struct Analysis {
    pub guesses: f64,
    pub sequence: Vec<Match>,
}

/// A match in the program: one of the found matches, or characters i..=j
/// guessed one by one.
#[derive(Clone, Copy, PartialEq)]
enum M {
    Found(usize),
    Brute(usize, usize),
}

#[derive(Clone, Copy)]
struct Entry {
    l: usize,
    m: M,
    pi: f64,
    g: f64,
}

/// Entries for one end position, in insertion order (Python's dict order).
#[derive(Default)]
struct Slot(Vec<Entry>);

impl Slot {
    fn get(&self, l: usize) -> Option<&Entry> {
        self.0.iter().find(|e| e.l == l)
    }

    fn set(&mut self, e: Entry) {
        match self.0.iter_mut().find(|x| x.l == e.l) {
            Some(x) => *x = e,
            None => self.0.push(e),
        }
    }
}

pub(crate) fn most_guessable(ctx: &Ctx, chars: &[char], mut matches: Vec<Match>) -> Analysis {
    let n = chars.len();
    if n == 0 {
        return Analysis { guesses: 1.0, sequence: Vec::new() };
    }
    for m in &mut matches {
        estimate_guesses(m, n);
    }
    let mut by_j: Vec<Vec<usize>> = (0..n).map(|_| Vec::new()).collect();
    for (k, m) in matches.iter().enumerate() {
        by_j[m.j].push(k);
    }
    for list in &mut by_j {
        list.sort_by_key(|&k| matches[k].i);
    }
    let mut opt: Vec<Slot> = (0..n).map(|_| Slot::default()).collect();
    // Tables, so that every step of the program costs O(1): keys typed up to
    // each character (bruteforce counts 10 a key), l! and 10000^(l-1).
    let mut keys = Vec::with_capacity(n + 1);
    keys.push(0usize);
    for &c in chars {
        keys.push(keys[keys.len() - 1] + if ctx.korean { beolsik::key_count(c) } else { 1 });
    }
    let fact: Vec<f64> = (0..=n + 1).map(factorial).collect();
    let growth: Vec<f64> =
        (0..=n + 1).map(|l| powi(MIN_GUESSES_BEFORE_GROWING_SEQUENCE, (l as u32).saturating_sub(1))).collect();
    let brute = |i: usize, j: usize| brute_guesses(keys[j + 1] - keys[i], j + 1 - i, n);
    let span = |m: M| match m {
        M::Found(k) => (matches[k].i, matches[k].j),
        M::Brute(i, j) => (i, j),
    };
    let guesses = |m: M| match m {
        M::Found(k) => matches[k].guesses,
        M::Brute(i, j) => brute(i, j),
    };
    let update = |opt: &mut Vec<Slot>, m: M, l: usize| {
        let (i, k) = span(m);
        let mut pi = guesses(m);
        if l > 1 {
            pi *= opt[i - 1].get(l - 1).map_or(1.0, |e| e.pi);
        }
        let g = fact[l] * pi + growth[l];
        for e in &opt[k].0 {
            if e.l > l {
                continue;
            }
            if e.g <= g {
                return;
            }
        }
        opt[k].set(Entry { l, m, pi, g });
    };
    for k in 0..n {
        for &mk in &by_j[k] {
            let i = matches[mk].i;
            if i > 0 {
                let ls: Vec<usize> = opt[i - 1].0.iter().map(|e| e.l).collect();
                for l in ls {
                    update(&mut opt, M::Found(mk), l + 1);
                }
            } else {
                update(&mut opt, M::Found(mk), 1);
            }
        }
        // bruteforce matches ending at k
        update(&mut opt, M::Brute(0, k), 1);
        for i in 1..=k {
            let prev: Vec<(usize, M)> = opt[i - 1].0.iter().map(|e| (e.l, e.m)).collect();
            for (l, last) in prev {
                if matches!(last, M::Brute(..)) {
                    continue;
                }
                update(&mut opt, M::Brute(i, k), l + 1);
            }
        }
    }
    // unwind from the end
    let last = &opt[n - 1].0;
    let mut best = last[0];
    for e in &last[1..] {
        if e.g < best.g {
            best = *e;
        }
    }
    let total = best.g;
    let mut seq = Vec::new();
    let (mut k, mut l) = (n as isize - 1, best.l);
    while k >= 0 {
        let Some(e) = opt[k as usize].get(l) else { break };
        seq.push(e.m);
        k = span(e.m).0 as isize - 1;
        l -= 1;
    }
    seq.reverse();
    let sequence = seq
        .into_iter()
        .map(|m| match m {
            M::Found(k) => matches[k].clone(),
            M::Brute(i, j) => {
                let g = brute(i, j);
                Match {
                    pattern: Pattern::Bruteforce,
                    i,
                    j,
                    token: token(chars, i, j),
                    guesses: g,
                    guesses_log10: crate::math::log10(g),
                    ..Match::default()
                }
            }
        })
        .collect();
    Analysis { guesses: total, sequence }
}

fn min_guesses(len: usize, n: usize) -> f64 {
    if len < n {
        if len == 1 { MIN_SUBMATCH_GUESSES_SINGLE_CHAR } else { MIN_SUBMATCH_GUESSES_MULTI_CHAR }
    } else {
        1.0
    }
}

/// zxcvbn's bruteforce guesses for `len` characters typed with `digits` keys
/// (10 a key: a character is one key, Hangul in the Korean profile is its
/// 2-beolsik keys), floored as `estimate_guesses` floors them.
fn brute_guesses(digits: usize, len: usize, n: usize) -> f64 {
    let floor = if len == 1 { MIN_SUBMATCH_GUESSES_SINGLE_CHAR + 1.0 } else { MIN_SUBMATCH_GUESSES_MULTI_CHAR + 1.0 };
    pow10(digits).max(floor).max(min_guesses(len, n))
}

/// zxcvbn's `estimate_guesses`: the pattern's count, at least 10 or 50 when
/// the match is only part of the password.
pub(crate) fn estimate_guesses(m: &mut Match, n: usize) {
    let len = m.j - m.i + 1;
    // typed in the other mode: counted on what the keys spell, then doubled
    let g = if m.typed != Typed::AsIs {
        m.pre
    } else {
        match m.pattern {
            Pattern::Bruteforce => pow10(len),
            Pattern::Dictionary => dictionary_guesses(m),
            Pattern::Spatial => spatial_guesses(m),
            Pattern::Repeat => m.base_guesses * m.repeat_count,
            Pattern::Sequence => sequence_guesses(m),
            Pattern::Regex => (m.year as i64 - REFERENCE_YEAR).abs().max(MIN_YEAR_SPACE) as f64,
            Pattern::Date => date_guesses(m),
            _ => m.pre,
        }
    };
    m.guesses = g.max(min_guesses(len, n));
    m.guesses_log10 = crate::math::log10(m.guesses);
}

pub(crate) fn dictionary_guesses(m: &mut Match) -> f64 {
    m.base_guesses = m.rank as f64;
    m.uppercase_variations = uppercase_variations(&m.token);
    m.l33t_variations = l33t_variations(m);
    let reversed = if m.reversed { 2.0 } else { 1.0 };
    m.base_guesses * m.uppercase_variations * m.l33t_variations * reversed
}

pub(crate) fn spatial_guesses(m: &Match) -> f64 {
    let board = matches!(m.kind, "qwerty" | "dvorak");
    let graph = if board { GRAPHS[0].1 } else { GRAPHS[2].1 };
    let s = graph.starting_positions() as f64;
    let d = graph.average_degree();
    let len = m.token.chars().count() as u64;
    let t = m.turns as u64;
    let mut guesses = 0.0;
    for i in 2..=len {
        let possible_turns = t.min(i - 1) + 1;
        for j in 1..possible_turns {
            guesses += n_ck(i - 1, j - 1) * s * powi(d, j as u32);
        }
    }
    if m.shifted_count > 0 {
        let shifted = m.shifted_count as u64;
        let unshifted = len - shifted;
        if unshifted == 0 {
            guesses *= 2.0;
        } else {
            let mut variations = 0.0;
            for i in 1..=shifted.min(unshifted) {
                variations += n_ck(shifted + unshifted, i);
            }
            guesses *= variations;
        }
    }
    guesses
}

fn sequence_guesses(m: &Match) -> f64 {
    let first = m.token.chars().next().unwrap_or('a');
    let mut base = if matches!(first, 'a' | 'A' | 'z' | 'Z' | '0' | '1' | '9') {
        4.0
    } else if first.is_ascii_digit() {
        10.0
    } else {
        26.0
    };
    if !m.ascending {
        base *= 2.0;
    }
    base * m.token.chars().count() as f64
}

fn date_guesses(m: &Match) -> f64 {
    let year_space = (m.year as i64 - REFERENCE_YEAR).abs().max(MIN_YEAR_SPACE) as f64;
    let g = year_space * 365.0;
    if m.separator.is_empty() { g } else { g * 4.0 }
}

/// zxcvbn's `uppercase_variations`: ways to capitalize like `token`.
pub(crate) fn uppercase_variations(token: &str) -> f64 {
    let upper = |c: &char| c.is_ascii_uppercase();
    let lowerc = |c: &char| c.is_ascii_lowercase();
    let cs: Vec<char> = token.chars().collect();
    let all_lower = !cs.is_empty() && !cs.iter().any(upper);
    if all_lower || cs.iter().all(|&c| lower(c) == c) {
        return 1.0;
    }
    let start_upper = cs.len() >= 2 && upper(&cs[0]) && !cs[1..].iter().any(upper);
    let end_upper = cs.len() >= 2 && upper(&cs[cs.len() - 1]) && !cs[..cs.len() - 1].iter().any(upper);
    let all_upper = !cs.iter().any(lowerc);
    if start_upper || end_upper || all_upper {
        return 2.0;
    }
    let u = cs.iter().filter(|c| c.is_uppercase()).count() as u64;
    let l = cs.iter().filter(|c| c.is_lowercase()).count() as u64;
    let mut variations = 0.0;
    for i in 1..=u.min(l) {
        variations += n_ck(u + l, i);
    }
    variations
}

/// zxcvbn's `l33t_variations`.
fn l33t_variations(m: &Match) -> f64 {
    if m.l33t.is_empty() {
        return 1.0;
    }
    let mut variations = 1.0;
    let cs: Vec<char> = m.token.chars().map(lower).collect();
    for &(subbed, unsubbed) in &m.l33t {
        let s = cs.iter().filter(|&&c| c == subbed).count() as u64;
        let u = cs.iter().filter(|&&c| c == unsubbed).count() as u64;
        if s == 0 || u == 0 {
            variations *= 2.0;
        } else {
            let mut possibilities = 0.0;
            for i in 1..=u.min(s) {
                possibilities += n_ck(u + s, i);
            }
            variations *= possibilities;
        }
    }
    variations
}

/// zxcvbn's score thresholds.
pub(crate) fn guesses_to_score(guesses: f64) -> u8 {
    const DELTA: f64 = 5.0;
    if guesses < 1e3 + DELTA {
        0
    } else if guesses < 1e6 + DELTA {
        1
    } else if guesses < 1e8 + DELTA {
        2
    } else if guesses < 1e10 + DELTA {
        3
    } else {
        4
    }
}
