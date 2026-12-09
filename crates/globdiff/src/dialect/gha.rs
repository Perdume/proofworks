//! GitHub Actions filters: `on.<push|pull_request|pull_request_target>`
//! `paths` / `paths-ignore`, `branches` / `branches-ignore`, `tags` /
//! `tags-ignore`, and `workflow_run` `branches`.
//!
//! The matcher runs on GitHub's servers, so the oracle is github.com itself
//! (research/globdiff/github): workflows pushed on throwaway branches of this
//! repository, one per case, and a case matched when GitHub created a run.
//! What those runs show (tests/corpus/github.txt, 8,500+ recorded answers):
//! GitHub checks a pattern with rules of its own, turns it into a Go regular
//! expression and asks Go's `regexp` package, with the pattern anchored as
//! `^…$` and the path (or the ref name, `main`, without `refs/heads/`)
//! searched. The engine is identified by the backslash escapes GitHub
//! accepts: exactly the ones Go's `regexp/syntax` accepts.
//!
//! | pattern | regular expression |
//! |---|---|
//! | `*` | `[^/]*` |
//! | `**` | `.*` (Go's `.` stops at a newline) |
//! | `**/` | `.*/?`, so `**/README.md` also matches `xREADME.md` |
//! | `?`, `+` | themselves: zero or one, one or more of the preceding character; first in the pattern they apply to `^`, so `?a` matches every path ending in `a` |
//! | `[…]` | itself, after checking: ASCII letters and digits, ranges within letters or within digits, `^` first negates |
//! | `\` and a character | themselves: `\d`, `\w`, `\s`, `\b` keep their regular-expression meaning |
//! | anything else | the literal character |
//!
//! Refused by GitHub (the workflow fails to load): an empty pattern, three
//! or more `*` in a row, `?` or `+` after `*`, `**`, `**/`, `?` or `+`, a
//! `[]` with anything but letters, digits and same-kind ranges, a trailing
//! `\` or one before a newline, and every escape Go's `regexp` refuses.
//! `\Q` and `\pL`-style Unicode classes are accepted by GitHub but not
//! modelled here ([`PatternError::Unsupported`]).
//!
//! A pattern list (`paths:`) is read in order and the last pattern that
//! matches decides; `!pattern` excludes. `paths-ignore` reads its list the
//! same way, so `!` re-includes there too.

use crate::list::Decision;
use crate::{Options, PatternError};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quant {
    One,
    Opt,
    Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assert {
    /// `^` without the `m` flag, and `\A`: the start of the text.
    Begin,
    /// `$` without the `m` flag, and `\z`: the end of the text.
    End,
    /// `\b`: an ASCII word boundary.
    Word,
    /// `\B`
    NotWord,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Lit(char),
    /// `[^/]*`, from `*`
    NotSlashStar,
    /// `.*`, from `**`: anything but a newline
    DotStar,
    /// A bracket expression or `\d`, `\s`, `\w` and their negations.
    Class {
        neg: bool,
        ranges: Vec<(char, char)>,
    },
    Assert(Assert),
}

#[derive(Clone, Debug)]
struct Item {
    node: Node,
    q: Quant,
}

fn refused(msg: String) -> PatternError {
    PatternError::Rejected(format!("GitHub refuses the workflow: {msg}"))
}

const DIGIT: &[(char, char)] = &[('0', '9')];
const WORD: &[(char, char)] = &[('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')];
const SPACE: &[(char, char)] = &[('\t', '\n'), ('\x0c', '\r'), (' ', ' ')];

/// What came before a `?` or `+`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prev {
    Start,
    Star,
    Quant,
    Other,
}

