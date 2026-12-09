//! A small backtracking regular-expression engine, just big enough to run two upstream
//! patterns verbatim: npm dotenv's `LINE` (ECMAScript, flags `mg`) and compose-go's
//! interpolation pattern (Go RE2 syntax, leftmost-first). Writing those patterns out by hand
//! would hide exactly the corner cases this crate exists to reproduce, so they are compiled
//! from their source text instead.
//!
//! Supported: literals, `.`, `\s \S \w \W \d` and escaped punctuation, classes with ranges
//! and negation, `(...)`, `(?:...)`, `(?P<name>...)`, `(?i:...)`, `|`, the quantifiers
//! `* + ? {m} {m,} {m,n}` with lazy `?` suffixes, and `^ $`. Matching explores alternatives in
//! priority order (Perl/ECMAScript/RE2-leftmost-first semantics; without backreferences these
//! agree) with memoisation of (instruction, position) pairs, so it never recurses and a whole
//! search ([`Regex::find_from`]) runs in time linear in the input: a failed attempt leaves every
//! pair it visited known to fail from any start, so later start positions skip them. (Started
//! afresh at every position, `LINE`'s `^\s*` would re-read the rest of a run of blank lines
//! from every line of it.)

use alloc::vec;
use alloc::vec::Vec;

use super::tables::{js_is_line_terminator, js_is_space};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Flavor {
    /// ECMAScript without the `u` flag, with the `m` flag (the only way npm dotenv uses it).
    JsMultiline,
    /// Go `regexp` (RE2 syntax), no flags.
    Go,
}

#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    Space,
    NotSpace,
    Word,
    NotWord,
    Digit,
}

#[derive(Clone, Debug)]
struct Class {
    items: Vec<Item>,
    negated: bool,
}

#[derive(Clone, Debug)]
enum Inst {
    Class(Class),
    Split(usize, usize),
    Jmp(usize),
    Save(usize),
    LineStart,
    LineEnd,
    Match,
}

#[derive(Clone, Debug)]
enum Node {
    Class(Class),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat { node: alloc::boxed::Box<Node>, min: u32, max: Option<u32>, greedy: bool },
    Group(alloc::boxed::Box<Node>, Option<usize>),
    LineStart,
    LineEnd,
}

pub(crate) struct Regex {
    prog: Vec<Inst>,
    ncap: usize,
    flavor: Flavor,
}

/// Reusable matcher state; one per thread of use.
pub(crate) struct Scratch {
    visited: Vec<u64>,
    touched: Vec<usize>,
    stack: Vec<Job>,
    /// (instruction, position) pairs visited, for the linearity test
    #[cfg(test)]
    steps: usize,
}

enum Job {
    Try(usize, usize),
    Restore(usize, Option<usize>),
}

impl Scratch {
    pub(crate) fn new() -> Scratch {
        Scratch {
            visited: Vec::new(),
            touched: Vec::new(),
            stack: Vec::new(),
            #[cfg(test)]
            steps: 0,
        }
    }
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    flavor: Flavor,
    caps: usize,
}

impl Class {
    fn matches(&self, c: char, flavor: Flavor) -> bool {
        let hit = self.items.iter().any(|it| match *it {
            Item::Range(lo, hi) => lo <= c && c <= hi,
            Item::Space => is_space(c, flavor),
            Item::NotSpace => !is_space(c, flavor),
            Item::Word => c.is_ascii_alphanumeric() || c == '_',
            Item::NotWord => !(c.is_ascii_alphanumeric() || c == '_'),
            Item::Digit => c.is_ascii_digit(),
        });
        hit != self.negated
    }
}

/// Simple case-folding orbit of `c` restricted to what the compiled patterns need: ASCII
/// letters, plus the two non-ASCII members of their orbits that RE2's `(?i)` also matches
/// (U+017F LATIN SMALL LETTER LONG S ~ s, U+212A KELVIN SIGN ~ k).
fn fold_orbit(c: char) -> [Option<char>; 3] {
    match c {
        's' | 'S' | '\u{17f}' => [Some('s'), Some('S'), Some('\u{17f}')],
        'k' | 'K' | '\u{212a}' => [Some('k'), Some('K'), Some('\u{212a}')],
        'a'..='z' => [Some(c.to_ascii_uppercase()), None, None],
        'A'..='Z' => [Some(c.to_ascii_lowercase()), None, None],
        _ => [None, None, None],
    }
}

