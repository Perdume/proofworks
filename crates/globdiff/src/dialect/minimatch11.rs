//! Port of npm `minimatch` 11.0.12, which replaced the regular-expression
//! matcher of 9.x/10.x with `@isaacs/nonrecursive-glob-match` 1.1.0 (an NFA
//! with negation runs, memoized as a DFA) and added a path prefilter
//! (`#canMatch`), shape fast paths and brace-row merging.
//!
//! The port runs the NFA step by step instead of through the DFA memo; the
//! memo only caches the same states. The prefilter and the full matcher are
//! both ported, and [`paths_agree`] exposes whether they give the same
//! answer, since minimatch 11 skips the prefilter when the previous call
//! (to any pattern) used the same path.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::braces;
use super::minimatch::{has_brace_set, level_one_optimize, regex_error, slash_split, thrown};
use crate::js::{self, u, JsStr};
use crate::jsre::{self, Flags, Regex};
use crate::{Options, PatternError};

pub fn matches(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let pattern = js::w(pattern);
    let path = js::w(path);
    match prepare(&pattern, o)? {
        Prepared::Answer(b) => Ok(b),
        Prepared::Empty => Ok(path.is_empty()),
        Prepared::Mm(mut mm) => mm.matches(&path),
    }
}

/// For a check of the port: the prefilter's answer and the full matcher's
/// answer, when the prefilter is decisive. `None` when it is not.
#[doc(hidden)]
pub fn paths_agree(pattern: &str, path: &str, o: &Options) -> Result<Option<(bool, bool)>, PatternError> {
    let pattern = js::w(pattern);
    let path = js::w(path);
    let Prepared::Mm(mut mm) = prepare(&pattern, o)? else { return Ok(None) };
    let can = mm.can_match(&path)?;
    let full = mm.match_full(&path)?;
    Ok(match can {
        Can::Yes => Some((!mm.negate, full)),
        Can::No => Some((mm.negate, full)),
        Can::Maybe => None,
    })
}

// ---------------------------------------------------------------------------
// strings
// ---------------------------------------------------------------------------

/// `codePointAt(i)` and the number of code units it takes.
fn cp_at(s: &[u16], i: usize) -> (u32, usize) {
    let a = s[i];
    if (0xD800..0xDC00).contains(&a) {
        if let Some(&b) = s.get(i + 1) {
            if (0xDC00..0xE000).contains(&b) {
                return (0x10000 + (((a as u32) - 0xD800) << 10) + ((b as u32) - 0xDC00), 2);
            }
        }
    }
    (a as u32, 1)
}

fn cps(s: &[u16]) -> Vec<u32> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let (c, n) = cp_at(s, i);
        out.push(c);
        i += n;
    }
    out
}

fn units(c: u32) -> JsStr {
    if c >= 0x10000 {
        let v = c - 0x10000;
        vec![0xD800 + (v >> 10) as u16, 0xDC00 + (v & 0x3FF) as u16]
    } else {
        vec![c as u16]
    }
}

fn units_of(cs: &[u32]) -> JsStr {
    cs.iter().flat_map(|&c| units(c)).collect()
}

fn starts_at(s: &[u16], t: &[u16], i: usize) -> bool {
    i <= s.len() && s[i..].starts_with(t)
}

fn index_from(s: &[u16], c: u16, from: usize) -> Option<usize> {
    s.get(from..)?.iter().position(|&x| x == c).map(|p| p + from)
}

fn includes(s: &[u16], t: &[u16]) -> bool {
    t.is_empty() || s.windows(t.len()).any(|w| w == t)
}

fn fold(c: u32) -> u32 {
    jsre::canonicalize(c, Flags { ignore_case: true, unicode: true })
}

fn is_line_terminator(c: u16) -> bool {
    matches!(c, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn is_digit(c: u16) -> bool {
    (u('0')..=u('9')).contains(&c)
}

/// `-?\d+`
fn is_int(s: &[u16]) -> bool {
    let s = s.strip_prefix(&[u('-')]).unwrap_or(s);
    !s.is_empty() && s.iter().all(|&c| is_digit(c))
}

/// `Number(s)` for a `-?\d+` string, when it is a safe integer.
fn safe_int(s: &[u16]) -> Option<i64> {
    let v: f64 = js::to_string(s).parse().ok()?;
    if v.abs() <= 9_007_199_254_740_991.0 {
        Some(v as i64)
    } else {
        None
    }
}

/// `/^-?0\d/`
fn is_padded(s: &[u16]) -> bool {
    let s = s.strip_prefix(&[u('-')]).unwrap_or(s);
    s.len() >= 2 && s[0] == u('0') && is_digit(s[1])
}

// ---------------------------------------------------------------------------
// @isaacs/nonrecursive-glob-match: tokens, items, NFA
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Item {
    Lit(Vec<u32>),
    Any,
    Star,
    Class(usize),
    Ext(u16, Vec<Vec<Item>>),
}

enum Tok {
    Item(Item),
    Open(u16),
    Bar,
    Close,
}

const POSIX_CLASSES: [(&str, &str, bool); 14] = [
    ("[:alnum:]", "\\p{L}\\p{Nl}\\p{Nd}", false),
    ("[:alpha:]", "\\p{L}\\p{Nl}", false),
    ("[:ascii:]", "\\x00-\\x7f", false),
    ("[:blank:]", "\\p{Zs}\\t", false),
    ("[:cntrl:]", "\\p{Cc}", false),
    ("[:digit:]", "\\p{Nd}", false),
    ("[:graph:]", "\\p{Z}\\p{C}", true),
    ("[:lower:]", "\\p{Ll}", false),
    ("[:print:]", "\\p{C}", true),
    ("[:punct:]", "\\p{P}\\p{S}", false),
    ("[:space:]", "\\p{Z}\\t\\r\\n\\v\\f", false),
    ("[:upper:]", "\\p{Lu}", false),
    ("[:word:]", "\\p{L}\\p{Nl}\\p{Nd}\\p{Pc}", false),
    ("[:xdigit:]", "A-Fa-f0-9", false),
];

fn brace_escape(s: &[u16]) -> JsStr {
    let mut out = Vec::new();
    for &c in s {
        if c == u('[') || c == u(']') || c == u('\\') || c == u('-') {
            out.push(u('\\'));
        }
        out.push(c);
    }
    out
}

/// parse-class.js: (`None` for `/$./`, consumed).
fn parse_class(glob: &[u16], pos: usize, nocase: bool) -> Result<(Option<Regex>, usize), PatternError> {
    let mut ranges: Vec<JsStr> = Vec::new();
    let mut negs: Vec<JsStr> = Vec::new();
    let mut i = pos + 1;
    let mut saw_start = false;
    let mut escaping = false;
    let mut negate = false;
    let mut end_pos = pos;
    let mut range_start: Option<JsStr> = None;
    'outer: while i < glob.len() {
        let (cp, _) = cp_at(glob, i);
        let c = units(cp);
        if (cp == '!' as u32 || cp == '^' as u32) && i == pos + 1 {
            negate = true;
            i += 1;
            continue;
        }
        if cp == ']' as u32 && saw_start && !escaping {
            end_pos = i + 1;
            break;
        }
        saw_start = true;
        if cp == '\\' as u32 && !escaping {
            escaping = true;
            i += 1;
            continue;
        }
        if cp == '[' as u32 && !escaping {
            for (cls, unip, neg) in POSIX_CLASSES {
                if starts_at(glob, &js::w(cls), i) {
                    if range_start.is_some() {
                        return Ok((None, glob.len() - pos));
                    }
                    i += cls.len();
                    if neg {
                        negs.push(js::w(unip));
                    } else {
                        ranges.push(js::w(unip));
                    }
                    continue 'outer;
                }
            }
        }
        escaping = false;
        let n = c.clone();
        if let Some(rs) = range_start.take() {
            if cp > cp_at(&rs, 0).0 {
                ranges.push(js::cat(&[&brace_escape(&rs), &[u('-')], &brace_escape(&n)]));
            } else if n == rs {
                ranges.push(brace_escape(&n));
            }
            i += c.len();
            continue;
        }
        if starts_at(glob, &js::w("-]"), i + c.len()) {
            ranges.push(brace_escape(&js::cat(&[&n, &[u('-')]])));
            i += c.len() + 1;
            continue;
        }
        if starts_at(glob, &[u('-')], i + c.len()) {
            range_start = Some(n);
            i += c.len() + 1;
            continue;
        }
        ranges.push(brace_escape(&n));
        i += c.len();
    }
    if end_pos < i {
        return Ok((None, 0));
    }
    if ranges.is_empty() && negs.is_empty() {
        return Ok((None, glob.len() - pos));
    }
    let neg_open: &[u16] = &[u('['), u('^')];
    let open: &[u16] = &[u('[')];
    let sranges = js::cat(&[if negate { neg_open } else { open }, &ranges.concat(), &[u(']')]]);
    let snegs = js::cat(&[if negate { open } else { neg_open }, &negs.concat(), &[u(']')]]);
    let body = if !ranges.is_empty() && !negs.is_empty() {
        js::cat(&[&[u('(')], &sranges, &[u('|')], &snegs, &[u(')')]])
    } else if !ranges.is_empty() {
        sranges
    } else {
        snegs
    };
    let src = js::cat(&[&[u('^')], &body]);
    let re = Regex::from_utf16(&src, Flags { ignore_case: nocase, unicode: true }).map_err(regex_error)?;
    Ok((Some(re), end_pos - pos))
}

/// numeric-range.js, with digits as lits and `^[a-b]$` classes.
struct Ranges<'a> {
    classes: &'a mut Vec<Option<Regex>>,
}

