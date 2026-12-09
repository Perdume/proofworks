//! `.dockerignore` as BuildKit reads it: moby/patternmatcher v0.6.1
//! (`ignorefile.ReadAll`, `New`, `Pattern.match`) and the walk of
//! tonistiigi/fsutil that sends the build context
//! (`MatchesUsingParentResults`, with its pruning of excluded
//! directories), at the versions BuildKit v0.35.1 pins.
//!
//! A line is trimmed, a leading `#` makes it a comment, `!` re-includes,
//! the rest goes through Go's `filepath.Clean` (so `a/`, `./a` and `/a` are
//! `a`) and is checked with `filepath.Match`. A pattern is then compared
//! with the path in one of four ways, decided by its characters:
//!
//! - no wildcard and no `\`: the path must equal the pattern;
//! - only `**` at the end (`dir/**`): a string prefix, so `a**` matches
//!   `abc/d`;
//! - `**` first and nothing else special (`**/x.txt`, `**x`): a string
//!   suffix, so `**x` matches `ax` and `b/ax`;
//! - otherwise a Go regular expression built from the pattern: `*` is
//!   `[^/]*`, `?` is `[^/]`, `**/` is `(.*/)?`, `[` and `]` are copied as
//!   they are (so a class is Go regexp syntax: `[!a]` is "`!` or `a`",
//!   `[^a]` negates, `[[:alpha:]]` and `\d` work) and `\x` becomes the regexp
//!   escape `\x`.
//!
//! A path is left out of the context when the last pattern that decides
//! for it, or for one of its parent directories, is not a `!` pattern.
//! [`crate::PatternList`] is the whole file; one pattern is a file with one
//! line. Not modelled (answered `Unsupported`): `\p{...}` Unicode classes
//! and a pattern starting with U+FEFF.

use crate::list::Decision;
use crate::{Options, PatternError};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

// ---------------------------------------------------------------- Go helpers

/// `strings.TrimSpace` (`unicode.IsSpace` is the White_Space property).
fn trim_space(s: &str) -> &str {
    s.trim_matches(char::is_whitespace)
}

/// `path.Clean` (`filepath.Clean` on Unix).
pub(crate) fn clean(p: &str) -> String {
    if p.is_empty() {
        return String::from(".");
    }
    let rooted = p.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                if matches!(out.last(), Some(&x) if x != "..") {
                    out.pop();
                } else if !rooted {
                    out.push("..");
                }
            }
            c => out.push(c),
        }
    }
    let body = out.join("/");
    match (rooted, body.is_empty()) {
        (true, _) => format!("/{body}"),
        (false, true) => String::from("."),
        (false, false) => body,
    }
}

// ---------------------------------------------------------------- RE2 subset

#[derive(Clone, Debug)]
enum Re {
    /// A set of code point ranges (a literal is a one-point set).
    Set(Vec<(u32, u32)>),
    /// `.` without the `s` flag.
    AnyNotNl,
    BeginText,
    EndText,
    WordBoundary(bool),
    /// Alternatives (a group, or the whole expression).
    Alt(Vec<Vec<Re>>),
    Star(Box<Re>),
    Plus(Box<Re>),
    Quest(Box<Re>),
    /// `{min,max}`; `None` is unbounded.
    Repeat(Box<Re>, u32, Option<u32>),
}

fn regexp_error(what: &str) -> PatternError {
    PatternError::Rejected(format!("dockerignore: the pattern's regexp does not compile ({what}): ErrBadPattern"))
}

const MAX_RUNE: u32 = 0x10FFFF;

fn negate(mut r: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    r.sort_unstable();
    let mut out = Vec::new();
    let mut next = 0u32;
    for (lo, hi) in r {
        if lo > next {
            out.push((next, lo - 1));
        }
        if hi + 1 > next {
            next = hi + 1;
        }
    }
    if next <= MAX_RUNE {
        out.push((next, MAX_RUNE));
    }
    out
}

/// Perl and POSIX groups of `regexp/syntax` (ASCII).
fn perl_group(c: char) -> Option<(bool, &'static [(u32, u32)])> {
    const D: &[(u32, u32)] = &[(0x30, 0x39)];
    const S: &[(u32, u32)] = &[(0x9, 0xa), (0xc, 0xd), (0x20, 0x20)];
    const W: &[(u32, u32)] = &[(0x30, 0x39), (0x41, 0x5a), (0x5f, 0x5f), (0x61, 0x7a)];
    Some(match c {
        'd' => (true, D),
        'D' => (false, D),
        's' => (true, S),
        'S' => (false, S),
        'w' => (true, W),
        'W' => (false, W),
        _ => return None,
    })
}