fn is_space(c: char, flavor: Flavor) -> bool {
    match flavor {
        Flavor::JsMultiline => js_is_space(c),
        // RE2 `\s` is the Perl class [\t\n\f\r ] (no \v).
        Flavor::Go => matches!(c, '\t' | '\n' | '\u{c}' | '\r' | ' '),
    }
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn alt(&mut self, fold: bool) -> Node {
        let mut alts = vec![self.cat(fold)];
        while self.eat('|') {
            alts.push(self.cat(fold));
        }
        if alts.len() == 1 { alts.pop().unwrap() } else { Node::Alt(alts) }
    }
    fn cat(&mut self, fold: bool) -> Node {
        let mut items = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let atom = self.atom(fold);
            items.push(self.quantified(atom));
        }
        Node::Cat(items)
    }
    fn quantified(&mut self, atom: Node) -> Node {
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') if self.s.get(self.i + 1).is_some_and(|c| c.is_ascii_digit()) => {
                self.i += 1;
                let min = self.number();
                let max = if self.eat(',') {
                    if self.peek() == Some('}') { None } else { Some(self.number()) }
                } else {
                    Some(min)
                };
                assert!(self.peek() == Some('}'), "re: bad counted repetition");
                (min, max)
            }
            _ => return atom,
        };
        self.i += 1;
        let greedy = !self.eat('?');
        Node::Repeat { node: alloc::boxed::Box::new(atom), min, max, greedy }
    }
    fn number(&mut self) -> u32 {
        let mut n = 0;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            n = n * 10 + d;
            self.i += 1;
        }
        n
    }
    fn atom(&mut self, fold: bool) -> Node {
        let c = self.peek().expect("re: unexpected end");
        self.i += 1;
        match c {
            '(' => {
                if self.eat('?') {
                    if self.eat(':') {
                        let n = self.alt(fold);
                        assert!(self.eat(')'));
                        Node::Group(alloc::boxed::Box::new(n), None)
                    } else if self.eat('i') {
                        assert!(self.eat(':'), "re: only (?i:...) is supported");
                        let n = self.alt(true);
                        assert!(self.eat(')'));
                        Node::Group(alloc::boxed::Box::new(n), None)
                    } else if self.eat('P') {
                        assert!(self.eat('<'));
                        while !self.eat('>') {
                            self.i += 1;
                        }
                        self.capture(fold)
                    } else {
                        panic!("re: unsupported group")
                    }
                } else {
                    self.capture(fold)
                }
            }
            '[' => self.class(fold),
            '.' => {
                let items = match self.flavor {
                    Flavor::JsMultiline => {
                        vec![Item::Range('\n', '\n'), Item::Range('\r', '\r'), Item::Range('\u{2028}', '\u{2029}')]
                    }
                    Flavor::Go => vec![Item::Range('\n', '\n')],
                };
                Node::Class(Class { items, negated: true })
            }
            '^' => Node::LineStart,
            '$' => Node::LineEnd,
            '\\' => {
                let e = self.peek().expect("re: dangling escape");
                self.i += 1;
                Node::Class(Class { items: vec![escape_item(e)], negated: false })
            }
            c => Node::Class(Class { items: vec![Item::Range(c, c)], negated: false }).fold(fold),
        }
    }
    fn capture(&mut self, fold: bool) -> Node {
        self.caps += 1;
        let idx = self.caps;
        let n = self.alt(fold);
        assert!(self.eat(')'), "re: unbalanced group");
        Node::Group(alloc::boxed::Box::new(n), Some(idx))
    }
    fn class(&mut self, fold: bool) -> Node {
        let negated = self.eat('^');
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().expect("re: unterminated class");
            if c == ']' && !first {
                self.i += 1;
                break;
            }
            first = false;
            self.i += 1;
            let lo = if c == '\\' {
                let e = self.peek().unwrap();
                self.i += 1;
                match escape_item(e) {
                    Item::Range(a, _) => a,
                    other => {
                        items.push(other);
                        continue;
                    }
                }
            } else {
                c
            };
            if self.peek() == Some('-') && self.s.get(self.i + 1).is_some_and(|&n| n != ']') {
                self.i += 1;
                let mut hi = self.peek().unwrap();
                self.i += 1;
                if hi == '\\' {
                    hi = match escape_item(self.peek().unwrap()) {
                        Item::Range(a, _) => a,
                        _ => panic!("re: bad range"),
                    };
                    self.i += 1;
                }
                items.push(Item::Range(lo, hi));
            } else {
                items.push(Item::Range(lo, lo));
            }
        }
        Node::Class(Class { items, negated }).fold(fold)
    }
}

