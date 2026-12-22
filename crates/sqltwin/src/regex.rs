//! A small backtracking matcher for the regular expressions of `REGEXP_*`.
//!
//! It covers what Oracle and PostgreSQL share: literals, `.`, bracket lists with `[:class:]`,
//! `\d \w \s`, anchors, groups, `|`, and greedy or lazy `* + ? {m,n}`. Both servers prefer the
//! longest match where a Perl matcher takes the first alternative; when the two would differ the
//! answer is [`Fail::Unknown`], as for any syntax this module does not read.

use crate::dec::Dec;
use crate::val::{Fail, Val};

#[derive(Clone, Debug)]
enum Node {
    /// One character out of a set.
    One(Set),
    /// `^`, `$`
    Start,
    End,
    /// Alternatives, each a sequence; the group's number (0: not captured).
    Group(usize, Vec<Vec<Node>>),
    /// Node, least, most, greedy.
    Many(Box<Node>, usize, usize, bool),
}

#[derive(Clone, Debug, Default)]
struct Set {
    neg: bool,
    any: bool,
    ranges: Vec<(char, char)>,
    classes: Vec<(u8, bool)>,
}

impl Set {
    fn has(&self, c: char, ci: bool) -> bool {
        if self.any {
            return c != '\n';
        }
        let one = |c: char| {
            self.ranges.iter().any(|(a, b)| *a <= c && c <= *b)
                || self.classes.iter().any(|(k, want)| {
                    *want
                        == match k {
                            b'd' => c.is_ascii_digit(),
                            b'w' => c.is_alphanumeric() || c == '_',
                            b's' => c.is_whitespace(),
                            b'a' => c.is_alphabetic(),
                            b'n' => c.is_alphanumeric(),
                            b'u' => c.is_uppercase(),
                            b'l' => c.is_lowercase(),
                            b'p' => c.is_ascii_punctuation(),
                            b'x' => c.is_ascii_hexdigit(),
                            _ => c == ' ' || c == '\t',
                        }
                })
        };
        let hit = one(c) || ci && (c.to_lowercase().any(one) || c.to_uppercase().any(one));
        hit != self.neg
    }
}

struct Parser {
    p: Vec<char>,
    i: usize,
    groups: usize,
}

impl Parser {
    fn alts(&mut self) -> Option<Vec<Vec<Node>>> {
        let mut v = vec![Vec::new()];
        while self.i < self.p.len() {
            match self.p[self.i] {
                ')' => break,
                '|' => {
                    self.i += 1;
                    v.push(Vec::new());
                }
                _ => {
                    let n = self.piece()?;
                    v.last_mut()?.push(n);
                }
            }
        }
        Some(v)
    }

    fn number(&mut self) -> Option<usize> {
        let from = self.i;
        while self.i < self.p.len() && self.p[self.i].is_ascii_digit() {
            self.i += 1;
        }
        self.p[from..self.i].iter().collect::<String>().parse().ok()
    }

    fn piece(&mut self) -> Option<Node> {
        let mut n = self.atom()?;
        while let Some(c) = self.p.get(self.i).copied() {
            let (lo, hi) = match c {
                '*' => (0, usize::MAX),
                '+' => (1, usize::MAX),
                '?' => (0, 1),
                '{' => {
                    self.i += 1;
                    let lo = self.number()?;
                    let hi = if self.p.get(self.i) == Some(&',') {
                        self.i += 1;
                        if self.p.get(self.i) == Some(&'}') { usize::MAX } else { self.number()? }
                    } else {
                        lo
                    };
                    if self.p.get(self.i) != Some(&'}') || hi < lo {
                        return None;
                    }
                    (lo, hi)
                }
                _ => return Some(n),
            };
            self.i += 1;
            let lazy = self.p.get(self.i) == Some(&'?');
            self.i += lazy as usize;
            if matches!(n, Node::Many(..) | Node::Start | Node::End) {
                return None;
            }
            n = Node::Many(Box::new(n), lo, hi, !lazy);
        }
        Some(n)
    }

    fn escape(&mut self) -> Option<Set> {
        let c = *self.p.get(self.i)?;
        self.i += 1;
        let class = |k: u8, want: bool| Some(Set { classes: vec![(k, want)], ..Set::default() });
        match c {
            'd' => class(b'd', true),
            'D' => class(b'd', false),
            'w' => class(b'w', true),
            'W' => class(b'w', false),
            's' => class(b's', true),
            'S' => class(b's', false),
            c if !c.is_alphanumeric() => Some(Set { ranges: vec![(c, c)], ..Set::default() }),
            _ => None,
        }
    }