/// The items of one pattern (without its leading `!`), checked the way
/// GitHub checks it and then the way Go's `regexp/syntax` reads the
/// expression GitHub builds.
fn compile(p: &str) -> Result<Vec<Item>, PatternError> {
    let c: Vec<char> = p.chars().collect();
    let mut items = alloc::vec![Item {
        node: Node::Assert(Assert::Begin),
        q: Quant::One
    }];
    let mut prev = Prev::Start;
    let mut i = 0;
    let push = |items: &mut Vec<Item>, node: Node| {
        items.push(Item {
            node,
            q: Quant::One,
        })
    };
    while i < c.len() {
        match c[i] {
            '*' => {
                let start = i;
                while i < c.len() && c[i] == '*' {
                    i += 1;
                }
                match i - start {
                    1 => push(&mut items, Node::NotSlashStar),
                    2 => {
                        push(&mut items, Node::DotStar);
                        if c.get(i) == Some(&'/') {
                            items.push(Item {
                                node: Node::Lit('/'),
                                q: Quant::Opt,
                            });
                            i += 1;
                        }
                    }
                    _ => return Err(refused("more than two `*` in a row".into())),
                }
                prev = Prev::Star;
            }
            q @ ('?' | '+') => {
                if matches!(prev, Prev::Star | Prev::Quant) {
                    return Err(refused(format!(
                        "`{q}` after a wildcard or another `?`/`+`"
                    )));
                }
                let last = items.last_mut().expect("the start anchor is first");
                // Go: a repeated repetition (`a??` is lazy, not double) is
                // refused by GitHub before Go sees it (prev == Quant).
                last.q = if q == '?' { Quant::Opt } else { Quant::Plus };
                prev = Prev::Quant;
                i += 1;
            }
            '[' => {
                let mut j = i + 1;
                let neg = c.get(j) == Some(&'^');
                if neg {
                    j += 1;
                }
                let mut ranges = Vec::new();
                loop {
                    let Some(&lo) = c.get(j) else {
                        return Err(refused("`[` without `]`".into()));
                    };
                    if lo == ']' {
                        break;
                    }
                    if !lo.is_ascii_alphanumeric() {
                        return Err(refused(format!(
                            "`{}` inside `[]` (only ASCII letters and digits)",
                            lo.escape_debug()
                        )));
                    }
                    if c.get(j + 1) == Some(&'-') && c.get(j + 2).is_some_and(|&h| h != ']') {
                        let hi = c[j + 2];
                        if !hi.is_ascii_alphanumeric()
                            || lo.is_ascii_digit() != hi.is_ascii_digit()
                            || lo > hi
                        {
                            return Err(refused(format!(
                                "range `{lo}-{}` inside `[]` (letters to letters or digits to digits, low to high)",
                                hi.escape_debug()
                            )));
                        }
                        ranges.push((lo, hi));
                        j += 3;
                    } else {
                        ranges.push((lo, lo));
                        j += 1;
                    }
                }
                if ranges.is_empty() {
                    return Err(refused("empty `[]`".into()));
                }
                push(&mut items, Node::Class { neg, ranges });
                i = j + 1;
                prev = Prev::Other;
            }
            '\\' => {
                let Some(&e) = c.get(i + 1) else {
                    return Err(refused("trailing `\\`".into()));
                };
                if e == '\n' {
                    // Go would read a newline; GitHub refuses it (esc2-nl).
                    return Err(refused("`\\` before a newline".into()));
                }
                if e == '\r' {
                    return Err(PatternError::Unsupported(
                        "gha: GitHub refuses `\\` before a newline; before a carriage return is not recorded".into(),
                    ));
                }
                i += 2;
                let class = |neg: bool, r: &[(char, char)]| Node::Class {
                    neg,
                    ranges: r.to_vec(),
                };
                let node = match e {
                    'a' => Node::Lit('\x07'),
                    'f' => Node::Lit('\x0c'),
                    't' => Node::Lit('\t'),
                    'n' => Node::Lit('\n'),
                    'r' => Node::Lit('\r'),
                    'v' => Node::Lit('\x0b'),
                    'd' => class(false, DIGIT),
                    'D' => class(true, DIGIT),
                    's' => class(false, SPACE),
                    'S' => class(true, SPACE),
                    'w' => class(false, WORD),
                    'W' => class(true, WORD),
                    'b' => Node::Assert(Assert::Word),
                    'B' => Node::Assert(Assert::NotWord),
                    'A' => Node::Assert(Assert::Begin),
                    'z' => Node::Assert(Assert::End),
                    'x' => {
                        // GitHub copies the next two characters one by one
                        // (each a digit or letter stays itself), so Go sees
                        // `\xHH` only when both are hexadecimal digits.
                        let h: Option<u32> = match (c.get(i), c.get(i + 1)) {
                            (Some(a), Some(b))
                                if a.is_ascii_hexdigit() && b.is_ascii_hexdigit() =>
                            {
                                Some(a.to_digit(16).unwrap() * 16 + b.to_digit(16).unwrap())
                            }
                            _ => None,
                        };
                        let Some(h) = h else {
                            return Err(refused(
                                "`\\x` needs two hexadecimal digits (Go regexp)".into(),
                            ));
                        };
                        i += 2;
                        Node::Lit(char::from_u32(h).expect("two hex digits"))
                    }
                    '0'..='7' => {
                        // Go: `\0` takes up to two more octal digits; `\1`-`\7`
                        // are octal only when another octal digit follows
                        // (otherwise a backreference, which Go refuses).
                        if e != '0' && !c.get(i).is_some_and(|d| ('0'..='7').contains(d)) {
                            return Err(refused(format!(
                                "`\\{e}` is a backreference (Go regexp has none)"
                            )));
                        }
                        let mut v = e.to_digit(8).unwrap();
                        for _ in 0..2 {
                            match c.get(i) {
                                Some(d) if ('0'..='7').contains(d) => {
                                    v = v * 8 + d.to_digit(8).unwrap();
                                    i += 1;
                                }
                                _ => break,
                            }
                        }
                        Node::Lit(char::from_u32(v).expect("octal below 0o777"))
                    }
                    'Q' => {
                        return Err(PatternError::Unsupported(
                            "gha: GitHub accepts `\\Q` (Go regexp: literal text up to `\\E`), globdiff does not model it".into(),
                        ));
                    }
                    'p' | 'P' => {
                        // Go: a one-letter Unicode category; `{` would reach Go
                        // as `\{` (GitHub escapes it), which Go refuses.
                        if c.get(i).is_some_and(|n| "CLMNPSZ".contains(*n)) {
                            return Err(PatternError::Unsupported(
                                "gha: GitHub accepts `\\pL`-style Unicode classes (Go regexp), globdiff does not model them".into(),
                            ));
                        }
                        return Err(refused(format!(
                            "`\\{e}` needs a one-letter Unicode category (Go regexp)"
                        )));
                    }
                    e if e.is_ascii() && !e.is_ascii_alphanumeric() => Node::Lit(e),
                    e => return Err(refused(format!("`\\{e}` is not an escape Go regexp knows"))),
                };
                push(&mut items, node);
                prev = Prev::Other;
            }
            ch => {
                push(&mut items, Node::Lit(ch));
                prev = Prev::Other;
                i += 1;
            }
        }
    }
    items.push(Item {
        node: Node::Assert(Assert::End),
        q: Quant::One,
    });
    Ok(items)
}

fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
}

fn class_has(neg: bool, ranges: &[(char, char)], ch: char) -> bool {
    ranges.iter().any(|&(lo, hi)| lo <= ch && ch <= hi) != neg
}

/// One step of `node` at `pos`: the positions it can end at (consuming
/// nodes move one character; star nodes any number; assertions none).
fn step(node: &Node, s: &[char], pos: usize, out: &mut Vec<usize>) {
    match node {
        Node::Lit(ch) => {
            if s.get(pos) == Some(ch) {
                out.push(pos + 1);
            }
        }
        Node::Class { neg, ranges } => {
            if s.get(pos).is_some_and(|&ch| class_has(*neg, ranges, ch)) {
                out.push(pos + 1);
            }
        }
        Node::NotSlashStar | Node::DotStar => {
            let stop = if *node == Node::DotStar { '\n' } else { '/' };
            let mut p = pos;
            out.push(p);
            while p < s.len() && s[p] != stop {
                p += 1;
                out.push(p);
            }
        }
        Node::Assert(a) => {
            let ok = match a {
                Assert::Begin => pos == 0,
                Assert::End => pos == s.len(),
                Assert::Word => {
                    is_word(pos.checked_sub(1).and_then(|k| s.get(k))) != is_word(s.get(pos))
                }
                Assert::NotWord => {
                    is_word(pos.checked_sub(1).and_then(|k| s.get(k))) == is_word(s.get(pos))
                }
            };
            if ok {
                out.push(pos);
            }
        }
    }
}