impl Node {
    /// Under `(?i)`, mark a class as case-insensitive by expanding its ranges.
    fn fold(self, fold: bool) -> Node {
        match self {
            Node::Class(mut c) if fold => {
                let mut extra = Vec::new();
                for it in &c.items {
                    if let Item::Range(lo, hi) = *it {
                        for ch in [
                            'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r',
                            's', 't', 'u', 'v', 'w', 'x', 'y', 'z', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J',
                            'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '\u{17f}',
                            '\u{212a}',
                        ] {
                            if lo <= ch && ch <= hi {
                                for f in fold_orbit(ch).into_iter().flatten() {
                                    extra.push(Item::Range(f, f));
                                }
                            }
                        }
                    }
                }
                c.items.extend(extra);
                Node::Class(c)
            }
            other => other,
        }
    }
}

fn escape_item(e: char) -> Item {
    match e {
        's' => Item::Space,
        'S' => Item::NotSpace,
        'w' => Item::Word,
        'W' => Item::NotWord,
        'd' => Item::Digit,
        'n' => Item::Range('\n', '\n'),
        'r' => Item::Range('\r', '\r'),
        't' => Item::Range('\t', '\t'),
        c if c.is_ascii_punctuation() => Item::Range(c, c),
        _ => panic!("re: unsupported escape"),
    }
}

struct Compiler {
    prog: Vec<Inst>,
}

impl Compiler {
    fn emit(&mut self, i: Inst) -> usize {
        self.prog.push(i);
        self.prog.len() - 1
    }
    fn node(&mut self, n: &Node) {
        match n {
            Node::Class(c) => {
                self.emit(Inst::Class(c.clone()));
            }
            Node::Cat(xs) => xs.iter().for_each(|x| self.node(x)),
            Node::Alt(xs) => {
                let mut jumps = Vec::new();
                for (k, x) in xs.iter().enumerate() {
                    if k + 1 < xs.len() {
                        let split = self.emit(Inst::Split(0, 0));
                        self.node(x);
                        jumps.push(self.emit(Inst::Jmp(0)));
                        let next = self.prog.len();
                        self.prog[split] = Inst::Split(split + 1, next);
                    } else {
                        self.node(x);
                    }
                }
                let end = self.prog.len();
                for j in jumps {
                    self.prog[j] = Inst::Jmp(end);
                }
            }
            Node::Group(x, cap) => {
                if let Some(k) = cap {
                    self.emit(Inst::Save(2 * k));
                    self.node(x);
                    self.emit(Inst::Save(2 * k + 1));
                } else {
                    self.node(x);
                }
            }
            Node::LineStart => {
                self.emit(Inst::LineStart);
            }
            Node::LineEnd => {
                self.emit(Inst::LineEnd);
            }
            Node::Repeat { node, min, max, greedy } => {
                for _ in 0..*min {
                    self.node(node);
                }
                match max {
                    None => {
                        // L: split(body, out); body; jmp L
                        let split = self.emit(Inst::Split(0, 0));
                        self.node(node);
                        self.emit(Inst::Jmp(split));
                        let out = self.prog.len();
                        self.prog[split] =
                            if *greedy { Inst::Split(split + 1, out) } else { Inst::Split(out, split + 1) };
                    }
                    Some(max) => {
                        // nested optionals: (x(x(x)?)?)?
                        let mut splits = Vec::new();
                        for _ in *min..*max {
                            splits.push(self.emit(Inst::Split(0, 0)));
                            self.node(node);
                        }
                        let out = self.prog.len();
                        for s in splits {
                            self.prog[s] = if *greedy { Inst::Split(s + 1, out) } else { Inst::Split(out, s + 1) };
                        }
                    }
                }
            }
        }
    }
}