fn posix_group(name: &str) -> Option<&'static [(u32, u32)]> {
    Some(match name {
        "alnum" => &[(0x30, 0x39), (0x41, 0x5a), (0x61, 0x7a)],
        "alpha" => &[(0x41, 0x5a), (0x61, 0x7a)],
        "ascii" => &[(0x0, 0x7f)],
        "blank" => &[(0x9, 0x9), (0x20, 0x20)],
        "cntrl" => &[(0x0, 0x1f), (0x7f, 0x7f)],
        "digit" => &[(0x30, 0x39)],
        "graph" => &[(0x21, 0x7e)],
        "lower" => &[(0x61, 0x7a)],
        "print" => &[(0x20, 0x7e)],
        "punct" => &[(0x21, 0x2f), (0x3a, 0x40), (0x5b, 0x60), (0x7b, 0x7e)],
        "space" => &[(0x9, 0xd), (0x20, 0x20)],
        "upper" => &[(0x41, 0x5a)],
        "word" => &[(0x30, 0x39), (0x41, 0x5a), (0x5f, 0x5f), (0x61, 0x7a)],
        "xdigit" => &[(0x30, 0x39), (0x41, 0x46), (0x61, 0x66)],
        _ => return None,
    })
}

fn unhex(c: char) -> Option<u32> {
    c.to_digit(16)
}

struct Parser {
    t: Vec<char>,
    i: usize,
}

impl Parser {
    fn peek(&self, k: usize) -> Option<char> {
        self.t.get(self.i + k).copied()
    }

    /// `parseEscape` at a `\`: one code point.
    fn escape(&mut self) -> Result<u32, PatternError> {
        self.i += 1; // the backslash
        let Some(c) = self.peek(0) else {
            return Err(regexp_error("trailing backslash"));
        };
        self.i += 1;
        match c {
            c if (c as u32) < 0x80 && !c.is_ascii_alphanumeric() => Ok(c as u32),
            '1'..='7' if !matches!(self.peek(0), Some('0'..='7')) => Err(regexp_error("backreference")),
            '0'..='7' => {
                let mut r = c as u32 - '0' as u32;
                for _ in 1..3 {
                    match self.peek(0) {
                        Some(d @ '0'..='7') => {
                            r = r * 8 + (d as u32 - '0' as u32);
                            self.i += 1;
                        }
                        _ => break,
                    }
                }
                Ok(r)
            }
            'x' => {
                let Some(c) = self.peek(0) else {
                    return Err(regexp_error("invalid escape"));
                };
                self.i += 1;
                if c == '{' {
                    let mut r = 0u32;
                    let mut n = 0;
                    loop {
                        let Some(c) = self.peek(0) else {
                            return Err(regexp_error("invalid escape"));
                        };
                        self.i += 1;
                        if c == '}' {
                            break;
                        }
                        let v = unhex(c).ok_or_else(|| regexp_error("invalid escape"))?;
                        r = r * 16 + v;
                        if r > MAX_RUNE {
                            return Err(regexp_error("invalid escape"));
                        }
                        n += 1;
                    }
                    if n == 0 {
                        return Err(regexp_error("invalid escape"));
                    }
                    return Ok(r);
                }
                let x = unhex(c);
                let Some(d) = self.peek(0) else {
                    return Err(regexp_error("invalid escape"));
                };
                self.i += 1;
                match (x, unhex(d)) {
                    (Some(x), Some(y)) => Ok(x * 16 + y),
                    _ => Err(regexp_error("invalid escape")),
                }
            }
            'a' => Ok(7),
            'f' => Ok(0xc),
            'n' => Ok(0xa),
            'r' => Ok(0xd),
            't' => Ok(9),
            'v' => Ok(0xb),
            _ => Err(regexp_error("invalid escape")),
        }
    }