impl Ranges<'_> {
    fn digit(&mut self, a: i64, b: i64) -> Result<Item, PatternError> {
        if a == b {
            return Ok(Item::Lit(cps(&js::w(&alloc::format!("{a}")))));
        }
        let src = js::w(&alloc::format!("^[{a}-{b}]$"));
        let re = Regex::from_utf16(&src, Flags::default()).map_err(regex_error)?;
        self.classes.push(Some(re));
        Ok(Item::Class(self.classes.len() - 1))
    }

    fn prefix(&mut self, d: i64, alts: Vec<Vec<Item>>) -> Result<Vec<Vec<Item>>, PatternError> {
        let mut out = Vec::new();
        for s in alts {
            let mut v = vec![self.digit(d, d)?];
            v.extend(s);
            out.push(v);
        }
        Ok(out)
    }

    fn fixed(&mut self, a: &[u8], b: &[u8]) -> Result<Vec<Vec<Item>>, PatternError> {
        if a.is_empty() {
            return Ok(vec![Vec::new()]);
        }
        // `+b[0]` is NaN past the end of b; the strings here have one length.
        let mut lo = (a[0] - b'0') as i64;
        let mut hi = b.first().map_or(-1, |&c| (c - b'0') as i64);
        let ra = &a[1..];
        let rb = b.get(1..).unwrap_or(&[]);
        if lo == hi {
            let sub = self.fixed(ra, rb)?;
            return self.prefix(lo, sub);
        }
        let zeros = vec![b'0'; ra.len()];
        let nines = vec![b'9'; ra.len()];
        let mut out = Vec::new();
        if ra != &zeros[..] {
            let sub = self.fixed(ra, &nines)?;
            out.extend(self.prefix(lo, sub)?);
            lo += 1;
        }
        let last = if rb == &nines[..] {
            Vec::new()
        } else {
            let sub = self.fixed(&zeros, rb)?;
            let r = self.prefix(hi, sub)?;
            hi -= 1;
            r
        };
        if lo <= hi {
            let mut v = vec![self.digit(lo, hi)?];
            for _ in ra {
                v.push(self.digit(0, 9)?);
            }
            out.push(v);
        }
        out.extend(last);
        Ok(out)
    }

    fn nonneg(&mut self, a: i64, b: i64, width: usize) -> Result<Vec<Vec<Item>>, PatternError> {
        let pad = |n: i64| {
            let s = alloc::format!("{n}");
            let mut v = vec![b'0'; width.saturating_sub(s.len())];
            v.extend(s.bytes());
            v
        };
        if width > 0 {
            return self.fixed(&pad(a), &pad(b));
        }
        let mut out = Vec::new();
        let la = alloc::format!("{a}").len();
        let lb = alloc::format!("{b}").len();
        for len in la..=lb {
            let lo = a.max(if len == 1 { 0 } else { 10i64.pow(len as u32 - 1) });
            let hi = b.min(10i64.pow(len as u32) - 1);
            let (ls, hs) = (alloc::format!("{lo}"), alloc::format!("{hi}"));
            out.extend(self.fixed(ls.as_bytes(), hs.as_bytes())?);
        }
        Ok(out)
    }

    fn numeric_range(&mut self, lo_s: &[u16], hi_s: &[u16]) -> Result<Option<Vec<Vec<Item>>>, PatternError> {
        let (Some(mut lo), Some(mut hi)) = (safe_int(lo_s), safe_int(hi_s)) else { return Ok(None) };
        if lo > hi {
            core::mem::swap(&mut lo, &mut hi);
        }
        let padded = is_padded(lo_s) || is_padded(hi_s);
        let width = if padded { lo_s.len().max(hi_s.len()) } else { 0 };
        let mut out = Vec::new();
        if lo < 0 {
            let neg = self.nonneg((-hi).max(1), -lo, width.saturating_sub(1))?;
            for s in neg {
                let mut v = vec![Item::Lit(vec!['-' as u32])];
                v.extend(s);
                out.push(v);
            }
        }
        if hi >= 0 {
            out.extend(self.nonneg(lo.max(0), hi, width)?);
        }
        Ok(Some(out))
    }
}

fn is_ext_type(c: u32) -> bool {
    "!?+*@".chars().any(|x| x as u32 == c)
}