    fn atom(&mut self) -> Option<Node> {
        let c = self.p[self.i];
        self.i += 1;
        Some(match c {
            '.' => Node::One(Set { any: true, ..Set::default() }),
            '^' => Node::Start,
            '$' => Node::End,
            '\\' => Node::One(self.escape()?),
            '(' => {
                let mut id = 0;
                if self.p[self.i..].starts_with(&['?', ':']) {
                    self.i += 2;
                } else if self.p.get(self.i) == Some(&'?') {
                    return None;
                } else {
                    self.groups += 1;
                    id = self.groups;
                }
                let a = self.alts()?;
                if self.p.get(self.i) != Some(&')') {
                    return None;
                }
                self.i += 1;
                Node::Group(id, a)
            }
            '[' => Node::One(self.bracket()?),
            '*' | '+' | '?' | '{' => return None,
            c => Node::One(Set { ranges: vec![(c, c)], ..Set::default() }),
        })
    }

    fn bracket(&mut self) -> Option<Set> {
        let mut s = Set::default();
        if self.p.get(self.i) == Some(&'^') {
            s.neg = true;
            self.i += 1;
        }
        let mut first = true;
        loop {
            let c = *self.p.get(self.i)?;
            self.i += 1;
            if c == ']' && !first {
                return Some(s);
            }
            first = false;
            if c == '[' && self.p.get(self.i) == Some(&':') {
                let from = self.i + 1;
                let len = self.p[from..].iter().position(|c| *c == ':')?;
                let name: String = self.p[from..from + len].iter().collect();
                self.i = from + len + 2;
                s.classes.push((
                    match name.as_str() {
                        "digit" => b'd',
                        "alpha" => b'a',
                        "alnum" => b'n',
                        "space" => b's',
                        "upper" => b'u',
                        "lower" => b'l',
                        "punct" => b'p',
                        "xdigit" => b'x',
                        "blank" => b'b',
                        _ => return None,
                    },
                    true,
                ));
                continue;
            }
            if c == '\\' {
                // Oracle keeps a backslash in brackets as itself, PostgreSQL escapes.
                return None;
            }
            if self.p.get(self.i) == Some(&'-') && self.p.get(self.i + 1).is_some_and(|c| *c != ']') {
                let hi = self.p[self.i + 1];
                self.i += 2;
                if hi < c {
                    return None;
                }
                s.ranges.push((c, hi));
            } else {
                s.ranges.push((c, c));
            }
        }
    }
}

/// A compiled pattern.
struct Regex {
    alts: Vec<Vec<Node>>,
    groups: usize,
    ci: bool,
}

type Caps = Vec<Option<(usize, usize)>>;

