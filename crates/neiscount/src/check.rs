//! Finding forbidden items in a record text.

use alloc::vec::Vec;
use core::ops::Range;

use crate::matcher::{Stream, is_hangul_syllable};
use crate::rules::{MAX_TERM, NameBefore, Role, Rule, RuleSet};

/// Something the writing guide forbids, found in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding<'r> {
    /// Byte range in the checked text.
    pub span: Range<usize>,
    pub rule_id: &'r str,
    /// Category id, e.g. `lang-test`.
    pub category: &'r str,
    /// Category name, e.g. `공인어학시험`.
    pub label: &'r str,
    pub message: &'r str,
    /// Where the guide says so, e.g. `2026 기재요령 p.18 3.가`.
    pub source: &'r str,
}

/// Checks `text` as a descriptive area (세부능력 및 특기사항, 행동특성 및 종합의견, …): every
/// rule of the set applies.
pub fn check<'r>(text: &str, rules: &'r RuleSet) -> Vec<Finding<'r>> {
    check_area(text, rules, None)
}

/// Checks `text` as the given area (an area id such as `award_name` or `license`): rules
/// that allow that area are skipped. `None` is [`check`].
pub fn check_area<'r>(text: &str, rules: &'r RuleSet, area: Option<&str>) -> Vec<Finding<'r>> {
    let stream = Stream::new(text);
    let n_rules = rules.rules.len();
    let active: Vec<bool> =
        rules.rules.iter().map(|r| !area.is_some_and(|a| r.allow_in.iter().any(|x| x == a))).collect();
    // Matches per rule and role, as stream ranges.
    let mut terms: Vec<Vec<(usize, usize)>> = alloc::vec![Vec::new(); n_rules];
    let mut near: Vec<Vec<(usize, usize)>> = alloc::vec![Vec::new(); n_rules];
    let mut unless: Vec<Vec<(usize, usize)>> = alloc::vec![Vec::new(); n_rules];
    rules.automaton.find_all(&stream.chars, |p, s, e| {
        for u in &rules.uses[p as usize] {
            let r = u.rule as usize;
            if !active[r] || !valid(text, &stream, u, s, e) {
                continue;
            }
            match u.role {
                Role::Term => terms[r].push((s, e)),
                Role::Near => near[r].push((s, e)),
                Role::Unless => unless[r].push((s, e)),
            }
        }
    });
    let mut found: Vec<(usize, usize, u32)> = Vec::new();
    for ri in 0..n_rules {
        if terms[ri].is_empty() {
            continue;
        }
        let rule = &rules.rules[ri];
        let cover = Cover::new(&mut unless[ri]);
        let mut nears: Vec<(usize, usize)> = near[ri].iter().copied().filter(|&(s, e)| !cover.covers(s, e)).collect();
        nears.sort_unstable();
        nears.dedup();
        let t = &mut terms[ri];
        t.sort_unstable();
        t.dedup();
        for &(s, e) in t.iter() {
            if cover.covers(s, e) {
                continue;
            }
            if rules.after_not[ri].iter().any(|a| follows(&stream, e, a)) {
                continue;
            }
            // A name before the term joins the finding, so the whole name is marked.
            let mut from = s;
            if rule.name_before != NameBefore::No {
                match name_before(&stream, s, rule.name_before, &rules.generic[ri]) {
                    Some(b) => from = b,
                    None => continue,
                }
            }
            if !rule.near.is_empty() && !near_ok(&stream, &nears, s, e, rule) {
                continue;
            }
            found.push((from, e, ri as u32));
        }
    }
    resolve(text, &stream, rules, found)
}