fn tokenize(
    p: &[u16],
    nocase: bool,
    noext: bool,
    mark: Option<u16>,
    classes: &mut Vec<Option<Regex>>,
) -> Result<Vec<Tok>, PatternError> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let (c, clen) = cp_at(p, i);
        if let Some(mk) = mark {
            let m = if c == '\\' as u32 && p.get(i + 1) == Some(&mk) { 1 } else { 0 };
            if m == 1 || c == mk as u32 {
                let start = i + m + 1;
                if let Some(end) = index_from(p, mk, start) {
                    let body = &p[start..end];
                    let dd = body.windows(2).position(|w| w == [u('.'), u('.')]);
                    if let Some(k) = dd {
                        let (lo, hi) = (&body[..k], &body[k + 2..]);
                        if is_int(lo) && is_int(hi) {
                            if let Some(alts) = (Ranges { classes: &mut *classes }).numeric_range(lo, hi)? {
                                toks.push(Tok::Item(Item::Ext(u('@'), alts)));
                                i = end + 1;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        if c == '\\' as u32 {
            if i + 1 < p.len() {
                let (e, elen) = cp_at(p, i + 1);
                toks.push(Tok::Item(Item::Lit(vec![e])));
                i += 1 + elen;
            } else {
                toks.push(Tok::Item(Item::Lit(vec![c])));
                i += 2;
            }
            continue;
        }
        if c == '[' as u32 {
            let (re, consumed) = parse_class(p, i, nocase)?;
            if consumed > 0 {
                classes.push(re);
                toks.push(Tok::Item(Item::Class(classes.len() - 1)));
                i += consumed;
                continue;
            }
        }
        if !noext && is_ext_type(c) && p.get(i + 1) == Some(&u('(')) {
            toks.push(Tok::Open(c as u16));
            i += 2;
            continue;
        }
        toks.push(if !noext && c == '|' as u32 {
            Tok::Bar
        } else if !noext && c == ')' as u32 {
            Tok::Close
        } else if c == '*' as u32 {
            Tok::Item(Item::Star)
        } else if c == '?' as u32 {
            Tok::Item(Item::Any)
        } else {
            Tok::Item(Item::Lit(vec![c]))
        });
        i += clen;
    }
    Ok(toks)
}

fn pair(toks: &[Tok]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; toks.len()];
    let mut stack = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match t {
            Tok::Open(_) => stack.push(i),
            Tok::Close => {
                if let Some(o) = stack.pop() {
                    pairs[o] = Some(i);
                }
            }
            _ => {}
        }
    }
    pairs
}

fn build(toks: &[Tok], pairs: &[Option<usize>], start: usize, end: usize, top: bool) -> Vec<Vec<Item>> {
    let mut alts: Vec<Vec<Item>> = vec![Vec::new()];
    let mut i = start;
    while i < end {
        let seq = alts.last_mut().unwrap();
        match &toks[i] {
            Tok::Open(t) if pairs[i].is_some() => {
                let close = pairs[i].unwrap_or(i);
                let sub = build(toks, pairs, i + 1, close, false);
                seq.push(Item::Ext(*t, sub));
                i = close;
            }
            Tok::Bar if !top => alts.push(Vec::new()),
            Tok::Open(t) => {
                seq.push(Item::Lit(vec![*t as u32]));
                seq.push(Item::Lit(vec!['(' as u32]));
            }
            Tok::Bar => seq.push(Item::Lit(vec!['|' as u32])),
            Tok::Close => seq.push(Item::Lit(vec![')' as u32])),
            Tok::Item(it) => seq.push(it.clone()),
        }
        i += 1;
    }
    alts
}

#[derive(Clone, Debug)]
enum N {
    Match,
    Lit(Vec<u32>, usize),
    Any(usize),
    Star(usize),
    Class(usize, usize),
    Split(Vec<usize>),
    Neg(usize, usize),
}

const MATCH: usize = 0;

fn compile_item(nodes: &mut Vec<N>, it: &Item, next: usize) -> usize {
    let push = |nodes: &mut Vec<N>, n: N| {
        nodes.push(n);
        nodes.len() - 1
    };
    match it {
        Item::Lit(ch) => push(nodes, N::Lit(ch.clone(), next)),
        Item::Any => push(nodes, N::Any(next)),
        Item::Star => push(nodes, N::Star(next)),
        Item::Class(c) => push(nodes, N::Class(*c, next)),
        Item::Ext(ty, alts) => {
            let seqs = |nodes: &mut Vec<N>, next: usize| -> Vec<usize> {
                alts.iter().map(|a| compile_seq(nodes, a, next)).collect()
            };
            match *ty as u8 {
                b'@' => {
                    let out = seqs(nodes, next);
                    push(nodes, N::Split(out))
                }
                b'?' => {
                    let mut out = vec![next];
                    out.extend(seqs(nodes, next));
                    push(nodes, N::Split(out))
                }
                b'!' => {
                    let out = seqs(nodes, MATCH);
                    let sub = push(nodes, N::Split(out));
                    push(nodes, N::Neg(sub, next))
                }
                _ => {
                    let after = push(nodes, N::Split(Vec::new()));
                    let out = seqs(nodes, after);
                    let entry = push(nodes, N::Split(out));
                    nodes[after] = N::Split(vec![next, entry]);
                    if *ty == u('*') {
                        after
                    } else {
                        entry
                    }
                }
            }
        }
    }
}

fn compile_seq(nodes: &mut Vec<N>, items: &[Item], next: usize) -> usize {
    let mut n = next;
    for it in items.iter().rev() {
        n = compile_item(nodes, it, n);
    }
    n
}

/// (min, max) code points; `None` is unbounded.
fn lengths(items: &[Item]) -> (usize, Option<usize>) {
    let mut min = 0usize;
    let mut max = Some(0usize);
    for it in items {
        let (lo, hi) = item_lengths(it);
        min += lo;
        max = match (max, hi) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
    }
    (min, max)
}

fn item_lengths(it: &Item) -> (usize, Option<usize>) {
    match it {
        Item::Star => (0, None),
        Item::Ext(ty, alts) => {
            if *ty == u('!') {
                return (0, None);
            }
            let ls: Vec<_> = alts.iter().map(|a| lengths(a)).collect();
            let min = ls.iter().map(|l| l.0).min().unwrap_or(0);
            let max = ls.iter().try_fold(0usize, |m, l| l.1.map(|x| m.max(x)));
            let lp = if max == Some(0) { Some(0) } else { None };
            match *ty as u8 {
                b'@' => (min, max),
                b'?' => (0, max),
                b'*' => (0, lp),
                _ => (min, lp),
            }
        }
        _ => (1, Some(1)),
    }
}

#[derive(Clone, Copy)]
struct Cfg {
    dots: bool,
    dot_start: bool,
}

#[derive(Clone, Default)]
struct St {
    threads: Vec<usize>,
    matched: bool,
    runs: Vec<(usize, St)>,
    seen: BTreeSet<usize>,
    has: BTreeSet<usize>,
}

impl St {
    fn dead(&self) -> bool {
        self.threads.is_empty() && !self.matched && self.runs.is_empty()
    }

    fn done(mut self) -> St {
        self.threads.sort_unstable();
        self
    }
}

fn same_state(a: &St, b: &St) -> bool {
    a.matched == b.matched
        && a.threads == b.threads
        && a.runs.len() == b.runs.len()
        && a.runs.iter().all(|r| b.runs.iter().any(|o| o.0 == r.0 && same_state(&o.1, &r.1)))
}

struct Matcher {
    nodes: Vec<N>,
    classes: Vec<Option<Regex>>,
    start: usize,
    nocase: bool,
    dot: bool,
    literal: Option<JsStr>,
    literal_fold: bool,
    linear: Option<Vec<usize>>,
    wild: bool,
    min: usize,
    max: Option<usize>,
    prefix: Vec<Vec<u32>>,
    suffix: Vec<Vec<u32>>,
    prefix_str: Option<JsStr>,
    suffix_str: Option<JsStr>,
    affix: bool,
}

impl Matcher {
    fn new(pattern: &[u16], nocase: bool, dot: bool, mark: Option<u16>) -> Result<Matcher, PatternError> {
        if pattern.contains(&u('/')) {
            return Err(thrown("can only match a single path portion"));
        }
        let literal_pat = pattern.len() == 3
            && [u('?'), u('*'), u('+'), u('@')].contains(&pattern[0])
            && pattern[1] == u('(')
            && pattern[2] == u(')');
        let mut classes = Vec::new();
        let toks = tokenize(pattern, nocase, literal_pat, mark, &mut classes)?;
        let pairs = pair(&toks);
        let items = build(&toks, &pairs, 0, toks.len(), true).swap_remove(0);
        let mut nodes = vec![N::Match];
        let start = compile_seq(&mut nodes, &items, MATCH);
        let mut m = Matcher {
            nodes,
            classes,
            start,
            nocase,
            dot,
            literal: None,
            literal_fold: false,
            linear: None,
            wild: false,
            min: 0,
            max: None,
            prefix: Vec::new(),
            suffix: Vec::new(),
            prefix_str: None,
            suffix_str: None,
            affix: false,
        };
        if items.iter().all(|it| matches!(it, Item::Lit(_))) {
            let all: Vec<u32> = items.iter().flat_map(|it| if let Item::Lit(c) = it { c.clone() } else { Vec::new() }).collect();
            m.literal = Some(units_of(&all));
            m.literal_fold = nocase;
            return Ok(m);
        }
        for it in &items {
            let Item::Lit(c) = it else { break };
            m.prefix.push(c.clone());
        }
        for it in items.iter().rev() {
            let Item::Lit(c) = it else { break };
            m.suffix.insert(0, c.clone());
        }
        m.affix = !m.prefix.is_empty() || !m.suffix.is_empty();
        if !nocase {
            m.prefix_str = Some(units_of(&m.prefix.concat()));
            m.suffix_str = Some(units_of(&m.suffix.concat()));
        }
        let mut lin = Vec::new();
        let mut n = start;
        let mut linear = true;
        loop {
            match &m.nodes[n] {
                N::Match => break,
                N::Split(_) | N::Neg(..) => {
                    linear = false;
                    break;
                }
                N::Lit(_, x) | N::Any(x) | N::Star(x) | N::Class(_, x) => {
                    lin.push(n);
                    n = *x;
                }
            }
        }
        if linear {
            let a = m.prefix.len().min(lin.len());
            let b = lin.len().saturating_sub(m.suffix.len()).max(a);
            let sliced = lin[a..b].to_vec();
            m.wild = sliced.iter().all(|&k| matches!(m.nodes[k], N::Star(_) | N::Any(_)));
            m.linear = Some(sliced);
        }
        let (min, max) = lengths(&items);
        m.min = min;
        m.max = max;
        Ok(m)
    }

    fn lit_match(&self, ch: &[u32], c: u32) -> bool {
        if ch.len() == 1 && ch[0] == c {
            return true;
        }
        self.nocase && ch.len() == 1 && fold(ch[0]) == fold(c)
    }

    fn class_test(&self, k: usize, c: u32) -> Result<bool, PatternError> {
        match &self.classes[k] {
            None => Ok(false),
            Some(re) => re.test_utf16(&units(c)).map_err(regex_error),
        }
    }

    fn has_affix(&self, lits: &[Vec<u32>], chars: &[u32], start: usize) -> bool {
        lits.iter().enumerate().all(|(j, l)| chars.get(start + j).is_some_and(|&c| self.lit_match(l, c)))
    }

    fn test_linear(&self, nodes: &[usize], chars: &[u32], start: usize, end: usize) -> Result<bool, PatternError> {
        let (mut ni, mut ci) = (0usize, start);
        let mut star_ni: Option<usize> = None;
        let mut star_ci = 0usize;
        while ci < end {
            let n = nodes.get(ni).map(|&k| &self.nodes[k]);
            if let Some(N::Star(_)) = n {
                star_ni = Some(ni);
                ni += 1;
                star_ci = ci;
                continue;
            }
            let c = chars[ci];
            let ok = match n {
                Some(N::Any(_)) => true,
                Some(N::Lit(ch, _)) => self.lit_match(ch, c),
                Some(N::Class(k, _)) => self.class_test(*k, c)?,
                _ => false,
            };
            if ok {
                ni += 1;
                ci += 1;
                continue;
            }
            let Some(sn) = star_ni else { return Ok(false) };
            ni = sn + 1;
            star_ci += 1;
            ci = star_ci;
        }
        while nodes.get(ni).is_some_and(|&k| matches!(self.nodes[k], N::Star(_))) {
            ni += 1;
        }
        Ok(ni == nodes.len())
    }

    fn restricted(cfg: Cfg, i: usize, top: bool) -> bool {
        top && (cfg.dots || (cfg.dot_start && i == 0))
    }

    fn add(&self, st: &mut St, node: usize, i: usize, top: bool, cfg: Cfg) {
        match &self.nodes[node] {
            N::Split(out) => {
                if !st.seen.insert(node) {
                    return;
                }
                for &o in out {
                    self.add(st, o, i, top, cfg);
                }
            }
            N::Neg(sub, _) => {
                if !st.seen.insert(node) {
                    return;
                }
                let mut s2 = St::default();
                self.add(&mut s2, *sub, i, false, cfg);
                self.add_run(st, (node, s2.done()), i, top, cfg);
            }
            N::Star(next) => {
                if Self::restricted(cfg, i, top) {
                    return;
                }
                if st.has.insert(node) {
                    st.threads.push(node);
                    self.add(st, *next, i, top, cfg);
                }
            }
            N::Match => st.matched = true,
            _ => {
                if st.has.insert(node) {
                    st.threads.push(node);
                }
            }
        }
    }

    fn add_run(&self, st: &mut St, run: (usize, St), i: usize, top: bool, cfg: Cfg) {
        if st.runs.iter().any(|r| r.0 == run.0 && same_state(&r.1, &run.1)) {
            return;
        }
        let matched = run.1.matched;
        let N::Neg(_, next) = self.nodes[run.0] else { return };
        st.runs.push(run);
        if !matched {
            self.add(st, next, i, top, cfg);
        }
    }

    fn step(&self, st: &St, c: u32, i: usize, top: bool, cfg: Cfg) -> Result<St, PatternError> {
        let mut next = St::default();
        let r = Self::restricted(cfg, i, top);
        for &th in &st.threads {
            match &self.nodes[th] {
                N::Lit(ch, n) => {
                    if self.lit_match(ch, c) {
                        self.add(&mut next, *n, i + 1, top, cfg);
                    }
                }
                N::Any(n) => {
                    if !r {
                        self.add(&mut next, *n, i + 1, top, cfg);
                    }
                }
                N::Class(k, n) => {
                    if !r && self.class_test(*k, c)? {
                        self.add(&mut next, *n, i + 1, top, cfg);
                    }
                }
                N::Star(_) => {
                    if !r {
                        self.add(&mut next, th, i + 1, top, cfg);
                    }
                }
                _ => {}
            }
        }
        if !r {
            for run in &st.runs {
                if run.1.dead() {
                    self.add_run(&mut next, (run.0, run.1.clone()), i + 1, top, cfg);
                    continue;
                }
                let sub = self.step(&run.1, c, i, false, cfg)?;
                self.add_run(&mut next, (run.0, sub), i + 1, top, cfg);
            }
        }
        Ok(next.done())
    }

    fn simulate(&self, chars: &[u32], cfg: Cfg, stop_dead: bool) -> Result<bool, PatternError> {
        let mut st = St::default();
        self.add(&mut st, self.start, 0, true, cfg);
        let mut st = st.done();
        for (i, &c) in chars.iter().enumerate() {
            if stop_dead && st.dead() {
                return Ok(false);
            }
            st = self.step(&st, c, i, true, cfg)?;
        }
        Ok(st.matched)
    }

    /// `testUnchecked(s)`.
    fn test(&self, s: &[u16]) -> Result<bool, PatternError> {
        if let Some(lit) = &self.literal {
            if self.literal_fold {
                let (a, b) = (cps(s), cps(lit));
                return Ok(a.len() == b.len() && a.iter().zip(&b).all(|(&x, &y)| fold(x) == fold(y)));
            }
            return Ok(s == &lit[..]);
        }
        let chars = cps(s);
        if chars.len() < self.min || self.max.is_some_and(|m| chars.len() > m) {
            return Ok(false);
        }
        let prefix = self.prefix.len();
        if self.affix {
            if let (Some(p), Some(q)) = (&self.prefix_str, &self.suffix_str) {
                if !s.starts_with(p) || !s.ends_with(q) {
                    return Ok(false);
                }
            } else {
                let end = chars.len() - self.suffix.len();
                if !self.has_affix(&self.prefix, &chars, 0) || !self.has_affix(&self.suffix, &chars, end) {
                    return Ok(false);
                }
            }
        }
        let dot_start = !self.dot && s.first() == Some(&u('.'));
        let dots = js::eq(s, ".") || js::eq(s, "..");
        if let Some(lin) = &self.linear {
            if dots {
                return Ok(false);
            }
            if dot_start && prefix == 0 {
                return Ok(false);
            }
            if self.wild {
                return Ok(true);
            }
            let end = chars.len() - self.suffix.len();
            return self.test_linear(lin, &chars, prefix, end);
        }
        if dots {
            return self.simulate(&chars, Cfg { dots: true, dot_start: false }, false);
        }
        self.simulate(&chars, Cfg { dots: false, dot_start }, true)
    }
}

// ---------------------------------------------------------------------------
// minimatch 11 index.js
// ---------------------------------------------------------------------------

/// `classEnd(pattern, start)`
fn class_end(p: &[u16], start: usize) -> Option<usize> {
    let mut i = start + 1;
    if p.get(i) == Some(&u('!')) || p.get(i) == Some(&u('^')) {
        i += 1;
    }
    let mut saw_start = false;
    while i < p.len() {
        let c = p[i];
        if c == u(']') && saw_start {
            return Some(i);
        }
        saw_start = true;
        if c == u('\\') {
            i += 1;
        }
        i += 1;
    }
    None
}

/// `literal(pattern, noext = false)`
fn literal(p: &[u16]) -> Option<JsStr> {
    if js::eq(p, "+()") || js::eq(p, "@()") {
        return Some(p.to_vec());
    }
    let mut lit = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        if c == u('\\') {
            i += 1;
            lit.push(*p.get(i).unwrap_or(&c));
        } else if c == u('*') || c == u('?') {
            return None;
        } else if c == u('[') {
            let Some(close) = class_end(p, i) else {
                lit.push(c);
                i += 1;
                continue;
            };
            let mut body = &p[i + 1..close];
            if body.first() == Some(&u('\\')) {
                body = &body[1..];
            }
            let next = p.get(i + 1).copied();
            if cps(body).len() != 1 || next.is_none_or(|n| n == u('!') || n == u('^')) {
                return None;
            }
            lit.extend_from_slice(body);
            i = close;
        } else if [u('+'), u('@'), u('!')].contains(&c)
            && p.get(i + 1) == Some(&u('('))
            && index_from(p, u(')'), i + 2).is_some()
        {
            return None;
        } else {
            lit.push(c);
        }
        i += 1;
    }
    Some(lit)
}

const MAX_EXTGLOBS: usize = 256;

fn extglob_count(p: &[u16]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i + 1 < p.len() {
        let c = p[i];
        if c == u('\\') {
            i += 1;
        } else if is_ext_type(c as u32) && p[i + 1] == u('(') {
            n += 1;
            i += 1;
        }
        i += 1;
    }
    n
}

fn ext_safe(p: &[u16]) -> bool {
    let empty_ext = p.len() == 3 && [u('?'), u('*'), u('+'), u('@')].contains(&p[0]) && p[1] == u('(') && p[2] == u(')');
    if empty_ext || includes(p, &js::w("[:")) {
        return false;
    }
    let mut depth = 0i64;
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        if c == u('\\') {
            i += 1;
            if i == p.len() {
                return false;
            }
        } else if c == u('[') {
            if let Some(close) = class_end(p, i) {
                i = close;
            }
        } else if is_ext_type(c as u32) && p.get(i + 1) == Some(&u('(')) {
            depth += 1;
            i += 1;
        } else if c == u(')') {
            let was = depth;
            depth -= 1;
            if was == 0 {
                return false;
            }
        } else if c == u('|') && depth == 0 {
            return false;
        }
        i += 1;
    }
    depth == 0
}