    /// `parseClass` at a `[`.
    fn class(&mut self) -> Result<Re, PatternError> {
        self.i += 1;
        let mut neg = false;
        if self.peek(0) == Some('^') {
            neg = true;
            self.i += 1;
        }
        let mut set: Vec<(u32, u32)> = Vec::new();
        let mut first = true;
        loop {
            match self.peek(0) {
                None => return Err(regexp_error("missing closing ]")),
                Some(']') if !first => break,
                _ => {}
            }
            first = false;
            // POSIX [:alnum:]
            if self.peek(0) == Some('[') && self.peek(1) == Some(':') {
                let rest: String = self.t[self.i + 2..].iter().collect();
                if let Some(k) = rest.find(":]") {
                    let name = &rest[..k];
                    let (neg_g, name) = match name.strip_prefix('^') {
                        Some(n) => (true, n),
                        None => (false, name),
                    };
                    let g = posix_group(name).ok_or_else(|| regexp_error("invalid character class range"))?;
                    set.extend(if neg_g { negate(g.to_vec()) } else { g.to_vec() });
                    self.i += 2 + rest[..k].chars().count() + 2;
                    continue;
                }
            }
            if self.peek(0) == Some('\\') {
                match self.peek(1) {
                    Some('p' | 'P') => {
                        return Err(PatternError::Unsupported("dockerignore: \\p{...} Unicode classes are not modelled".into()))
                    }
                    Some(c) => {
                        if let Some((pos, g)) = perl_group(c) {
                            set.extend(if pos { g.to_vec() } else { negate(g.to_vec()) });
                            self.i += 2;
                            continue;
                        }
                    }
                    None => {}
                }
            }
            let lo = self.class_char()?;
            let mut hi = lo;
            if self.peek(0) == Some('-') && self.peek(1).is_some_and(|c| c != ']') {
                self.i += 1;
                hi = self.class_char()?;
                if hi < lo {
                    return Err(regexp_error("invalid character class range"));
                }
            }
            set.push((lo, hi));
        }
        self.i += 1; // ]
        Ok(Re::Set(if neg { negate(set) } else { set }))
    }

    fn class_char(&mut self) -> Result<u32, PatternError> {
        match self.peek(0) {
            None => Err(regexp_error("missing closing ]")),
            Some('\\') => self.escape(),
            Some(c) => {
                self.i += 1;
                Ok(c as u32)
            }
        }
    }

    /// Alternatives separated by `|`, up to `)` when `depth` > 0.
    fn alt(&mut self, depth: usize) -> Result<Re, PatternError> {
        let mut alts = vec![self.seq(depth)?];
        while self.peek(0) == Some('|') {
            self.i += 1;
            alts.push(self.seq(depth)?);
        }
        Ok(Re::Alt(alts))
    }

    /// `parseRepeat` at a `{`: (min, max, length) of `{n}`, `{n,}`,
    /// `{n,m}`; `None` when the `{` is a literal.
    fn counted(&self) -> Option<(i64, i64, usize)> {
        let t = &self.t[self.i..];
        let int = |k: usize| -> Option<(i64, usize)> {
            let mut j = k;
            while t.get(j).is_some_and(|c| c.is_ascii_digit()) {
                j += 1;
            }
            if j == k || (j - k >= 2 && t[k] == '0') {
                return None;
            }
            let mut n: i64 = 0;
            for c in &t[k..j] {
                if n >= 100_000_000 {
                    n = -1;
                    break;
                }
                n = n * 10 + (*c as i64 - '0' as i64);
            }
            Some((n, j))
        };
        let (mut min, mut k) = int(1)?;
        let max;
        match t.get(k)? {
            ',' => {
                k += 1;
                match t.get(k)? {
                    '}' => max = -1,
                    _ => {
                        let (m, j) = int(k)?;
                        k = j;
                        max = m;
                        if m < 0 {
                            min = -1;
                        }
                    }
                }
            }
            _ => max = min,
        }
        if t.get(k) != Some(&'}') {
            return None;
        }
        Some((min, max, k + 1))
    }