impl Regex {
    /// Compile `pattern`. Patterns are compile-time constants of this crate, so unsupported
    /// syntax is a bug and panics.
    pub(crate) fn new(pattern: &str, flavor: Flavor) -> Regex {
        let chars: Vec<char> = pattern.chars().collect();
        let mut p = Parser { s: &chars, i: 0, flavor, caps: 0 };
        let ast = p.alt(false);
        assert!(p.i == chars.len(), "re: trailing input");
        let mut c = Compiler { prog: Vec::new() };
        c.emit(Inst::Save(0));
        c.node(&ast);
        c.emit(Inst::Save(1));
        c.emit(Inst::Match);
        Regex { prog: c.prog, ncap: p.caps + 1, flavor }
    }

    /// Number of capture slots (two per group, group 0 included).
    pub(crate) fn slots(&self) -> usize {
        2 * self.ncap
    }

    fn line_start(&self, input: &[char], pos: usize) -> bool {
        pos == 0 || (self.flavor == Flavor::JsMultiline && js_is_line_terminator(input[pos - 1]))
    }
    fn line_end(&self, input: &[char], pos: usize) -> bool {
        pos == input.len() || (self.flavor == Flavor::JsMultiline && js_is_line_terminator(input[pos]))
    }

    /// Try to match starting exactly at `start`, with a fresh memo. On success `caps` holds
    /// the capture positions (in chars) of the highest-priority match. (The models search
    /// with [`Regex::find_from`]; this is the reference it is tested against.)
    #[cfg(test)]
    fn match_at(&self, input: &[char], start: usize, caps: &mut [Option<usize>], sc: &mut Scratch) -> bool {
        self.reset(input, sc);
        self.attempt(input, start, caps, sc)
    }

    /// Forget every visited pair (sized for `input`).
    fn reset(&self, input: &[char], sc: &mut Scratch) {
        let need = (self.prog.len() * (input.len() + 1)).div_ceil(64);
        if sc.visited.len() < need {
            sc.visited.resize(need, 0);
        }
        for w in sc.touched.drain(..) {
            sc.visited[w] = 0;
        }
    }

    /// One attempt at `start`, skipping pairs already marked visited. When it fails, the
    /// search has run to exhaustion, so every pair it marked cannot reach `Match`.
    fn attempt(&self, input: &[char], start: usize, caps: &mut [Option<usize>], sc: &mut Scratch) -> bool {
        let flavor = self.flavor;
        let width = input.len() + 1;
        caps.iter_mut().for_each(|c| *c = None);
        sc.stack.clear();
        sc.stack.push(Job::Try(0, start));
        while let Some(job) = sc.stack.pop() {
            let (mut pc, mut pos) = match job {
                Job::Restore(slot, v) => {
                    caps[slot] = v;
                    continue;
                }
                Job::Try(pc, pos) => (pc, pos),
            };
            loop {
                let bit = pc * width + pos;
                let (w, b) = (bit / 64, 1u64 << (bit % 64));
                if sc.visited[w] & b != 0 {
                    break;
                }
                if sc.visited[w] == 0 {
                    sc.touched.push(w);
                }
                sc.visited[w] |= b;
                #[cfg(test)]
                {
                    sc.steps += 1;
                }
                match &self.prog[pc] {
                    Inst::Class(c) => {
                        if pos < input.len() && c.matches(input[pos], flavor) {
                            pc += 1;
                            pos += 1;
                        } else {
                            break;
                        }
                    }
                    Inst::Split(a, b) => {
                        sc.stack.push(Job::Try(*b, pos));
                        pc = *a;
                    }
                    Inst::Jmp(a) => pc = *a,
                    Inst::Save(k) => {
                        if *k < caps.len() {
                            sc.stack.push(Job::Restore(*k, caps[*k]));
                            caps[*k] = Some(pos);
                        }
                        pc += 1;
                    }
                    Inst::LineStart => {
                        if self.line_start(input, pos) {
                            pc += 1
                        } else {
                            break;
                        }
                    }
                    Inst::LineEnd => {
                        if self.line_end(input, pos) {
                            pc += 1
                        } else {
                            break;
                        }
                    }
                    Inst::Match => return true,
                }
            }
        }
        false
    }