fn in_repeat_or_neg_ext(portion: &[u16], mark: u16) -> bool {
    let mut stack: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < portion.len() {
        let c = portion[i];
        if c == u('\\') {
            i += 1;
        } else if c == mark {
            if stack.iter().any(|&t| t != u('@') && t != u('?')) {
                return true;
            }
        } else if portion.get(i + 1) == Some(&u('(')) && is_ext_type(c as u32) {
            stack.push(c);
            i += 1;
        } else if c == u(')') {
            stack.pop();
        }
        i += 1;
    }
    false
}

/// `braceExpand(pattern)` of minimatch 11: double `\\` pairs, then
/// brace-expansion 5.
fn brace_expand(p: &[u16]) -> Vec<JsStr> {
    if !has_brace_set(p) {
        return vec![p.to_vec()];
    }
    let mut q = Vec::with_capacity(p.len());
    let mut i = 0;
    while i < p.len() {
        if p[i] == u('\\') && p.get(i + 1) == Some(&u('\\')) {
            q.extend_from_slice(&[u('\\'); 4]);
            i += 2;
        } else {
            q.push(p[i]);
            i += 1;
        }
    }
    braces::expand_top(braces::Version::V5, &q)
}

const RANGE_MIN: i64 = 100;

/// `#expandBraces()`: (globs, range mark).
fn expand_braces(p: &[u16]) -> (Vec<JsStr>, Option<u16>) {
    let mut code = 0xE000u16;
    while p.contains(&code) {
        if code == 0xF8FF {
            return (brace_expand(p), None);
        }
        code += 1;
    }
    let mark = code;
    let mut found = false;
    // p.replace(/(?<![\\$])\{(-?\d+)\.\.(-?\d+)\}/g, ...)
    let mut marked = Vec::with_capacity(p.len());
    let mut i = 0;
    while i < p.len() {
        if p[i] == u('{') && (i == 0 || (p[i - 1] != u('\\') && p[i - 1] != u('$'))) {
            if let Some((lo, hi, end)) = range_at(p, i + 1) {
                let (a, b) = (safe_int(lo), safe_int(hi));
                if let (Some(a), Some(b)) = (a, b) {
                    if (a - b).abs() + 1 >= RANGE_MIN {
                        found = true;
                        marked.push(mark);
                        marked.extend_from_slice(lo);
                        marked.extend_from_slice(&[u('.'), u('.')]);
                        marked.extend_from_slice(hi);
                        marked.push(mark);
                        i = end;
                        continue;
                    }
                }
                marked.extend_from_slice(&p[i..end]);
                i = end;
                continue;
            }
        }
        marked.push(p[i]);
        i += 1;
    }
    if !found {
        return (brace_expand(p), None);
    }
    let set = brace_expand(&marked);
    for g in &set {
        for portion in g.split(|&c| c == u('/')) {
            let c = portion.iter().position(|&x| x == u('['));
            let last_mark = portion.iter().rposition(|&x| x == mark);
            if let (Some(c), Some(lm)) = (c, last_mark) {
                if c < lm {
                    return (brace_expand(p), None);
                }
            }
            if in_repeat_or_neg_ext(portion, mark) {
                return (brace_expand(p), None);
            }
        }
    }
    (set, Some(mark))
}