/// Does the compiled pattern match somewhere in `s` (Go's `MatchString`)?
/// The pattern starts with `^`, so only a leading `?` (which makes `^`
/// optional) lets a match start after position 0.
fn search(items: &[Item], s: &[char]) -> bool {
    // reach[k] = positions where item k may start.
    let n = s.len();
    let mut reach: Vec<Vec<bool>> = alloc::vec![alloc::vec![false; n + 1]; items.len() + 1];
    reach[0].fill(true);
    let mut buf = Vec::new();
    for (k, it) in items.iter().enumerate() {
        // positions after one or more repetitions (for `+`)
        let mut frontier: Vec<usize> = (0..=n).filter(|&p| reach[k][p]).collect();
        if it.q == Quant::Opt {
            for &p in &frontier {
                reach[k + 1][p] = true;
            }
        }
        let mut seen = alloc::vec![false; n + 1];
        while let Some(p) = frontier.pop() {
            buf.clear();
            step(&it.node, s, p, &mut buf);
            for &q in &buf {
                reach[k + 1][q] = true;
                if it.q == Quant::Plus && !seen[q] {
                    seen[q] = true;
                    frontier.push(q);
                }
            }
        }
    }
    reach[items.len()].iter().any(|&b| b)
}

/// GitHub's reading of one pattern: whether it starts with `!`, and the
/// rest compiled (`!` alone loads; its `^$` matches no file or ref).
fn parse(pattern: &str) -> Result<(bool, Vec<Item>), PatternError> {
    if pattern.is_empty() {
        return Err(refused("empty pattern".into()));
    }
    let (neg, body) = match pattern.strip_prefix('!') {
        Some(b) => (true, b),
        None => (false, pattern),
    };
    Ok((neg, compile(body)?))
}

fn check_path(path: &str) -> Result<(), PatternError> {
    if path.is_empty() {
        return Err(PatternError::Unsupported(
            "gha: give a changed file relative to the repository root, or a branch or tag name"
                .into(),
        ));
    }
    Ok(())
}

/// One pattern alone is a one-line `paths:` (or `branches:`) list: `!x`
/// alone never includes anything.
pub fn matches(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    decide(&[pattern.to_string()], path, _o).map(|d| d.selected)
}

/// A `paths:` (or `branches:`, `tags:`) list for one changed file (or ref
/// name): the last pattern that matches decides. For `paths-ignore`, a
/// selected file is an ignored one.
pub fn decide(patterns: &[String], path: &str, _o: &Options) -> Result<Decision, PatternError> {
    let compiled = patterns
        .iter()
        .map(|p| parse(p))
        .collect::<Result<Vec<_>, _>>()?;
    check_path(path)?;
    let s: Vec<char> = path.chars().collect();
    let mut d = Decision {
        selected: false,
        by: None,
        via_parent: None,
    };
    for (k, (neg, items)) in compiled.iter().enumerate() {
        if search(items, &s) {
            d = Decision {
                selected: !neg,
                by: Some(k),
                via_parent: None,
            };
        }
    }
    Ok(d)
}

/// Whether a workflow with this filter runs for a push that changed
/// `changed` (paths) or for one ref name, the way GitHub decides it:
/// `paths`/`branches`/`tags` run when some entry is selected,
/// `paths-ignore`/`branches-ignore`/`tags-ignore` when some entry is not.
/// An empty pattern list is no filter.
pub fn triggers(patterns: &[String], ignore: bool, changed: &[&str]) -> Result<bool, PatternError> {
    if patterns.is_empty() {
        return Ok(true);
    }
    let o = Options::default();
    let mut runs = false;
    for f in changed {
        let sel = decide(patterns, f, &o)?.selected;
        runs |= sel != ignore;
    }
    Ok(runs)
}