    /// A sequence, up to `|`, or `)` when `depth` > 0.
    fn seq(&mut self, depth: usize) -> Result<Vec<Re>, PatternError> {
        let mut out: Vec<Re> = Vec::new();
        let mut last_repeat = false;
        while let Some(c) = self.peek(0) {
            let mut repeat = false;
            match c {
                '(' => {
                    if self.peek(1) == Some('?') {
                        return Err(PatternError::Unsupported("dockerignore: regexp flags".into()));
                    }
                    self.i += 1;
                    let inner = self.alt(depth + 1)?;
                    if self.peek(0) != Some(')') {
                        return Err(regexp_error("missing closing )"));
                    }
                    self.i += 1;
                    out.push(inner);
                }
                ')' => {
                    if depth == 0 {
                        return Err(regexp_error("unexpected )"));
                    }
                    return Ok(out);
                }
                '|' => return Ok(out),
                '^' => {
                    self.i += 1;
                    out.push(Re::BeginText);
                }
                '$' => {
                    self.i += 1;
                    out.push(Re::EndText);
                }
                '.' => {
                    self.i += 1;
                    out.push(Re::AnyNotNl);
                }
                '[' => out.push(self.class()?),
                '*' | '+' | '?' | '{' => {
                    let mut counted = None;
                    if c == '{' {
                        match self.counted() {
                            None => {
                                // not a repetition: a literal `{`
                                self.i += 1;
                                out.push(Re::Set(vec![('{' as u32, '{' as u32)]));
                                last_repeat = false;
                                continue;
                            }
                            Some((min, max, len)) => {
                                if min < 0 || min > 1000 || max > 1000 || (max >= 0 && min > max) {
                                    return Err(regexp_error("invalid repeat count"));
                                }
                                counted = Some((min as u32, if max < 0 { None } else { Some(max as u32) }));
                                self.i += len;
                            }
                        }
                    } else {
                        self.i += 1;
                    }
                    if self.peek(0) == Some('?') {
                        self.i += 1; // non-greedy: the same yes/no
                    }
                    if last_repeat {
                        return Err(regexp_error("invalid nested repetition operator"));
                    }
                    let Some(sub) = out.pop() else {
                        return Err(regexp_error("missing argument to repetition operator"));
                    };
                    let sub = Box::new(sub);
                    out.push(match (c, counted) {
                        (_, Some((min, max))) => Re::Repeat(sub, min, max),
                        ('*', _) => Re::Star(sub),
                        ('+', _) => Re::Plus(sub),
                        _ => Re::Quest(sub),
                    });
                    repeat = true;
                }
                '\\' => match self.peek(1) {
                    Some('A') => {
                        self.i += 2;
                        out.push(Re::BeginText);
                    }
                    Some('z') => {
                        self.i += 2;
                        out.push(Re::EndText);
                    }
                    Some('b') => {
                        self.i += 2;
                        out.push(Re::WordBoundary(true));
                    }
                    Some('B') => {
                        self.i += 2;
                        out.push(Re::WordBoundary(false));
                    }
                    Some('C') => return Err(regexp_error("invalid escape \\C")),
                    Some('Q') => {
                        // \Q...\E: literals
                        self.i += 2;
                        while let Some(c) = self.peek(0) {
                            if c == '\\' && self.peek(1) == Some('E') {
                                self.i += 2;
                                break;
                            }
                            self.i += 1;
                            out.push(Re::Set(vec![(c as u32, c as u32)]));
                        }
                    }
                    Some('p' | 'P') => {
                        return Err(PatternError::Unsupported("dockerignore: \\p{...} Unicode classes are not modelled".into()))
                    }
                    Some(c) if perl_group(c).is_some() => {
                        let (pos, g) = perl_group(c).unwrap_or((true, &[]));
                        self.i += 2;
                        out.push(Re::Set(if pos { g.to_vec() } else { negate(g.to_vec()) }));
                    }
                    _ => {
                        let r = self.escape()?;
                        out.push(Re::Set(vec![(r, r)]));
                    }
                },
                c => {
                    self.i += 1;
                    out.push(Re::Set(vec![(c as u32, c as u32)]));
                }
            }
            last_repeat = repeat;
        }
        if depth > 0 {
            return Err(regexp_error("missing closing )"));
        }
        Ok(out)
    }
}

/// A compiled program (Thompson NFA): RE2 matches in linear time and so
/// does this.
#[derive(Clone, Debug)]
enum Inst {
    Set(Vec<(u32, u32)>),
    AnyNotNl,
    Assert(Assert),
    Split(usize, usize),
    Jmp(usize),
    Match,
}

#[derive(Clone, Copy, Debug)]
enum Assert {
    BeginText,
    EndText,
    Word(bool),
}