/// Whether a match of a term is a real occurrence: whitespace only where the term had a
/// space, and the word boundaries the term asks for.
fn valid(text: &str, st: &Stream, u: &crate::rules::Use, s: usize, e: usize) -> bool {
    for k in 1..e - s {
        if st.gap[s + k] && !u.term.gap_ok[k] {
            return false;
        }
    }
    let before = text[..st.start[s]].chars().next_back();
    let after = text[st.end[e - 1]..].chars().next();
    if u.term.word_start && before.is_some_and(|c| c.is_alphanumeric()) {
        return false;
    }
    if u.term.word_end && after.is_some_and(|c| c.is_alphanumeric()) {
        return false;
    }
    if u.ascii_left && before.is_some_and(|c| c.is_ascii_alphabetic() || is_fullwidth_letter(c)) {
        return false;
    }
    if u.ascii_right && after.is_some_and(|c| c.is_ascii_alphabetic() || is_fullwidth_letter(c)) {
        return false;
    }
    true
}

fn is_fullwidth_letter(c: char) -> bool {
    matches!(c, '\u{FF21}'..='\u{FF3A}' | '\u{FF41}'..='\u{FF5A}')
}

/// The stream continues at `e` with `word`, without whitespace in between or inside.
fn follows(st: &Stream, e: usize, word: &[char]) -> bool {
    if e + word.len() > st.len() {
        return false;
    }
    word.iter().enumerate().all(|(k, &c)| st.chars[e + k] == c && !st.gap[e + k])
}

/// Korean surnames, one and two syllables.
const SURNAMES: &str = "김이박최정강조윤장임한오서신권황안송류유전홍고문양손배백허남심노하곽성차주우구민진나지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부";
const SURNAMES2: [&str; 7] = ["황보", "남궁", "제갈", "선우", "독고", "서문", "사공"];

/// Looks for a name right before stream index `s`; returns where it starts.
fn name_before(st: &Stream, s: usize, mode: NameBefore, generic: &[Vec<char>]) -> Option<usize> {
    if s == 0 {
        return None;
    }
    // The run of Hangul syllables ending at s - 1, stopping at whitespace or anything else.
    let mut b = s;
    while b > 0 && is_hangul_syllable(st.chars[b - 1]) && s - b < 12 {
        b -= 1;
        if st.gap[b] {
            break;
        }
    }
    if b == s {
        return None;
    }
    let word = &st.chars[b..s];
    let attached = !st.gap[s];
    if !attached && mode == NameBefore::Attached {
        return None;
    }
    if !attached && !(2..=5).contains(&word.len()) {
        return None;
    }
    if mode == NameBefore::Person {
        let first = word[0];
        let two: alloc::string::String = word.iter().take(2).collect();
        if !SURNAMES.contains(first) && !SURNAMES2.contains(&two.as_str()) {
            return None;
        }
        if word.len() > 4 {
            return None;
        }
    }
    if segments(word, generic) { None } else { Some(b) }
}

/// Whether `word` is a concatenation of generic words (so not a name).
fn segments(word: &[char], generic: &[Vec<char>]) -> bool {
    if generic.is_empty() {
        return false;
    }
    let n = word.len();
    let mut ok = alloc::vec![false; n + 1];
    ok[0] = true;
    for i in 0..n {
        if !ok[i] {
            continue;
        }
        for g in generic {
            if !g.is_empty() && i + g.len() <= n && word[i..i + g.len()] == g[..] {
                ok[i + g.len()] = true;
            }
        }
    }
    ok[n]
}

/// A `near` match of the rule within reach of the term at `s..e`.
fn near_ok(st: &Stream, nears: &[(usize, usize)], s: usize, e: usize, rule: &Rule) -> bool {
    let sent = st.sentence[s];
    if rule.window == 0 {
        // Anything in the same sentence (after the term, if near_after). Sentence numbers grow
        // along the stream, so the sentence's matches are one run of `nears`.
        let mut lo = nears.partition_point(|&(ns, _)| st.sentence[ns] < sent);
        let hi = nears.partition_point(|&(ns, _)| st.sentence[ns] <= sent);
        if rule.near_after {
            lo = lo.max(nears.partition_point(|&(ns, _)| ns < e));
        }
        return nears[lo..hi.max(lo)].iter().any(|&n| n != (s, e));
    }
    let w = rule.window as usize;
    // After the term: starts within e ..= e + w.
    let from = nears.partition_point(|&(ns, _)| ns < e);
    for &(ns, _) in &nears[from..] {
        if ns > e + w {
            break;
        }
        if st.sentence[ns] == sent {
            return true;
        }
    }
    if rule.near_after {
        return false;
    }
    // Before the term: ends within s - w ..= s. Starts are at most MAX_TERM chars before
    // their end (the rules schema enforces it).
    let lo = s.saturating_sub(w + MAX_TERM);
    let a = nears.partition_point(|&(ns, _)| ns < lo);
    let b = nears.partition_point(|&(ns, _)| ns < s);
    nears[a..b].iter().any(|&(_, ne)| ne <= s && ne + w >= s && st.sentence[ne - 1] == sent)
}