/// `(-?\d+)\.\.(-?\d+)\}` at `i`: (lo, hi, index after `}`).
fn range_at(p: &[u16], i: usize) -> Option<(&[u16], &[u16], usize)> {
    let num = |mut k: usize| -> Option<usize> {
        if p.get(k) == Some(&u('-')) {
            k += 1;
        }
        let s = k;
        while p.get(k).is_some_and(|&c| is_digit(c)) {
            k += 1;
        }
        (k > s).then_some(k)
    };
    let a_end = num(i)?;
    if p.get(a_end) != Some(&u('.')) || p.get(a_end + 1) != Some(&u('.')) {
        return None;
    }
    let b_end = num(a_end + 2)?;
    if p.get(b_end) != Some(&u('}')) {
        return None;
    }
    Some((&p[i..a_end], &p[a_end + 2..b_end], b_end + 1))
}

#[derive(Clone, Debug, PartialEq)]
enum Cell {
    S(JsStr),
    M(usize),
    Gs,
    Pending,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Tail,
    Base,
    Mid,
    Head,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Can {
    Yes,
    No,
    Maybe,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    True,
    False,
    Null,
}

enum Prepared {
    Answer(bool),
    Empty,
    Mm(Mm11),
}

struct Mm11 {
    set: Vec<Vec<Cell>>,
    glob_parts: Vec<Vec<JsStr>>,
    negate: bool,
    dot: bool,
    nocase: bool,
    match_base: bool,
    matchers: Vec<Matcher>,
    cache: BTreeMap<JsStr, usize>,
    range_mark: Option<u16>,
    pending: bool,
    shapes: Vec<Option<Shape>>,
    literals: Vec<Vec<JsStr>>,
    literal_check: bool,
}

const MAX_PATTERN_LENGTH: usize = 1024 * 64;
const MAX_GLOBSTAR_RECURSION: usize = 200;

fn prepare(pattern: &[u16], o: &Options) -> Result<Prepared, PatternError> {
    if pattern.len() > MAX_PATTERN_LENGTH {
        return Err(thrown("pattern is too long"));
    }
    if pattern.first() == Some(&u('#')) {
        return Ok(Prepared::Answer(false));
    }
    if pattern.is_empty() {
        return Ok(Prepared::Empty);
    }
    let neg_count = pattern.iter().take_while(|&&c| c == u('!')).count();
    let negate = neg_count % 2 == 1;
    let pattern = &pattern[neg_count..];
    let (expanded, range_mark) = expand_braces(pattern);
    let mut glob_set: Vec<JsStr> = Vec::new();
    for g in expanded {
        if !glob_set.contains(&g) {
            glob_set.push(g);
        }
    }
    let glob_parts: Vec<Vec<JsStr>> = glob_set.iter().map(|g| level_one_optimize(slash_split(g))).collect();
    let mut mm = Mm11 {
        set: Vec::new(),
        glob_parts,
        negate,
        dot: o.dot,
        nocase: o.nocase,
        match_base: o.match_base,
        matchers: Vec::new(),
        cache: BTreeMap::new(),
        range_mark,
        pending: true,
        shapes: Vec::new(),
        literals: Vec::new(),
        literal_check: false,
    };
    let mut set = Vec::new();
    for parts in mm.glob_parts.clone() {
        let mut row = Vec::new();
        for p in &parts {
            row.push(mm.parse(p)?);
        }
        set.push(row);
    }
    mm.set = set;
    mm.merge_rows()?;
    mm.pending = false;
    for i in 0..mm.set.len() {
        for k in 0..mm.set[i].len() {
            if mm.set[i][k] == Cell::Pending {
                let g = mm.glob_parts[i][k].clone();
                mm.set[i][k] = mm.parse(&g)?;
            }
        }
    }
    mm.finish();
    Ok(Prepared::Mm(mm))
}

fn walkable(p: &[u16], dot: bool) -> bool {
    !(js::eq(p, ".") || js::eq(p, "..")) && (dot || p.first() != Some(&u('.')))
}

fn dotty(f: &[u16], dot: bool) -> bool {
    js::eq(f, ".") || js::eq(f, "..") || (!dot && f.first() == Some(&u('.')))
}

/// `dotPortion(f, start, end, dot, '/')`
fn dot_portion(f: &[u16], start: usize, end: usize, dot: bool) -> bool {
    let mut k = start;
    while k < end {
        if f[k] == u('.') {
            if !dot {
                return true;
            }
            let n = if f.get(k + 1) == Some(&u('.')) { k + 2 } else { k + 1 };
            if n >= end || f.get(n) == Some(&u('/')) {
                return true;
            }
        }
        let Some(s) = index_from(f, u('/'), k) else { return false };
        k = s + 1;
        while k < end && f[k] == u('/') {
            k += 1;
        }
    }
    false
}

/// `f.lastIndexOf('/', from)`
fn last_sep(f: &[u16], from: isize) -> isize {
    if f.is_empty() {
        return -1;
    }
    let start = from.clamp(0, f.len() as isize - 1) as usize;
    (0..=start).rev().find(|&i| f[i] == u('/')).map_or(-1, |i| i as isize)
}

impl Mm11 {
    fn parse(&mut self, pattern: &[u16]) -> Result<Cell, PatternError> {
        if js::eq(pattern, "**") {
            return Ok(Cell::Gs);
        }
        if pattern.is_empty() {
            return Ok(Cell::S(Vec::new()));
        }
        let lit = match self.range_mark {
            Some(m) if pattern.contains(&m) => None,
            _ => literal(pattern),
        };
        if let Some(l) = lit {
            if !(self.nocase && js::to_upper(pattern) != js::to_lower(pattern)) {
                return Ok(Cell::S(l));
            }
        }
        if self.pending {
            return Ok(Cell::Pending);
        }
        if let Some(&k) = self.cache.get(pattern) {
            return Ok(Cell::M(k));
        }
        if extglob_count(pattern) > MAX_EXTGLOBS {
            return Err(thrown("pattern has too many extglobs"));
        }
        let m = Matcher::new(pattern, self.nocase, self.dot, self.range_mark)?;
        self.matchers.push(m);
        let k = self.matchers.len() - 1;
        self.cache.insert(pattern.to_vec(), k);
        Ok(Cell::M(k))
    }