fn compile(res: &[Re], prog: &mut Vec<Inst>) {
    for r in res {
        match r {
            Re::Set(s) => prog.push(Inst::Set(s.clone())),
            Re::AnyNotNl => prog.push(Inst::AnyNotNl),
            Re::BeginText => prog.push(Inst::Assert(Assert::BeginText)),
            Re::EndText => prog.push(Inst::Assert(Assert::EndText)),
            Re::WordBoundary(b) => prog.push(Inst::Assert(Assert::Word(*b))),
            Re::Alt(alts) => {
                // Split(a1, next) a1 Jmp(end) next: Split(a2, ...) ... ak
                let mut jumps = Vec::new();
                for (k, a) in alts.iter().enumerate() {
                    if k + 1 < alts.len() {
                        let split = prog.len();
                        prog.push(Inst::Split(0, 0));
                        compile(a, prog);
                        jumps.push(prog.len());
                        prog.push(Inst::Jmp(0));
                        let next = prog.len();
                        prog[split] = Inst::Split(split + 1, next);
                    } else {
                        compile(a, prog);
                    }
                }
                let end = prog.len();
                for j in jumps {
                    prog[j] = Inst::Jmp(end);
                }
            }
            Re::Repeat(sub, min, max) => {
                for _ in 0..*min {
                    compile(core::slice::from_ref(sub.as_ref()), prog);
                }
                match max {
                    None => compile(&[Re::Star(sub.clone())], prog),
                    Some(max) => {
                        for _ in *min..*max {
                            compile(&[Re::Quest(sub.clone())], prog);
                        }
                    }
                }
            }
            Re::Star(sub) => {
                let l1 = prog.len();
                prog.push(Inst::Split(0, 0));
                compile(core::slice::from_ref(sub.as_ref()), prog);
                prog.push(Inst::Jmp(l1));
                let l3 = prog.len();
                prog[l1] = Inst::Split(l1 + 1, l3);
            }
            Re::Plus(sub) => {
                let l1 = prog.len();
                compile(core::slice::from_ref(sub.as_ref()), prog);
                let l3 = prog.len() + 1;
                prog.push(Inst::Split(l1, l3));
            }
            Re::Quest(sub) => {
                let l1 = prog.len();
                prog.push(Inst::Split(0, 0));
                compile(core::slice::from_ref(sub.as_ref()), prog);
                let l3 = prog.len();
                prog[l1] = Inst::Split(l1 + 1, l3);
            }
        }
    }
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `regexp.MatchString`: a match anywhere in `s`.
fn run(prog: &[Inst], s: &[char]) -> bool {
    let n = prog.len();
    let mut cur = vec![false; n];
    let mut seen = vec![usize::MAX; n];
    let mut stack = Vec::new();
    for pos in 0..=s.len() {
        // closure of the current set plus a fresh start (unanchored)
        let mut next = vec![false; n];
        let add = |pc0: usize, list: &mut Vec<bool>, stack: &mut Vec<usize>, seen: &mut Vec<usize>| -> bool {
            stack.push(pc0);
            while let Some(pc) = stack.pop() {
                if seen[pc] == pos {
                    continue;
                }
                seen[pc] = pos;
                match &prog[pc] {
                    Inst::Match => return true,
                    Inst::Jmp(x) => stack.push(*x),
                    Inst::Split(a, b) => {
                        stack.push(*b);
                        stack.push(*a);
                    }
                    Inst::Assert(a) => {
                        let ok = match a {
                            Assert::BeginText => pos == 0,
                            Assert::EndText => pos == s.len(),
                            Assert::Word(b) => {
                                (is_word(pos.checked_sub(1).map(|p| s[p])) != is_word(s.get(pos).copied())) == *b
                            }
                        };
                        if ok {
                            stack.push(pc + 1);
                        }
                    }
                    _ => list[pc] = true,
                }
            }
            false
        };
        let mut threads: Vec<usize> = (0..n).filter(|&pc| cur[pc]).collect();
        threads.push(0);
        for pc in threads {
            if add(pc, &mut next, &mut stack, &mut seen) {
                return true;
            }
        }
        if pos == s.len() {
            break;
        }
        let c = s[pos];
        let mut stepped = vec![false; n];
        for pc in 0..n {
            if !next[pc] {
                continue;
            }
            let ok = match &prog[pc] {
                Inst::Set(r) => r.iter().any(|&(lo, hi)| lo <= c as u32 && c as u32 <= hi),
                Inst::AnyNotNl => c != '\n',
                _ => false,
            };
            if ok {
                stepped[pc + 1] = true;
            }
        }
        cur = stepped;
    }
    false
}

// ---------------------------------------------------------------- patternmatcher

#[derive(Clone, Debug)]
enum Kind {
    Exact,
    Prefix,
    Suffix,
    Regexp(Result<Vec<Inst>, PatternError>),
}

#[derive(Clone, Debug)]
struct Pattern {
    cleaned: String,
    exclusion: bool,
    kind: Kind,
}

/// The characters for which patternmatcher's `shouldEscape` is true.
const SHOULD_ESCAPE: &str = ".+()$";

impl Pattern {
    /// `Pattern.compile`: the match type and the regexp source.
    fn compile(cleaned: &str) -> Result<Kind, PatternError> {
        let mut it = cleaned.chars().peekable();
        let mut reg = String::from("^");
        let mut kind = 0; // 0 exact, 1 prefix, 2 suffix, 3 regexp
        let mut i = 0;
        while let Some(ch) = it.next() {
            if ch == '*' {
                if it.peek() == Some(&'*') {
                    it.next();
                    if it.peek() == Some(&'/') {
                        it.next();
                    }
                    if it.peek().is_none() {
                        if kind == 0 {
                            kind = 1;
                        } else {
                            reg.push_str(".*");
                            kind = 3;
                        }
                    } else {
                        reg.push_str("(.*/)?");
                        kind = 3;
                    }
                    if i == 0 {
                        kind = 2;
                    }
                } else {
                    reg.push_str("[^/]*");
                    kind = 3;
                }
            } else if ch == '?' {
                reg.push_str("[^/]");
                kind = 3;
            } else if SHOULD_ESCAPE.contains(ch) {
                reg.push('\\');
                reg.push(ch);
            } else if ch == '\\' {
                match it.next() {
                    Some(n) => {
                        reg.push('\\');
                        reg.push(n);
                        kind = 3;
                    }
                    None => reg.push('\\'),
                }
            } else if ch == '[' || ch == ']' {
                reg.push(ch);
                kind = 3;
            } else {
                reg.push(ch);
            }
            i += 1;
        }
        Ok(match kind {
            0 => Kind::Exact,
            1 => Kind::Prefix,
            2 => Kind::Suffix,
            _ => {
                reg.push('$');
                let mut p = Parser { t: reg.chars().collect(), i: 0 };
                Kind::Regexp(match p.alt(0) {
                    Ok(re) => {
                        let mut prog = Vec::new();
                        compile(&[re], &mut prog);
                        prog.push(Inst::Match);
                        Ok(prog)
                    }
                    Err(e) => Err(e),
                })
            }
        })
    }

    /// `Pattern.match` on a slash-separated relative path.
    fn matches(&self, path: &str) -> Result<bool, PatternError> {
        let c = &self.cleaned;
        Ok(match &self.kind {
            Kind::Exact => path == c,
            Kind::Prefix => path.starts_with(&c[..c.len() - 2]),
            Kind::Suffix => {
                let suffix = &c[2..];
                path.ends_with(suffix) || suffix.strip_prefix('/').is_some_and(|s| path == s)
            }
            Kind::Regexp(Ok(prog)) => run(prog, &path.chars().collect::<Vec<_>>()),
            Kind::Regexp(Err(e)) => return Err(e.clone()),
        })
    }

    /// fsutil's `patternWithoutTrailingGlob`.
    fn without_trailing_glob(&self) -> &str {
        let s = self.cleaned.strip_suffix("/**").unwrap_or(&self.cleaned);
        s.strip_suffix("/*").unwrap_or(s)
    }
}

/// `ignorefile.ReadAll` over the lines, then `patternmatcher.New`:
/// the patterns with the index of the line each came from.
fn read(lines: &[String]) -> Result<Vec<(usize, Pattern)>, PatternError> {
    let mut out = Vec::new();
    for (k, line) in lines.iter().enumerate() {
        if line.contains('\n') {
            return Err(PatternError::Rejected("dockerignore: a pattern is one line; it cannot contain a newline".into()));
        }
        if line.len() >= 65535 {
            return Err(PatternError::Unsupported("dockerignore: a line longer than bufio.Scanner's 64 KiB".into()));
        }
        // ReadAll
        let mut l = line.as_str();
        if k == 0 {
            l = l.strip_prefix('\u{FEFF}').unwrap_or(l);
        }
        let l = l.strip_suffix('\r').unwrap_or(l);
        if l.starts_with('#') {
            continue;
        }
        let mut p = trim_space(l);
        if p.is_empty() {
            continue;
        }
        let invert = p.starts_with('!');
        if invert {
            p = trim_space(&p[1..]);
        }
        let mut pat = String::new();
        if !p.is_empty() {
            let c = clean(p);
            pat = match c.strip_prefix('/') {
                Some(rest) if c.len() > 1 => String::from(rest),
                _ => c,
            };
        }
        if invert {
            pat.insert(0, '!');
        }
        // New
        let p = trim_space(&pat);
        if p.is_empty() {
            continue;
        }
        let mut p = clean(p);
        let mut exclusion = false;
        if p.starts_with('!') {
            if p.len() == 1 {
                return Err(PatternError::Rejected("dockerignore: illegal exclusion pattern: \"!\"".into()));
            }
            exclusion = true;
            p.remove(0);
        }
        super::golang::filepath_match(&p, ".", &Options::default())?;
        if p.starts_with('\u{FEFF}') {
            return Err(PatternError::Unsupported("dockerignore: a pattern starting with U+FEFF".into()));
        }
        let kind = Pattern::compile(&p)?;
        out.push((k, Pattern { cleaned: p, exclusion, kind }));
    }
    Ok(out)
}

/// One pattern: the only line of a `.dockerignore`. Is `path` left out of
/// the build context?
pub fn matches(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    decide(&[String::from(pattern)], path, o).map(|d| d.selected)
}

/// The lines of a `.dockerignore`: is `path` left out of the build context?
/// `by` is the line of the pattern that decided last; `via_parent` the
/// directory (its byte length in `path`) the walk did not enter.
///
/// For a directory this is the verdict on the directory itself. BuildKit
/// still sends a left-out directory, without the rest of its contents, when
/// something inside it is re-included by a `!` pattern.
pub fn decide(lines: &[String], path: &str, _o: &Options) -> Result<Decision, PatternError> {
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "dockerignore: give the path relative to the build context, without ., .. or empty components".into(),
        ));
    }
    let pats = read(lines)?;
    if pats.is_empty() {
        return Ok(Decision { selected: false, by: None, via_parent: None });
    }
    let exclusions = pats.iter().any(|(_, p)| p.exclusion);
    let only_prefix_exceptions = pats
        .iter()
        .all(|(_, p)| !p.exclusion || !p.without_trailing_glob().contains(['*', '[', ']', '?', '^', '\\']));
    // The walk from the top: each directory on the way, then the path.
    let mut parent: Vec<bool> = Vec::new();
    let ends: Vec<usize> = path.match_indices('/').map(|(i, _)| i).chain(core::iter::once(path.len())).collect();
    let mut decision = Decision { selected: false, by: None, via_parent: None };
    for (step, &end) in ends.iter().enumerate() {
        let q = &path[..end];
        // MatchesUsingParentResults
        let mut matched = false;
        let mut by = None;
        let mut info = vec![false; pats.len()];
        for (i, (line, pat)) in pats.iter().enumerate() {
            let mut m = parent.get(i).copied().unwrap_or(false);
            if !m {
                if pat.exclusion != matched {
                    continue;
                }
                // (a top-level entry has no parent results; its own parent
                // check finds no parent directory)
                m = pat.matches(q)?;
            }
            info[i] = m;
            if m {
                matched = !pat.exclusion;
                by = Some(*line);
            }
        }
        decision = Decision { selected: matched, by, via_parent: None };
        if step + 1 < ends.len() && matched && only_prefix_exceptions {
            // fsutil skips an excluded directory unless an exception
            // pattern names something inside it
            let dir_slash = format!("{q}/");
            let enter = exclusions
                && pats.iter().any(|(_, p)| p.exclusion && format!("{}/", p.without_trailing_glob()).starts_with(&dir_slash));
            if !enter {
                return Ok(Decision { selected: true, by, via_parent: Some(end) });
            }
        }
        parent = info;
    }
    Ok(decision)
}