/// Answers "is `s..e` inside one of these ranges" in O(log n).
struct Cover {
    starts: Vec<usize>,
    max_end: Vec<usize>,
}

impl Cover {
    fn new(ranges: &mut [(usize, usize)]) -> Cover {
        ranges.sort_unstable();
        let mut max_end = Vec::with_capacity(ranges.len());
        let mut m = 0;
        for &(_, e) in ranges.iter() {
            m = m.max(e);
            max_end.push(m);
        }
        Cover { starts: ranges.iter().map(|&(s, _)| s).collect(), max_end }
    }
    fn covers(&self, s: usize, e: usize) -> bool {
        let k = self.starts.partition_point(|&x| x <= s);
        k > 0 && self.max_end[k - 1] >= e
    }
}

/// Merges overlapping findings of one category, drops findings an overlapping finding of an
/// overriding rule replaces, and maps stream ranges to byte ranges.
fn resolve<'r>(text: &str, st: &Stream, rules: &'r RuleSet, mut found: Vec<(usize, usize, u32)>) -> Vec<Finding<'r>> {
    let _ = text;
    // Longest first among equal starts.
    found.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    // Overrides: a finding is dropped if an overlapping finding's rule overrides its rule.
    let mut keep = alloc::vec![true; found.len()];
    let mut active: Vec<usize> = Vec::new(); // indices whose range may still overlap
    for i in 0..found.len() {
        let (s, _, _) = found[i];
        active.retain(|&j| found[j].1 > s);
        for &j in &active {
            let (rj, ri) = (found[j].2 as usize, found[i].2 as usize);
            if rules.overrides[rj].contains(&(ri as u32)) {
                keep[i] = false;
            }
            if rules.overrides[ri].contains(&(rj as u32)) {
                keep[j] = false;
            }
        }
        active.push(i);
    }
    // Merge findings of the same category that overlap or touch with no space between them
    // (경시 + 대회 = 경시대회). Findings arrive by start, so a category's last finding has the
    // largest end; one entry per category keeps this linear.
    let mut out: Vec<(usize, usize, u32)> = Vec::new();
    let mut last: Vec<(&str, usize)> = Vec::new(); // (category, index into out)
    for (i, f) in found.into_iter().enumerate() {
        if !keep[i] {
            continue;
        }
        let cat = rules.rules[f.2 as usize].category.as_str();
        match last.iter_mut().find(|(c, _)| *c == cat) {
            Some((_, at)) => {
                let o = &mut out[*at];
                if o.1 > f.0 || (o.1 == f.0 && !st.gap[f.0]) {
                    o.1 = o.1.max(f.1);
                } else {
                    *at = out.len();
                    out.push(f);
                }
            }
            None => {
                last.push((cat, out.len()));
                out.push(f);
            }
        }
    }
    out.sort_unstable_by_key(|&(s, e, r)| (s, e, r));
    out.into_iter()
        .map(|(s, e, r)| {
            let rule = &rules.rules[r as usize];
            Finding {
                span: st.start[s]..st.end[e - 1],
                rule_id: &rule.id,
                category: &rule.category,
                label: &rule.label,
                message: &rule.message,
                source: &rule.source,
            }
        })
        .collect()
}