    fn merge_keys(&self) -> Vec<(Vec<usize>, Vec<usize>)> {
        let mut part_ids: BTreeMap<JsStr, usize> = BTreeMap::new();
        let ids: Vec<Vec<usize>> = self
            .glob_parts
            .iter()
            .map(|parts| {
                parts
                    .iter()
                    .map(|s| {
                        let n = part_ids.len();
                        *part_ids.entry(s.clone()).or_insert(n)
                    })
                    .collect()
            })
            .collect();
        let pn = part_ids.len();
        let len = ids.iter().map(|r| r.len()).max().unwrap_or(0);
        let mut keys: Vec<(Vec<usize>, Vec<usize>)> = ids.iter().map(|r| (vec![0], vec![0; r.len() + 1])).collect();
        for k in 0..len {
            let mut m: BTreeMap<usize, usize> = BTreeMap::new();
            for (i, r) in ids.iter().enumerate() {
                if k >= r.len() {
                    continue;
                }
                let key = keys[i].0[k] * pn + r[k];
                let n = m.len() + 1;
                let id = *m.entry(key).or_insert(n);
                keys[i].0.push(id);
            }
        }
        for k in (0..len).rev() {
            let mut m: BTreeMap<usize, usize> = BTreeMap::new();
            for (i, r) in ids.iter().enumerate() {
                if k >= r.len() {
                    continue;
                }
                let key = keys[i].1[k + 1] * pn + r[k];
                let n = m.len() + 1;
                let id = *m.entry(key).or_insert(n);
                keys[i].1[k] = id;
            }
        }
        keys
    }