    /// Leftmost match starting at or after `from`.
    /// Whether a pair can reach `Match` does not depend on where the attempt started (captures
    /// never steer matching), so the marks of failed attempts are kept for the later ones.
    pub(crate) fn find_from(&self, input: &[char], from: usize, caps: &mut [Option<usize>], sc: &mut Scratch) -> bool {
        self.reset(input, sc);
        (from..=input.len()).any(|s| self.attempt(input, s, caps, sc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn find(p: &str, f: Flavor, s: &str) -> Option<Vec<Option<String>>> {
        let re = Regex::new(p, f);
        let input: Vec<char> = s.chars().collect();
        let mut caps = vec![None; re.slots()];
        let mut sc = Scratch::new();
        if !re.find_from(&input, 0, &mut caps, &mut sc) {
            return None;
        }
        Some(
            caps.chunks(2)
                .map(|c| match (c[0], c[1]) {
                    (Some(a), Some(b)) => Some(input[a..b].iter().collect()),
                    _ => None,
                })
                .collect(),
        )
    }

    #[test]
    fn basics() {
        let g = |p, s| find(p, Flavor::Go, s).map(|v| v[0].clone().unwrap());
        assert_eq!(g("a+?b", "xaab").as_deref(), Some("aab"));
        assert_eq!(g("(a|ab)c", "abc").as_deref(), Some("abc"));
        assert_eq!(g("x{1,2}", "xxx").as_deref(), Some("xx"));
        assert_eq!(g("x{1,2}?", "xxx").as_deref(), Some("x"));
        assert_eq!(g("[^a-c]+", "abcde").as_deref(), Some("de"));
        assert_eq!(g("(?i:[_a-z]+)", "Q\u{17f}\u{212a}!").as_deref(), Some("Q\u{17f}\u{212a}"));
        assert_eq!(g("a.c", "a\nc abc").as_deref(), Some("abc"));
        let j = find(r"(?:^|^)\s*([\w.-]+)=(.*)$", Flavor::JsMultiline, "\n\n  A.b=1\u{2028}x").unwrap();
        assert_eq!(j[1].as_deref(), Some("A.b"));
        assert_eq!(j[2].as_deref(), Some("1"));
    }

    #[test]
    fn no_blowup() {
        // (a|a)*b on a long run of a's is exponential for plain backtracking.
        let s: String = core::iter::repeat_n('a', 5000).collect();
        assert!(find("(a|a)*b", Flavor::Go, &s).is_none());
    }

    #[test]
    fn search_is_linear_and_keeps_leftmost_first() {
        // From every line of a blank run, `\s*` reaches the end of the run before failing:
        // quadratic when each start begins afresh, linear with the marks kept.
        let input: Vec<char> = core::iter::repeat_n('\n', 20_000).collect();
        let re = Regex::new(r"(?:^|^)\s*([\w.-]+)=", Flavor::JsMultiline);
        let mut caps = vec![None; re.slots()];
        let mut sc = Scratch::new();
        assert!(!re.find_from(&input, 0, &mut caps, &mut sc));
        let bound = re.prog.len() * (input.len() + 1);
        assert!(sc.steps <= bound, "{} steps for {} pairs", sc.steps, bound);
        // Keeping the marks changes no result: on random text over the characters the two
        // upstream patterns care about, find_from agrees, captures included, with a fresh
        // attempt at every start.
        let alphabet: Vec<char> = "\n \t=:#'\"`\\$\\{}-+?_aZ9.\u{2028}".chars().collect();
        let pats = [
            (Regex::new(super::super::npm::LINE, Flavor::JsMultiline), "npm"),
            (super::super::compose::compile(), "compose"),
        ];
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..20_000 {
            let len = (next() % 24) as usize;
            let input: Vec<char> = (0..len).map(|_| alphabet[(next() % alphabet.len() as u64) as usize]).collect();
            let from = (next() % (len as u64 + 1)) as usize;
            for (re, name) in &pats {
                let mut a = vec![None; re.slots()];
                let found = re.find_from(&input, from, &mut a, &mut sc);
                let mut b = vec![None; re.slots()];
                let fresh = (from..=input.len()).any(|s| re.match_at(&input, s, &mut b, &mut sc));
                assert_eq!((found, &a), (fresh, &b), "{name} on {input:?} from {from}");
            }
        }
    }
}