/// What is left to match, innermost first.
enum Rest<'a> {
    Done,
    Seq(&'a [Node], &'a Rest<'a>),
    /// Close group `.0` opened at `.1`.
    Close(usize, usize, &'a Rest<'a>),
    /// More rounds of a repetition: node, done so far, least, most, greedy, start of this round.
    More(&'a Node, usize, usize, usize, bool, usize, &'a Rest<'a>),
}

impl Regex {
    fn new(p: &str, ci: bool) -> Option<Regex> {
        let mut q = Parser { p: p.chars().collect(), i: 0, groups: 0 };
        let alts = q.alts()?;
        (q.i == q.p.len()).then_some(Regex { alts, groups: q.groups, ci })
    }

    /// Match `rest` from `i`; calls `end` at every way to finish until it says stop.
    fn run(&self, s: &[char], i: usize, rest: &Rest, caps: &mut Caps, fuel: &mut u32, end: &mut dyn FnMut(usize, &Caps) -> bool) -> bool {
        if *fuel == 0 {
            return true;
        }
        *fuel -= 1;
        match rest {
            Rest::Done => end(i, caps),
            Rest::Close(id, from, next) => {
                let old = caps[*id];
                caps[*id] = Some((*from, i));
                let y = self.run(s, i, next, caps, fuel, end);
                caps[*id] = old;
                y
            }
            Rest::More(n, k, lo, hi, greedy, from, next) => {
                if *k > 0 && i == *from {
                    return self.run(s, i, next, caps, fuel, end);
                }
                let again = |me: &Self, caps: &mut Caps, fuel: &mut u32, end: &mut dyn FnMut(usize, &Caps) -> bool| {
                    *k < *hi && me.node(s, i, n, &Rest::More(n, k + 1, *lo, *hi, *greedy, i, next), caps, fuel, end)
                };
                if *k < *lo {
                    return again(self, caps, fuel, end);
                }
                if *greedy {
                    again(self, caps, fuel, end) || self.run(s, i, next, caps, fuel, end)
                } else {
                    self.run(s, i, next, caps, fuel, end) || again(self, caps, fuel, end)
                }
            }
            Rest::Seq([], next) => self.run(s, i, next, caps, fuel, end),
            Rest::Seq([n, more @ ..], next) => self.node(s, i, n, &Rest::Seq(more, next), caps, fuel, end),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn node(&self, s: &[char], i: usize, n: &Node, rest: &Rest, caps: &mut Caps, fuel: &mut u32, end: &mut dyn FnMut(usize, &Caps) -> bool) -> bool {
        match n {
            Node::One(set) => i < s.len() && set.has(s[i], self.ci) && self.run(s, i + 1, rest, caps, fuel, end),
            Node::Start => i == 0 && self.run(s, i, rest, caps, fuel, end),
            Node::End => i == s.len() && self.run(s, i, rest, caps, fuel, end),
            Node::Group(id, alts) => {
                for a in alts {
                    let close = Rest::Close(*id, i, rest);
                    if self.run(s, i, &Rest::Seq(a, &close), caps, fuel, end) {
                        return true;
                    }
                }
                false
            }
            Node::Many(n, lo, hi, greedy) => self.run(s, i, &Rest::More(n, 0, *lo, *hi, *greedy, usize::MAX, rest), caps, fuel, end),
        }
    }

    /// First match at or after `from`: `Err` when the servers' choice is not certain.
    fn find(&self, s: &[char], from: usize) -> Result<Option<(usize, usize, Caps)>, ()> {
        let mut fuel = 200_000;
        for i in from..=s.len() {
            let (mut first, mut longest): (Option<(usize, Caps)>, usize) = (None, 0);
            for a in &self.alts {
                let mut caps = vec![None; self.groups + 1];
                self.run(s, i, &Rest::Seq(a, &Rest::Done), &mut caps, &mut fuel, &mut |e, c| {
                    if first.is_none() {
                        first = Some((e, c.clone()));
                    }
                    longest = longest.max(e);
                    false
                });
            }
            if fuel == 0 {
                return Err(());
            }
            if let Some((e, c)) = first {
                return if e == longest || self.lazy() { Ok(Some((i, e, c))) } else { Err(()) };
            }
        }
        Ok(None)
    }

    fn lazy(&self) -> bool {
        fn any(v: &[Vec<Node>]) -> bool {
            v.iter().flatten().any(|n| match n {
                Node::Many(n, _, _, g) => !g || any(&[vec![(**n).clone()]]),
                Node::Group(_, a) => any(a),
                _ => false,
            })
        }
        any(&self.alts)
    }
}

const UNKNOWN: Val = Val::Err(Fail::Unknown);

fn flags(f: Option<&Val>) -> Option<(bool, bool)> {
    let f = f.and_then(|v| v.as_str()).unwrap_or("");
    f.chars().all(|c| matches!(c, 'i' | 'c' | 'g')).then(|| (f.contains('i'), f.contains('g')))
}

fn at(v: Option<&Val>, default: i64) -> Option<i64> {
    match v {
        None => Some(default),
        Some(v) => v.as_num().and_then(Dec::to_i64),
    }
}

/// `REGEXP_LIKE(s, p, flags)`
pub fn like(s: &str, p: &str, f: Option<&Val>) -> Val {
    let Some((ci, _)) = flags(f) else { return UNKNOWN };
    let Some(r) = Regex::new(p, ci) else { return UNKNOWN };
    let c: Vec<char> = s.chars().collect();
    match r.find(&c, 0) {
        Ok(m) => Val::Bool(m.is_some()),
        // Whichever match the server takes, there is one.
        Err(()) => Val::Bool(true),
    }
}

/// `REGEXP_SUBSTR(s, p, position, occurrence, flags, group)`
pub fn substr(s: &str, p: &str, pos: Option<&Val>, occ: Option<&Val>, f: Option<&Val>, group: Option<&Val>, _ora: bool) -> Val {
    let (Some((ci, _)), Some(pos), Some(occ), Some(group)) = (flags(f), at(pos, 1), at(occ, 1), at(group, 0)) else { return UNKNOWN };
    if pos < 1 || occ < 1 {
        return Val::Err(Fail::Bad);
    }
    let Some(r) = Regex::new(p, ci) else { return UNKNOWN };
    if group > r.groups as i64 {
        return Val::Null;
    }
    let c: Vec<char> = s.chars().collect();
    let mut from = pos as usize - 1;
    for k in 1.. {
        if from > c.len() {
            break;
        }
        match r.find(&c, from) {
            Err(()) => return UNKNOWN,
            Ok(None) => break,
            Ok(Some((a, e, caps))) => {
                if k == occ {
                    let (a, e) = if group > 0 { caps[group as usize].unwrap_or((0, 0)) } else { (a, e) };
                    return Val::str(&c[a..e].iter().collect::<String>());
                }
                if e == a {
                    return UNKNOWN;
                }
                from = e;
            }
        }
    }
    Val::Null
}

/// `REGEXP_REPLACE`. Oracle replaces every match unless told which; PostgreSQL the first unless `g`.
pub fn replace(s: &str, p: &str, to: &str, pos: Option<&Val>, occ: Option<&Val>, f: Option<&Val>, ora: bool) -> Val {
    let (Some((ci, all)), Some(pos), Some(occ)) = (flags(f), at(pos, 1), at(occ, if ora { 0 } else { 1 })) else { return UNKNOWN };
    let Some(r) = Regex::new(p, ci) else { return UNKNOWN };
    let occ = if !ora && all { 0 } else { occ };
    if pos < 1 || occ < 0 {
        return Val::Err(Fail::Bad);
    }
    let c: Vec<char> = s.chars().collect();
    let mut from = (pos as usize - 1).min(c.len());
    let mut o: String = c[..from].iter().collect();
    for k in 1.. {
        match r.find(&c, from) {
            Err(()) => return UNKNOWN,
            Ok(None) => break,
            Ok(Some((a, e, caps))) => {
                if e == a {
                    return UNKNOWN;
                }
                o.extend(&c[from..a]);
                if occ == 0 || k == occ {
                    let mut it = to.chars().peekable();
                    while let Some(x) = it.next() {
                        if x != '\\' {
                            o.push(x);
                            continue;
                        }
                        match it.next() {
                            Some(d) if d.is_ascii_digit() && d != '0' => {
                                if let Some(Some((a, e))) = caps.get(d as usize - '0' as usize) {
                                    o.extend(&c[*a..*e]);
                                }
                            }
                            Some('&') if !ora => o.extend(&c[a..e]),
                            Some('\\') => o.push('\\'),
                            _ => return UNKNOWN,
                        }
                    }
                } else {
                    o.extend(&c[a..e]);
                }
                from = e;
                if k == occ {
                    break;
                }
            }
        }
    }
    o.extend(&c[from..]);
    Val::str(&o)
}

/// `REGEXP_COUNT(s, p, position, flags)`
pub fn count(s: &str, p: &str, pos: Option<&Val>, f: Option<&Val>) -> Val {
    let (Some((ci, _)), Some(pos)) = (flags(f), at(pos, 1)) else { return UNKNOWN };
    let Some(r) = Regex::new(p, ci) else { return UNKNOWN };
    if pos < 1 {
        return Val::Err(Fail::Bad);
    }
    let c: Vec<char> = s.chars().collect();
    let (mut from, mut n) = (pos as usize - 1, 0);
    while from <= c.len() {
        match r.find(&c, from) {
            Err(()) => return UNKNOWN,
            Ok(None) => break,
            Ok(Some((a, e, _))) if a == e => return UNKNOWN,
            Ok(Some((_, e, _))) => {
                n += 1;
                from = e;
            }
        }
    }
    Val::int(n)
}

/// `REGEXP_INSTR(s, p, position, occurrence)`
pub fn instr(s: &str, p: &str, pos: Option<&Val>, occ: Option<&Val>) -> Val {
    let (Some(pos), Some(occ)) = (at(pos, 1), at(occ, 1)) else { return UNKNOWN };
    let Some(r) = Regex::new(p, false) else { return UNKNOWN };
    if pos < 1 || occ < 1 {
        return Val::Err(Fail::Bad);
    }
    let c: Vec<char> = s.chars().collect();
    let mut from = pos as usize - 1;
    for k in 1.. {
        if from > c.len() {
            break;
        }
        match r.find(&c, from) {
            Err(()) => return UNKNOWN,
            Ok(None) => break,
            Ok(Some((a, e, _))) => {
                if k == occ {
                    return Val::int(a as i64 + 1);
                }
                if e == a {
                    return UNKNOWN;
                }
                from = e;
            }
        }
    }
    Val::int(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let s = |v: Val| v.as_str().map(str::to_string);
        assert_eq!(s(substr("a,bb,,c", "[^,]+", None, Some(&Val::int(2)), None, None, true)).as_deref(), Some("bb"));
        assert_eq!(substr("a,b", "[^,]+", None, Some(&Val::int(3)), None, None, true), Val::Null);
        assert_eq!(s(replace("010-1234-5678", "(\\d{3})-(\\d+)-(\\d+)", "\\3.\\1", None, None, None, true)).as_deref(), Some("5678.010"));
        assert_eq!(s(replace("a1b22", "[0-9]", "", None, None, None, true)).as_deref(), Some("ab"));
        assert_eq!(s(replace("a1b22", "[0-9]", "", None, None, None, false)).as_deref(), Some("ab22"));
        assert_eq!(count("a,b,c", ",", None, None), Val::int(2));
        assert_eq!(like("abc", "^A", Some(&Val::str("i"))), Val::Bool(true));
        assert_eq!(like("가나1", "[[:digit:]]$", None), Val::Bool(true));
        assert_eq!(instr("xxab", "a|ab", None, None), UNKNOWN);
        assert_eq!(instr("xxab", "ab", None, None), Val::int(3));
    }
}