    fn merge_rows(&mut self) -> Result<(), PatternError> {
        let mut merged = true;
        while merged {
            merged = false;
            if self.set.len() < 2 {
                return Ok(());
            }
            let mut keys = self.merge_keys();
            let len = self.set.iter().map(|r| r.len()).max().unwrap_or(0);
            for k in 0..len {
                // insertion-ordered groups
                let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
                let rr = self.set.len() + 1;
                for (i, row) in self.set.iter().enumerate() {
                    if !matches!(row.get(k), Some(Cell::M(_)) | Some(Cell::Pending)) || !ext_safe(&self.glob_parts[i][k]) {
                        continue;
                    }
                    let (pre, suf) = &keys[i];
                    let key = pre[k] * rr + suf[k + 1];
                    match groups.iter_mut().find(|g| g.0 == key) {
                        Some(g) => g.1.push(i),
                        None => groups.push((key, vec![i])),
                    }
                }
                let mut drop: BTreeSet<usize> = BTreeSet::new();
                for (_, g) in groups {
                    if g.len() < 2 {
                        continue;
                    }
                    let first = g[0];
                    let alts: Vec<JsStr> = g.iter().map(|&i| self.glob_parts[i][k].clone()).collect();
                    let glob = js::cat(&[&js::w("@("), &alts.join(&u('|')), &[u(')')]]);
                    if extglob_count(&glob) > MAX_EXTGLOBS {
                        continue;
                    }
                    self.glob_parts[first][k] = glob.clone();
                    self.set[first][k] = self.parse(&glob)?;
                    for &i in &g[1..] {
                        drop.insert(i);
                    }
                }
                if !drop.is_empty() {
                    merged = true;
                    let keep = |v: usize| !drop.contains(&v);
                    self.set = core::mem::take(&mut self.set).into_iter().enumerate().filter(|(i, _)| keep(*i)).map(|x| x.1).collect();
                    self.glob_parts =
                        core::mem::take(&mut self.glob_parts).into_iter().enumerate().filter(|(i, _)| keep(*i)).map(|x| x.1).collect();
                    if self.set.len() < 2 {
                        return Ok(());
                    }
                    keys = self.merge_keys();
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) {
        let mut literals = Vec::new();
        let mut shapes = Vec::new();
        for row in &self.set {
            let end = row.len().saturating_sub(1);
            let mut lits: Vec<JsStr> = Vec::new();
            for c in &row[..end] {
                if let Cell::S(s) = c {
                    if !s.is_empty() && !lits.contains(s) {
                        lits.push(s.clone());
                    }
                }
            }
            literals.push(lits);
            let p0 = row.first();
            let p1 = row.get(1);
            let p2 = row.get(2);
            let is_gs = |c: Option<&Cell>| c == Some(&Cell::Gs);
            let is_empty = |c: Option<&Cell>| matches!(c, Some(Cell::S(s)) if s.is_empty());
            let shape = if row.len() == 2 && is_gs(p0) && !is_gs(p1) {
                Some(Shape::Tail)
            } else if self.match_base && row.len() == 1 && !is_gs(p0) && !is_empty(p0) {
                Some(Shape::Base)
            } else if row.len() == 3 && is_gs(p0) && is_gs(p2) && !is_gs(p1) && !is_empty(p1) {
                Some(Shape::Mid)
            } else if row.len() == 2 && is_gs(p1) && !is_gs(p0) && !is_empty(p0) {
                Some(Shape::Head)
            } else {
                None
            };
            shapes.push(shape);
        }
        self.literal_check = literals.iter().any(|l| !l.is_empty());
        self.literals = literals;
        self.shapes = shapes;
    }

    fn portion_match(&self, p: &Cell, f: &[u16]) -> Result<bool, PatternError> {
        match p {
            Cell::S(s) => Ok(f == &s[..]),
            Cell::M(k) => Ok(!f.is_empty() && self.matchers[*k].test(f)?),
            _ => Ok(false),
        }
    }

    fn end_index(&self, p: &Cell, last: &[u16], last_start: usize, prev: Option<&[u16]>, prev_start: usize) -> Result<Option<usize>, PatternError> {
        if self.portion_match(p, last)? {
            return Ok(Some(last_start));
        }
        if let Some(pv) = prev {
            if self.portion_match(p, pv)? {
                return Ok(Some(prev_start));
            }
        }
        Ok(None)
    }

    fn walk(&self, f: &[u16], row: &[Cell], head: bool) -> Result<Can, PatternError> {
        let x = &row[if head { 0 } else { 1 }];
        let mut s = 0;
        while let Some(e) = index_from(f, u('/'), s) {
            let mut next = e + 1;
            while next < f.len() && f[next] == u('/') {
                next += 1;
            }
            let hit = match x {
                Cell::S(xs) => e - s == xs.len() && f[s..].starts_with(xs),
                Cell::M(k) => e > s && self.matchers[*k].test(&f[s..e])?,
                _ => false,
            };
            if hit && !dot_portion(f, next, f.len(), self.dot) {
                return Ok(Can::Yes);
            }
            if head || dot_portion(f, s, next, self.dot) {
                return Ok(Can::No);
            }
            s = next;
        }
        Ok(Can::No)
    }

    /// `#canMatch(f)` on POSIX with the default options.
    fn can_match(&self, f: &[u16]) -> Result<Can, PatternError> {
        let mut computed = false;
        let mut last: JsStr = Vec::new();
        let mut last_start = 0usize;
        let mut prev: Option<JsStr> = None;
        let mut prev_start = 0usize;
        'rows: for (r, row) in self.set.iter().enumerate() {
            let Some(p) = row.last() else { continue };
            let end = *p != Cell::Gs;
            if end && !computed {
                computed = true;
                let i = last_sep(f, f.len() as isize);
                last_start = (i + 1) as usize;
                last = f[last_start..].to_vec();
                if last.is_empty() && i >= 0 {
                    let mut j = i as usize;
                    while j > 0 && f[j - 1] == u('/') {
                        j -= 1;
                    }
                    prev_start = if j == 0 { 0 } else { (last_sep(f, j as isize - 1) + 1) as usize };
                    prev = Some(f[prev_start..j].to_vec());
                }
            }
            let mut tail_start: Option<usize> = None;
            if end && matches!(p, Cell::S(_)) {
                tail_start = self.end_index(p, &last, last_start, prev.as_deref(), prev_start)?;
                if tail_start.is_none() {
                    continue;
                }
            }
            if self.literal_check {
                for l in &self.literals[r] {
                    if !includes(f, l) {
                        continue 'rows;
                    }
                }
            }
            if end && matches!(p, Cell::M(_)) {
                tail_start = self.end_index(p, &last, last_start, prev.as_deref(), prev_start)?;
                if tail_start.is_none() {
                    continue;
                }
            }
            match self.shapes[r] {
                Some(Shape::Base) if end => return Ok(Can::Yes),
                Some(Shape::Tail) if end => {
                    if !dot_portion(f, 0, tail_start.unwrap_or(0), self.dot) {
                        return Ok(Can::Yes);
                    }
                    continue;
                }
                Some(Shape::Mid) | Some(Shape::Head) => {
                    let m = self.walk(f, row, self.shapes[r] == Some(Shape::Head))?;
                    if m != Can::No {
                        return Ok(m);
                    }
                    continue;
                }
                _ => {}
            }
            return Ok(Can::Maybe);
        }
        Ok(Can::No)
    }

    fn match_shape(&self, file: &[JsStr], row: &[Cell], shape: Shape) -> Result<bool, PatternError> {
        let n = file.len();
        let dot = self.dot;
        if shape == Shape::Head {
            if n < 2 || !self.portion_match(&row[0], &file[0])? {
                return Ok(false);
            }
            return Ok(file[1..].iter().all(|p| walkable(p, dot)));
        }
        let x = &row[1];
        if shape == Shape::Tail {
            let mut t = n - 1;
            if !self.portion_match(x, &file[t])? {
                if !file[t].is_empty() || n == 1 {
                    return Ok(false);
                }
                t -= 1;
                if !self.portion_match(x, &file[t])? {
                    return Ok(false);
                }
            }
            return Ok(file[..t].iter().all(|p| walkable(p, dot)));
        }
        for k in 0..n {
            if self.portion_match(x, &file[k])? && k + 1 < n {
                let mut i = k + 1;
                while i < n && walkable(&file[i], dot) {
                    i += 1;
                }
                if i == n {
                    return Ok(true);
                }
            }
            if !walkable(&file[k], dot) {
                return Ok(false);
            }
        }
        Ok(false)
    }

    fn match_one(&self, file: &[JsStr], pattern: &[Cell], fi0: usize, pi0: usize, file_end: usize) -> Result<bool, PatternError> {
        let (mut fi, mut pi) = (fi0, pi0);
        let fl = file_end.min(file.len());
        let pl = pattern.len();
        while fi < fl && pi < pl {
            let p = &pattern[pi];
            if *p == Cell::Gs {
                return Ok(false);
            }
            if !self.portion_match(p, &file[fi])? {
                return Ok(false);
            }
            fi += 1;
            pi += 1;
        }
        Ok(if fi == fl && pi == pl {
            true
        } else if fi == fl {
            false
        } else if pi == pl {
            fi == fl - 1 && file[fi].is_empty()
        } else {
            return Err(thrown("wtf?"));
        })
    }

    fn match_globstar(&self, file: &[JsStr], pattern: &[Cell]) -> Result<bool, PatternError> {
        let mut fi = 0usize;
        let firstgs = pattern.iter().position(|p| *p == Cell::Gs).unwrap_or(0);
        let lastgs = pattern.iter().rposition(|p| *p == Cell::Gs).unwrap_or(0);
        let head = &pattern[..firstgs];
        let body = if lastgs > firstgs { &pattern[firstgs + 1..lastgs] } else { &pattern[0..0] };
        let tail = &pattern[lastgs + 1..];
        let mut segments: Vec<(Vec<Cell>, usize)> = vec![(Vec::new(), 0)];
        let mut non_gs = 0usize;
        let mut sums = vec![0usize];
        for b in body {
            if *b == Cell::Gs {
                sums.push(non_gs);
                segments.push((Vec::new(), 0));
            } else {
                if let Some(s) = segments.last_mut() {
                    s.0.push(b.clone());
                }
                non_gs += 1;
            }
        }
        for (i, s) in segments.iter_mut().enumerate() {
            s.1 = non_gs - sums[i];
        }
        if !head.is_empty() {
            let head_end = fi + head.len();
            if !self.match_one(file, head, fi, 0, head_end)? {
                return Ok(false);
            }
            fi += head.len();
        }
        let mut file_tail_match = 0;
        if !tail.is_empty() {
            if tail.len() + fi > file.len() {
                return Ok(false);
            }
            let mut tail_start = file.len() - tail.len();
            if self.match_one(file, tail, tail_start, 0, file.len())? {
                file_tail_match = tail.len();
            } else {
                if !file[file.len() - 1].is_empty() || fi + tail.len() == file.len() {
                    return Ok(false);
                }
                tail_start -= 1;
                if !self.match_one(file, tail, tail_start, 0, file.len())? {
                    return Ok(false);
                }
                file_tail_match = tail.len() + 1;
            }
        }
        if body.is_empty() {
            let mut saw_some = file_tail_match != 0;
            let upto = file.len().saturating_sub(file_tail_match);
            for f in file.iter().take(upto).skip(fi) {
                saw_some = true;
                if dotty(f, self.dot) {
                    return Ok(false);
                }
            }
            return Ok(saw_some);
        }
        let mut tried = vec![-1isize; segments.len()];
        let r = self.body_sections(file, &segments, file.len() - file_tail_match, fi, 0, 0, file_tail_match != 0, &mut tried)?;
        Ok(r == Tri::True)
    }

    #[allow(clippy::too_many_arguments)]
    fn body_sections(
        &self,
        file: &[JsStr],
        segments: &[(Vec<Cell>, usize)],
        file_length: usize,
        mut fi: usize,
        bi: usize,
        depth: usize,
        mut saw_tail: bool,
        tried: &mut [isize],
    ) -> Result<Tri, PatternError> {
        let Some((body, need)) = segments.get(bi) else {
            for f in file.iter().take(file_length).skip(fi) {
                saw_tail = true;
                if dotty(f, self.dot) {
                    return Ok(Tri::False);
                }
            }
            return Ok(if saw_tail { Tri::True } else { Tri::False });
        };
        let after = file_length as isize - *need as isize;
        while fi as isize <= after {
            if fi as isize <= tried[bi] {
                return Ok(Tri::False);
            }
            tried[bi] = fi as isize;
            let m = self.match_one(file, body, fi, 0, fi + body.len())?;
            if m && depth < MAX_GLOBSTAR_RECURSION {
                let sub = self.body_sections(file, segments, file_length, fi + body.len(), bi + 1, depth + 1, saw_tail, tried)?;
                if sub != Tri::False {
                    return Ok(sub);
                }
            }
            if fi as isize == after {
                break;
            }
            let Some(f) = file.get(fi) else {
                return Err(thrown("Cannot read properties of undefined (reading 'startsWith')"));
            };
            if dotty(f, self.dot) {
                return Ok(Tri::False);
            }
            fi += 1;
        }
        Ok(Tri::Null)
    }

    fn match_row(&self, file: &[JsStr], pattern: &[Cell]) -> Result<bool, PatternError> {
        if pattern.contains(&Cell::Gs) {
            return self.match_globstar(file, pattern);
        }
        self.match_one(file, pattern, 0, 0, file.len())
    }

    fn match_full(&self, f: &[u16]) -> Result<bool, PatternError> {
        let ff = slash_split(f);
        let mut filename: &[u16] = &ff[ff.len() - 1];
        if filename.is_empty() {
            let mut i = ff.len() as isize - 2;
            while filename.is_empty() && i >= 0 {
                filename = &ff[i as usize];
                i -= 1;
            }
        }
        let base = [filename.to_vec()];
        for (r, pattern) in self.set.iter().enumerate() {
            let hit = match self.shapes[r] {
                Some(Shape::Base) => self.portion_match(&pattern[0], filename)?,
                Some(s) => self.match_shape(&ff, pattern, s)?,
                None if self.match_base && pattern.len() == 1 => self.match_row(&base, pattern)?,
                None => self.match_row(&ff, pattern)?,
            };
            if hit {
                return Ok(!self.negate);
            }
        }
        Ok(self.negate)
    }

    fn matches(&mut self, f: &[u16]) -> Result<bool, PatternError> {
        match self.can_match(f)? {
            Can::No => Ok(self.negate),
            Can::Yes => Ok(!self.negate),
            Can::Maybe => self.match_full(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let o = Options::default();
        let m = |p: &str, f: &str| matches(p, f, &o);
        assert_eq!(m("**/*.js", "a.js"), Ok(true));
        assert_eq!(m("*.js", ".a.js"), Ok(false));
        assert_eq!(m("a/**", "a"), Ok(false));
        assert_eq!(m("a/**", "a/b"), Ok(true));
        assert_eq!(m("{a,b}/c", "b/c"), Ok(true));
        assert_eq!(m("!a", "b"), Ok(true));
        assert_eq!(m("!(a)", "b"), Ok(true));
        assert_eq!(m("!(a)", "a"), Ok(true));
        assert_eq!(m("x!(a)", "xa"), Ok(false));
        assert_eq!(m("+(a|b)", "abba"), Ok(true));
        assert_eq!(m("[[:alpha:]]#", "a#"), Ok(true));
        assert_eq!(m("x{1..200}", "x150"), Ok(true));
        assert_eq!(m("x{1..200}", "x201"), Ok(false));
    }

    #[test]
    fn numeric_ranges() {
        let mut classes = Vec::new();
        let alts = (Ranges { classes: &mut classes }).numeric_range(&js::w("-05"), &js::w("3")).unwrap().unwrap();
        assert_eq!(alts.len(), 2);
    }
}
