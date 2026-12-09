//! A JavaScript (ECMAScript 2025, V8) regular expression engine for the
//! patterns glob libraries compile to.
//!
//! minimatch 9/10 and picomatch turn a glob into the source of a `RegExp`
//! and run it. To give their answers, globdiff runs the same source with
//! the same rules:
//!
//! - syntax as V8 parses it, including Annex B in non-`u` mode (`\{` and a
//!   lone `{` are literals, `\8` is `8`, `\c` without a letter is `\c`,
//!   `\1` with fewer groups is an octal escape) and the stricter `u` mode
//!   (an identity escape of a non-syntax character is an error). A source
//!   V8 rejects is an [`Error::Syntax`], which callers turn into what the
//!   library does with the exception (picomatch matches nothing, minimatch
//!   throws);
//! - the input as UTF-16 code units, or as code points with `u`, so `[^/]`
//!   matches half of an emoji without `u`;
//! - backtracking with JavaScript's quantifier rules (an optional iteration
//!   that matches the empty string fails, captures inside a quantified group
//!   are reset per iteration), lookahead, lookbehind (matched right to left),
//!   backreferences and named groups;
//! - `i` as `Canonicalize`: `toUpperCase` per code unit without `u`
//!   (keeping a non-ASCII unit that would map to ASCII), simple case folding
//!   with `u`; `\p{..}` General_Category from Unicode 17.0 (Node 22's ICU).
//!
//! Matching is bounded: a run that takes more than [`STEP_LIMIT`] steps
//! stops with [`Error::Budget`] (V8 would keep going; such patterns are the
//! catastrophic-backtracking cases the libraries document).

mod tables;

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Steps (instructions executed, counting lookaround bodies) one search may
/// take before it gives up.
pub const STEP_LIMIT: u64 = 20_000_000;
const PROGRAM_LIMIT: usize = 200_000;

/// The flags that change matching.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// `i`
    pub ignore_case: bool,
    /// `u`
    pub unicode: bool,
}

impl Flags {
    /// Parse a JavaScript flags string (`""`, `"i"`, `"u"`, `"iu"`). Other
    /// flags that do not change a yes/no answer for the patterns here (`g`,
    /// `y`, `d`) are accepted and ignored; `s`, `m`, `v` are refused.
    pub fn parse(s: &str) -> Result<Flags, Error> {
        let mut f = Flags::default();
        for c in s.chars() {
            match c {
                'i' => f.ignore_case = true,
                'u' => f.unicode = true,
                'g' | 'y' | 'd' => {}
                _ => return Err(Error::Syntax(alloc::format!("Invalid flags supplied to RegExp constructor '{s}'"))),
            }
        }
        Ok(f)
    }
}

/// Why a regular expression could not be built or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// V8 throws a `SyntaxError` for this source (the message is V8's
    /// reason, without the `/source/: ` prefix).
    Syntax(String),
    /// The source is valid but needs more than the engine's size limit
    /// (huge `{n,m}` counts).
    TooLarge,
    /// Matching took more than [`STEP_LIMIT`] steps.
    Budget,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Syntax(m) => write!(f, "invalid regular expression: {m}"),
            Error::TooLarge => f.write_str("regular expression too large"),
            Error::Budget => write!(f, "matching took more than {STEP_LIMIT} steps"),
        }
    }
}

// ---------------------------------------------------------------- syntax

#[derive(Clone, Debug)]
enum ClassItem {
    Range(u32, u32),
    Digit(bool),
    Word(bool),
    Space(bool),
    /// General_Category set (bitmask over `tables::CATS`), negated?
    Prop(u32, bool),
}

#[derive(Clone, Debug)]
struct Class {
    items: Vec<ClassItem>,
    negated: bool,
    /// Membership of the units below 128, filled in when compiling.
    ascii: u128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assert {
    Start,
    End,
    WordBoundary,
    NotWordBoundary,
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Char(u32),
    Any,
    Class(usize),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    /// Group with capture index (1-based) or none.
    Group(Box<Node>, Option<usize>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
    },
    Assert(Assert),
    Look {
        node: Box<Node>,
        behind: bool,
        negate: bool,
    },
    /// Backreference to group indices (a named reference names one group).
    Backref(usize),
}

struct Parser<'a> {
    src: &'a [u32],
    i: usize,
    flags: Flags,
    ngroups_total: usize,
    has_named: bool,
    names: Vec<(Vec<u32>, usize)>,
    group_count: usize,
    classes: Vec<Class>,
    /// Named references to resolve after the whole pattern is parsed.
    pending_named: Vec<Vec<u32>>,
}

fn syntax<T>(msg: &str) -> Result<T, Error> {
    Err(Error::Syntax(msg.to_string()))
}

fn is_syntax_char(c: u32) -> bool {
    matches!(
        char::from_u32(c),
        Some('^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|')
    )
}

fn hex_val(c: u32) -> Option<u32> {
    char::from_u32(c).and_then(|c| c.to_digit(16))
}

fn is_ascii_letter(c: u32) -> bool {
    (b'a' as u32..=b'z' as u32).contains(&c) || (b'A' as u32..=b'Z' as u32).contains(&c)
}

fn is_digit(c: u32) -> bool {
    (b'0' as u32..=b'9' as u32).contains(&c)
}

const fn ch(c: char) -> u32 {
    c as u32
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u32> {
        self.src.get(self.i).copied()
    }
    fn peek_at(&self, k: usize) -> Option<u32> {
        self.src.get(self.i + k).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c as u32) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn lookahead(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.peek_at(k) == Some(c as u32))
    }

    /// Count capturing groups and see whether any is named (V8 pre-scans).
    fn prescan(src: &[u32]) -> (usize, bool) {
        let mut n = 0;
        let mut named = false;
        let mut i = 0;
        let mut in_class = false;
        while i < src.len() {
            let c = src[i];
            if c == ch('\\') {
                i += 2;
                continue;
            }
            if in_class {
                if c == ch(']') {
                    in_class = false;
                }
            } else if c == ch('[') {
                in_class = true;
            } else if c == ch('(') {
                if src.get(i + 1) != Some(&ch('?')) {
                    n += 1;
                } else if src.get(i + 2) == Some(&ch('<'))
                    && !matches!(src.get(i + 3), Some(&x) if x == ch('=') || x == ch('!'))
                {
                    n += 1;
                    named = true;
                }
            }
            i += 1;
        }
        (n, named)
    }

    fn parse_disjunction(&mut self) -> Result<Node, Error> {
        let mut alts = vec![self.parse_alternative()?];
        while self.eat('|') {
            alts.push(self.parse_alternative()?);
        }
        Ok(if alts.len() == 1 { alts.pop().unwrap() } else { Node::Alt(alts) })
    }

    fn parse_alternative(&mut self) -> Result<Node, Error> {
        let mut terms = Vec::new();
        while let Some(c) = self.peek() {
            if c == ch('|') || c == ch(')') {
                break;
            }
            terms.push(self.parse_term()?);
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.pop().unwrap(),
            _ => Node::Seq(terms),
        })
    }

    /// Try to read `{n}`, `{n,}`, `{n,m}` at the cursor (which is on `{`).
    /// Returns (min, max, length) without consuming.
    fn brace_quantifier(&self) -> Option<(u32, Option<u32>, usize)> {
        let s = self.src;
        let mut j = self.i + 1;
        let num = |j: &mut usize| -> Option<u32> {
            let st = *j;
            let mut v: u64 = 0;
            while *j < s.len() && is_digit(s[*j]) {
                v = (v * 10 + (s[*j] - ch('0')) as u64).min(u32::MAX as u64);
                *j += 1;
            }
            if *j == st { None } else { Some(v as u32) }
        };
        let min = num(&mut j)?;
        let max;
        if s.get(j) == Some(&ch(',')) {
            j += 1;
            if s.get(j) == Some(&ch('}')) {
                max = None;
            } else {
                max = Some(num(&mut j)?);
            }
        } else {
            max = Some(min);
        }
        if s.get(j) != Some(&ch('}')) {
            return None;
        }
        Some((min, max, j + 1 - self.i))
    }

    fn parse_term(&mut self) -> Result<Node, Error> {
        let c = self.peek().unwrap();
        let u = self.flags.unicode;
        // assertions
        if c == ch('^') {
            self.i += 1;
            return Ok(Node::Assert(Assert::Start));
        }
        if c == ch('$') {
            self.i += 1;
            return Ok(Node::Assert(Assert::End));
        }
        if c == ch('\\') && self.peek_at(1) == Some(ch('b')) {
            self.i += 2;
            return Ok(Node::Assert(Assert::WordBoundary));
        }
        if c == ch('\\') && self.peek_at(1) == Some(ch('B')) {
            self.i += 2;
            return Ok(Node::Assert(Assert::NotWordBoundary));
        }
        if self.lookahead("(?=") || self.lookahead("(?!") {
            let negate = self.peek_at(2) == Some(ch('!'));
            self.i += 3;
            let body = self.parse_disjunction()?;
            if !self.eat(')') {
                return syntax("Unterminated group");
            }
            let node = Node::Look { node: Box::new(body), behind: false, negate };
            // Annex B: a lookahead is quantifiable without `u`
            if u {
                return Ok(node);
            }
            return self.parse_quantifier(node);
        }
        if self.lookahead("(?<=") || self.lookahead("(?<!") {
            let negate = self.peek_at(3) == Some(ch('!'));
            self.i += 4;
            let body = self.parse_disjunction()?;
            if !self.eat(')') {
                return syntax("Unterminated group");
            }
            return Ok(Node::Look { node: Box::new(body), behind: true, negate });
        }
        // quantifier with nothing before it
        if c == ch('*') || c == ch('+') || c == ch('?') {
            return syntax("Nothing to repeat");
        }
        if c == ch('{') {
            if u {
                return syntax("Lone quantifier brackets");
            }
            if self.brace_quantifier().is_some() {
                return syntax("Nothing to repeat");
            }
        }
        let atom = self.parse_atom()?;
        self.parse_quantifier(atom)
    }

    fn parse_quantifier(&mut self, atom: Node) -> Result<Node, Error> {
        let (min, max) = match self.peek() {
            Some(c) if c == ch('*') => {
                self.i += 1;
                (0, None)
            }
            Some(c) if c == ch('+') => {
                self.i += 1;
                (1, None)
            }
            Some(c) if c == ch('?') => {
                self.i += 1;
                (0, Some(1))
            }
            Some(c) if c == ch('{') => match self.brace_quantifier() {
                Some((min, max, len)) => {
                    if let Some(m) = max {
                        if m < min {
                            return syntax("numbers out of order in {} quantifier");
                        }
                    }
                    self.i += len;
                    (min, max)
                }
                None => {
                    if self.flags.unicode {
                        return syntax("Incomplete quantifier");
                    }
                    return Ok(atom);
                }
            },
            _ => return Ok(atom),
        };
        let greedy = !self.eat('?');
        Ok(Node::Repeat { node: Box::new(atom), min, max, greedy })
    }

    fn parse_group_name(&mut self) -> Result<Vec<u32>, Error> {
        // after `<`
        let st = self.i;
        while let Some(c) = self.peek() {
            if c == ch('>') {
                let name = self.src[st..self.i].to_vec();
                self.i += 1;
                if name.is_empty() || !valid_name(&name) {
                    return syntax("Invalid capture group name");
                }
                return Ok(name);
            }
            self.i += 1;
        }
        syntax("Invalid capture group name")
    }

    fn parse_atom(&mut self) -> Result<Node, Error> {
        let c = self.peek().unwrap();
        let u = self.flags.unicode;
        if c == ch('.') {
            self.i += 1;
            return Ok(Node::Any);
        }
        if c == ch('(') {
            self.i += 1;
            let mut index = None;
            if self.eat('?') {
                if self.eat(':') {
                } else if self.eat('<') {
                    let name = self.parse_group_name()?;
                    if self.names.iter().any(|(n, _)| *n == name) {
                        return syntax("Duplicate capture group name");
                    }
                    self.group_count += 1;
                    index = Some(self.group_count);
                    self.names.push((name, self.group_count));
                } else {
                    return syntax("Invalid group");
                }
            } else {
                self.group_count += 1;
                index = Some(self.group_count);
            }
            let body = self.parse_disjunction()?;
            if !self.eat(')') {
                return syntax("Unterminated group");
            }
            return Ok(Node::Group(Box::new(body), index));
        }
        if c == ch(')') {
            return syntax("Unmatched ')'");
        }
        if c == ch('[') {
            self.i += 1;
            return self.parse_class();
        }
        if c == ch('\\') {
            self.i += 1;
            return self.parse_atom_escape();
        }
        if u && (c == ch(']') || c == ch('}') || c == ch('{')) {
            return syntax("Lone quantifier brackets");
        }
        self.i += 1;
        Ok(Node::Char(c))
    }

    fn parse_atom_escape(&mut self) -> Result<Node, Error> {
        let u = self.flags.unicode;
        let Some(c) = self.peek() else {
            return syntax("\\ at end of pattern");
        };
        // class escapes
        if let Some(item) = self.class_escape_item(c)? {
            let id = self.classes.len();
            self.classes.push(Class { items: vec![item], negated: false, ascii: 0 });
            return Ok(Node::Class(id));
        }
        if (ch('1')..=ch('9')).contains(&c) {
            let st = self.i;
            let mut n: u64 = 0;
            while let Some(d) = self.peek().filter(|&d| is_digit(d)) {
                n = (n * 10 + (d - ch('0')) as u64).min(u32::MAX as u64);
                self.i += 1;
            }
            if (n as usize) <= self.ngroups_total {
                return Ok(Node::Backref(n as usize));
            }
            if u {
                return syntax("Invalid escape");
            }
            // Annex B: reparse as a legacy octal or identity escape
            self.i = st;
            return Ok(Node::Char(self.legacy_octal_or_identity()));
        }
        if c == ch('k') && (u || self.has_named) {
            self.i += 1;
            if !self.eat('<') {
                return syntax("Invalid named reference");
            }
            let name = self.parse_group_name().map_err(|_| Error::Syntax("Invalid named reference".into()))?;
            self.pending_named.push(name.clone());
            // resolved after parsing; store a placeholder index in the
            // high range and fix it up in `resolve_named`
            return Ok(Node::Backref(usize::MAX - (self.pending_named.len() - 1)));
        }
        let v = self.character_escape(false)?;
        match v {
            Esc::Char(x) => Ok(Node::Char(x)),
            Esc::BackslashThenC => Ok(Node::Char(ch('\\'))),
        }
    }

    /// `\8`, `\9` → the digit; otherwise up to three octal digits (≤ 0o377).
    fn legacy_octal_or_identity(&mut self) -> u32 {
        let c = self.peek().unwrap();
        if c == ch('8') || c == ch('9') {
            self.i += 1;
            return c;
        }
        let mut v = 0u32;
        let mut k = 0;
        while k < 3 {
            match self.peek() {
                Some(d) if (ch('0')..=ch('7')).contains(&d) => {
                    let nv = v * 8 + (d - ch('0'));
                    if nv > 0o377 {
                        break;
                    }
                    v = nv;
                    self.i += 1;
                    k += 1;
                }
                _ => break,
            }
        }
        v
    }

    /// `\d \D \s \S \w \W \p{..} \P{..}` at the cursor (on the letter).
    fn class_escape_item(&mut self, c: u32) -> Result<Option<ClassItem>, Error> {
        let item = match char::from_u32(c) {
            Some('d') => ClassItem::Digit(false),
            Some('D') => ClassItem::Digit(true),
            Some('s') => ClassItem::Space(false),
            Some('S') => ClassItem::Space(true),
            Some('w') => ClassItem::Word(false),
            Some('W') => ClassItem::Word(true),
            Some('p') | Some('P') if self.flags.unicode => {
                let neg = c == ch('P');
                self.i += 1;
                if !self.eat('{') {
                    return syntax("Invalid property name");
                }
                let st = self.i;
                while self.peek().is_some_and(|x| x != ch('}')) {
                    self.i += 1;
                }
                if self.peek().is_none() {
                    return syntax("Invalid property name");
                }
                let name: String = self.src[st..self.i].iter().filter_map(|&x| char::from_u32(x)).collect();
                self.i += 1;
                let mask = property_mask(&name).ok_or_else(|| Error::Syntax("Invalid property name".into()))?;
                return Ok(Some(ClassItem::Prop(mask, neg)));
            }
            _ => return Ok(None),
        };
        self.i += 1;
        Ok(Some(item))
    }

    /// CharacterEscape after `\` (cursor on the escaped char). `in_class`
    /// allows `\b` (backspace), `\-` and Annex B class control letters.
    fn character_escape(&mut self, in_class: bool) -> Result<Esc, Error> {
        let u = self.flags.unicode;
        let c = self.peek().unwrap();
        self.i += 1;
        let ok = |x: u32| Ok(Esc::Char(x));
        match char::from_u32(c) {
            Some('t') => ok(9),
            Some('n') => ok(10),
            Some('v') => ok(11),
            Some('f') => ok(12),
            Some('r') => ok(13),
            Some('b') if in_class => ok(8),
            Some('-') if in_class => ok(ch('-')),
            Some('c') => {
                if let Some(l) = self.peek() {
                    if is_ascii_letter(l) || (in_class && !u && (is_digit(l) || l == ch('_'))) {
                        self.i += 1;
                        return ok(l % 32);
                    }
                }
                if u {
                    return syntax("Invalid unicode escape");
                }
                // `\c` is a literal backslash; `c` is read again
                self.i -= 1;
                Ok(Esc::BackslashThenC)
            }
            Some('0') if !self.peek().is_some_and(is_digit) => ok(0),
            Some('0'..='7') if !u => {
                self.i -= 1;
                ok(self.legacy_octal_or_identity())
            }
            Some('8' | '9') if !u && in_class => ok(c),
            Some('x') => {
                if let (Some(a), Some(b)) = (self.peek().and_then(hex_val), self.peek_at(1).and_then(hex_val)) {
                    self.i += 2;
                    return ok(a * 16 + b);
                }
                if u {
                    return syntax("Invalid escape");
                }
                ok(c)
            }
            Some('u') => {
                if let Some(v) = self.unicode_escape()? {
                    return ok(v);
                }
                if u {
                    return syntax("Invalid Unicode escape");
                }
                ok(c)
            }
            _ => {
                if u {
                    if is_syntax_char(c) || c == ch('/') {
                        return ok(c);
                    }
                    return syntax("Invalid escape");
                }
                if c == ch('k') && self.has_named {
                    return syntax("Invalid named reference");
                }
                ok(c)
            }
        }
    }

    /// After `\u`: `XXXX` (a surrogate pair with `u`) or `{X..}` with `u`.
    fn unicode_escape(&mut self) -> Result<Option<u32>, Error> {
        let u = self.flags.unicode;
        let four = |p: &Self, at: usize| -> Option<u32> {
            let mut v = 0;
            for k in 0..4 {
                v = v * 16 + hex_val(p.src.get(at + k).copied()?)?;
            }
            Some(v)
        };
        if let Some(v) = four(self, self.i) {
            self.i += 4;
            if u && (0xD800..0xDC00).contains(&v) && self.lookahead("\\u") {
                if let Some(lo) = four(self, self.i + 2) {
                    if (0xDC00..0xE000).contains(&lo) {
                        self.i += 6;
                        return Ok(Some(0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00)));
                    }
                }
            }
            return Ok(Some(v));
        }
        if u && self.peek() == Some(ch('{')) {
            let mut j = self.i + 1;
            let mut v: u64 = 0;
            while let Some(d) = self.src.get(j).copied().and_then(hex_val) {
                v = v * 16 + d as u64;
                if v > 0x10FFFF {
                    return syntax("Invalid Unicode escape");
                }
                j += 1;
            }
            if j > self.i + 1 && self.src.get(j) == Some(&ch('}')) {
                self.i = j + 1;
                return Ok(Some(v as u32));
            }
            return syntax("Invalid Unicode escape");
        }
        Ok(None)
    }

    fn parse_class(&mut self) -> Result<Node, Error> {
        let u = self.flags.unicode;
        let negated = self.eat('^');
        let mut items = Vec::new();
        loop {
            let Some(c) = self.peek() else {
                return syntax("Unterminated character class");
            };
            if c == ch(']') {
                self.i += 1;
                break;
            }
            let a = self.class_atom()?;
            if self.peek() == Some(ch('-')) && self.peek_at(1).is_some_and(|x| x != ch(']')) {
                self.i += 1;
                let b = self.class_atom()?;
                match (&a, &b) {
                    (ClassAtom::Char(x), ClassAtom::Char(y)) => {
                        if x > y {
                            return syntax("Range out of order in character class");
                        }
                        items.push(ClassItem::Range(*x, *y));
                    }
                    _ => {
                        if u {
                            return syntax("Invalid character class");
                        }
                        a.push_to(&mut items);
                        items.push(ClassItem::Range(ch('-'), ch('-')));
                        b.push_to(&mut items);
                    }
                }
                continue;
            }
            a.push_to(&mut items);
        }
        let id = self.classes.len();
        self.classes.push(Class { items, negated, ascii: 0 });
        Ok(Node::Class(id))
    }

    fn class_atom(&mut self) -> Result<ClassAtom, Error> {
        let u = self.flags.unicode;
        let c = self.peek().unwrap();
        if c != ch('\\') {
            self.i += 1;
            return Ok(ClassAtom::Char(c));
        }
        self.i += 1;
        let Some(e) = self.peek() else {
            return syntax("\\ at end of pattern");
        };
        if let Some(item) = self.class_escape_item(e)? {
            return Ok(ClassAtom::Set(item));
        }
        if is_digit(e) && e != ch('0') && u {
            return syntax("Invalid class escape");
        }
        if (ch('1')..=ch('7')).contains(&e) && !u {
            return Ok(ClassAtom::Char(self.legacy_octal_or_identity()));
        }
        if e == ch('k') && !u {
            // `\k` in a class is an identity escape even with named groups
            self.i += 1;
            return Ok(ClassAtom::Char(e));
        }
        match self.character_escape(true)? {
            Esc::Char(x) => Ok(ClassAtom::Char(x)),
            Esc::BackslashThenC => Ok(ClassAtom::Char(ch('\\'))),
        }
    }
}

enum Esc {
    Char(u32),
    /// Annex B `\c` not followed by a control letter: `\` then `c` again.
    BackslashThenC,
}

enum ClassAtom {
    Char(u32),
    Set(ClassItem),
}

impl ClassAtom {
    fn push_to(&self, items: &mut Vec<ClassItem>) {
        match self {
            ClassAtom::Char(c) => items.push(ClassItem::Range(*c, *c)),
            ClassAtom::Set(s) => items.push(s.clone()),
        }
    }
}

fn valid_name(name: &[u32]) -> bool {
    name.iter().enumerate().all(|(k, &c)| match char::from_u32(c) {
        Some(x) if x == '$' || x == '_' => true,
        Some(x) if k == 0 => x.is_alphabetic(),
        Some(x) => x.is_alphanumeric(),
        None => false,
    })
}

fn cat_index(name: &str) -> Option<usize> {
    tables::CATS.iter().position(|&c| c == name)
}

/// `\p{..}` value → bitmask over `tables::CATS`.
fn property_mask(name: &str) -> Option<u32> {
    let value = name
        .strip_prefix("General_Category=")
        .or_else(|| name.strip_prefix("gc="))
        .unwrap_or(name);
    let group = |cats: &[&str]| cats.iter().map(|c| 1u32 << cat_index(c).unwrap()).fold(0, |a, b| a | b);
    let long: &[(&str, &str)] = &[
        ("Letter", "L"),
        ("Cased_Letter", "LC"),
        ("Uppercase_Letter", "Lu"),
        ("Lowercase_Letter", "Ll"),
        ("Titlecase_Letter", "Lt"),
        ("Modifier_Letter", "Lm"),
        ("Other_Letter", "Lo"),
        ("Mark", "M"),
        ("Combining_Mark", "M"),
        ("Nonspacing_Mark", "Mn"),
        ("Spacing_Mark", "Mc"),
        ("Enclosing_Mark", "Me"),
        ("Number", "N"),
        ("Decimal_Number", "Nd"),
        ("digit", "Nd"),
        ("Letter_Number", "Nl"),
        ("Other_Number", "No"),
        ("Punctuation", "P"),
        ("punct", "P"),
        ("Connector_Punctuation", "Pc"),
        ("Dash_Punctuation", "Pd"),
        ("Open_Punctuation", "Ps"),
        ("Close_Punctuation", "Pe"),
        ("Initial_Punctuation", "Pi"),
        ("Final_Punctuation", "Pf"),
        ("Other_Punctuation", "Po"),
        ("Symbol", "S"),
        ("Math_Symbol", "Sm"),
        ("Currency_Symbol", "Sc"),
        ("Modifier_Symbol", "Sk"),
        ("Other_Symbol", "So"),
        ("Separator", "Z"),
        ("Space_Separator", "Zs"),
        ("Line_Separator", "Zl"),
        ("Paragraph_Separator", "Zp"),
        ("Other", "C"),
        ("Control", "Cc"),
        ("cntrl", "Cc"),
        ("Format", "Cf"),
        ("Surrogate", "Cs"),
        ("Private_Use", "Co"),
        ("Unassigned", "Cn"),
    ];
    let short = long.iter().find(|(l, _)| *l == value).map_or(value, |(_, s)| *s);
    Some(match short {
        "L" => group(&["Lu", "Ll", "Lt", "Lm", "Lo"]),
        "LC" => group(&["Lu", "Ll", "Lt"]),
        "M" => group(&["Mn", "Mc", "Me"]),
        "N" => group(&["Nd", "Nl", "No"]),
        "P" => group(&["Pc", "Pd", "Ps", "Pe", "Pi", "Pf", "Po"]),
        "S" => group(&["Sm", "Sc", "Sk", "So"]),
        "Z" => group(&["Zs", "Zl", "Zp"]),
        "C" => group(&["Cc", "Cf", "Cs", "Co", "Cn"]),
        s => 1u32 << cat_index(s)?,
    })
}

fn general_category(c: u32) -> usize {
    let i = tables::GC_STARTS.partition_point(|&s| s <= c);
    tables::GC_CATS[i - 1] as usize
}

// ---------------------------------------------------------------- program

#[derive(Clone, Debug)]
enum Inst {
    /// `c` is already canonicalized.
    Char { c: u32, back: bool },
    Any { back: bool },
    Class { id: usize, back: bool },
    Split(usize, usize),
    Jmp(usize),
    Save(usize),
    Assert(Assert),
    Look { next: usize, negate: bool },
    Backref { group: usize, back: bool },
    Mark(usize),
    Progress(usize),
    ClearCaps(usize, usize),
    /// A forward alternation that tries only the branches that can start
    /// with the next unit (see [`Dispatch`]).
    Dispatch(usize),
    Match,
}

/// The branches of an alternation, in source order, that can match at a
/// position whose next unit canonicalizes to a key. A branch whose first
/// unit is not known (it may match empty, or starts with a class too large
/// to list, an assertion, a lookaround or a backreference) is in every list.
/// Trying only those branches, in the same order, gives the same result as
/// trying them all: the others fail on their first unit.
#[derive(Clone, Debug)]
struct Dispatch {
    keys: Vec<(u32, Vec<usize>)>,
    other: Vec<usize>,
}

/// A compiled regular expression.
#[derive(Clone, Debug)]
pub struct Regex {
    prog: Vec<Inst>,
    classes: Vec<Class>,
    ncap: usize,
    nreg: usize,
    flags: Flags,
    anchored_start: bool,
    dispatch: Vec<Dispatch>,
}

struct Compiler<'a> {
    prog: Vec<Inst>,
    nreg: usize,
    flags: Flags,
    classes: &'a [Class],
    dispatch: Vec<Dispatch>,
}

/// Alternations with fewer branches keep the plain chain of splits.
const DISPATCH_MIN_BRANCHES: usize = 4;
/// Classes with more members than this are not listed as first units.
const DISPATCH_CLASS_MAX: u32 = 512;

fn cap_range(n: &Node, lo: &mut usize, hi: &mut usize) {
    match n {
        Node::Group(b, idx) => {
            if let Some(i) = idx {
                *lo = (*lo).min(*i);
                *hi = (*hi).max(*i + 1);
            }
            cap_range(b, lo, hi);
        }
        Node::Seq(v) | Node::Alt(v) => v.iter().for_each(|x| cap_range(x, lo, hi)),
        Node::Repeat { node, .. } | Node::Look { node, .. } => cap_range(node, lo, hi),
        _ => {}
    }
}

impl Compiler<'_> {
    /// The canonical units a forward match of `n` can start with, or `None`
    /// when `n` may match empty or its first unit is not listed.
    fn first_units(&self, n: &Node) -> Option<Vec<u32>> {
        match n {
            Node::Char(c) => Some(vec![canonicalize(*c, self.flags)]),
            Node::Class(id) => {
                let cls = &self.classes[*id];
                if cls.negated {
                    return None;
                }
                let mut size = 0u32;
                let mut out = Vec::new();
                for it in &cls.items {
                    let ClassItem::Range(a, b) = *it else { return None };
                    size = size.saturating_add(b - a + 1);
                    if size > DISPATCH_CLASS_MAX {
                        return None;
                    }
                    out.extend((a..=b).map(|x| canonicalize(x, self.flags)));
                }
                // A unit matches the class only if one of its case variants
                // with the same canonical value is a member, so its own
                // canonical value is among the members' (`class_has`).
                Some(out)
            }
            Node::Seq(v) => v.iter().find(|x| !matches!(x, Node::Empty)).and_then(|x| self.first_units(x)),
            Node::Group(b, _) => self.first_units(b),
            Node::Alt(v) => {
                let mut out = Vec::new();
                for x in v {
                    out.extend(self.first_units(x)?);
                }
                Some(out)
            }
            Node::Repeat { node, min, .. } if *min >= 1 => self.first_units(node),
            _ => None,
        }
    }

    fn compile_dispatch(&mut self, v: &[Node]) -> Result<bool, Error> {
        let firsts: Vec<Option<Vec<u32>>> = v.iter().map(|x| self.first_units(x)).collect();
        if v.len() < DISPATCH_MIN_BRANCHES || firsts.iter().all(Option::is_none) {
            return Ok(false);
        }
        // Reserve the slot now: the branches may hold alternations of their own.
        let id = self.dispatch.len();
        self.dispatch.push(Dispatch { keys: Vec::new(), other: Vec::new() });
        self.emit(Inst::Dispatch(id))?;
        let mut starts = Vec::new();
        let mut jumps = Vec::new();
        for x in v {
            starts.push(self.prog.len());
            self.compile(x, false)?;
            jumps.push(self.emit(Inst::Jmp(0))?);
        }
        let end = self.prog.len();
        for j in jumps {
            self.prog[j] = Inst::Jmp(end);
        }
        let mut keys: Vec<u32> = firsts.iter().flatten().flatten().copied().collect();
        keys.sort_unstable();
        keys.dedup();
        let keys = keys
            .into_iter()
            .map(|k| {
                let list = (0..v.len())
                    .filter(|&b| firsts[b].as_ref().is_none_or(|f| f.contains(&k)))
                    .map(|b| starts[b])
                    .collect();
                (k, list)
            })
            .collect();
        let other = (0..v.len()).filter(|&b| firsts[b].is_none()).map(|b| starts[b]).collect();
        self.dispatch[id] = Dispatch { keys, other };
        Ok(true)
    }

    fn emit(&mut self, i: Inst) -> Result<usize, Error> {
        if self.prog.len() >= PROGRAM_LIMIT {
            return Err(Error::TooLarge);
        }
        self.prog.push(i);
        Ok(self.prog.len() - 1)
    }

    fn compile(&mut self, n: &Node, back: bool) -> Result<(), Error> {
        match n {
            Node::Empty => {}
            Node::Char(c) => {
                self.emit(Inst::Char { c: canonicalize(*c, self.flags), back })?;
            }
            Node::Any => {
                self.emit(Inst::Any { back })?;
            }
            Node::Class(id) => {
                self.emit(Inst::Class { id: *id, back })?;
            }
            Node::Seq(v) => {
                if back {
                    for x in v.iter().rev() {
                        self.compile(x, back)?;
                    }
                } else {
                    for x in v {
                        self.compile(x, back)?;
                    }
                }
            }
            Node::Alt(v) => {
                if !back && self.compile_dispatch(v)? {
                    return Ok(());
                }
                let mut jumps = Vec::new();
                for (k, x) in v.iter().enumerate() {
                    if k + 1 < v.len() {
                        let split = self.emit(Inst::Split(0, 0))?;
                        self.compile(x, back)?;
                        jumps.push(self.emit(Inst::Jmp(0))?);
                        let next = self.prog.len();
                        self.prog[split] = Inst::Split(split + 1, next);
                    } else {
                        self.compile(x, back)?;
                    }
                }
                let end = self.prog.len();
                for j in jumps {
                    self.prog[j] = Inst::Jmp(end);
                }
            }
            Node::Group(b, idx) => match idx {
                Some(i) => {
                    let (open, close) = if back { (2 * i + 1, 2 * i) } else { (2 * i, 2 * i + 1) };
                    self.emit(Inst::Save(open))?;
                    self.compile(b, back)?;
                    self.emit(Inst::Save(close))?;
                }
                None => self.compile(b, back)?,
            },
            Node::Assert(a) => {
                self.emit(Inst::Assert(*a))?;
            }
            Node::Look { node, behind, negate } => {
                let at = self.emit(Inst::Look { next: 0, negate: *negate })?;
                self.compile(node, *behind)?;
                self.emit(Inst::Match)?;
                let next = self.prog.len();
                self.prog[at] = Inst::Look { next, negate: *negate };
            }
            Node::Backref(g) => {
                self.emit(Inst::Backref { group: *g, back })?;
            }
            Node::Repeat { node, min, max, greedy } => {
                let (mut lo, mut hi) = (usize::MAX, 0);
                cap_range(node, &mut lo, &mut hi);
                let clear = lo < hi;
                let min = *min as usize;
                if min > PROGRAM_LIMIT {
                    return Err(Error::TooLarge);
                }
                for _ in 0..min {
                    if clear {
                        self.emit(Inst::ClearCaps(lo, hi))?;
                    }
                    self.compile(node, back)?;
                }
                match max {
                    None => {
                        let reg = self.nreg;
                        self.nreg += 1;
                        let split = self.emit(Inst::Split(0, 0))?;
                        self.emit(Inst::Mark(reg))?;
                        if clear {
                            self.emit(Inst::ClearCaps(lo, hi))?;
                        }
                        self.compile(node, back)?;
                        self.emit(Inst::Progress(reg))?;
                        self.emit(Inst::Jmp(split))?;
                        let exit = self.prog.len();
                        self.prog[split] = if *greedy { Inst::Split(split + 1, exit) } else { Inst::Split(exit, split + 1) };
                    }
                    Some(m) => {
                        let opt = (*m as usize).saturating_sub(min);
                        if opt > PROGRAM_LIMIT {
                            return Err(Error::TooLarge);
                        }
                        let mut splits = Vec::new();
                        for _ in 0..opt {
                            let reg = self.nreg;
                            self.nreg += 1;
                            splits.push(self.emit(Inst::Split(0, 0))?);
                            self.emit(Inst::Mark(reg))?;
                            if clear {
                                self.emit(Inst::ClearCaps(lo, hi))?;
                            }
                            self.compile(node, back)?;
                            self.emit(Inst::Progress(reg))?;
                        }
                        let exit = self.prog.len();
                        for s in splits {
                            self.prog[s] = if *greedy { Inst::Split(s + 1, exit) } else { Inst::Split(exit, s + 1) };
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn resolve_named(n: &mut Node, pending: &[Vec<u32>], names: &[(Vec<u32>, usize)]) -> Result<(), Error> {
    match n {
        Node::Backref(g) if *g > usize::MAX - pending.len().max(1) && !pending.is_empty() => {
            let k = usize::MAX - *g;
            let name = &pending[k];
            match names.iter().find(|(nm, _)| nm == name) {
                Some((_, i)) => *g = *i,
                None => return syntax("Invalid named capture referenced"),
            }
        }
        Node::Group(b, _) => resolve_named(b, pending, names)?,
        Node::Seq(v) | Node::Alt(v) => {
            for x in v {
                resolve_named(x, pending, names)?;
            }
        }
        Node::Repeat { node, .. } | Node::Look { node, .. } => resolve_named(node, pending, names)?,
        _ => {}
    }
    Ok(())
}

/// The source as the units V8 parses: UTF-16 code units, or code points
/// with `u`.
pub fn units(s: &str, unicode: bool) -> Vec<u32> {
    if unicode {
        s.chars().map(|c| c as u32).collect()
    } else {
        s.encode_utf16().map(|c| c as u32).collect()
    }
}

/// A JavaScript string (UTF-16, possibly with lone surrogates) as the units
/// V8 reads: code units, or code points with `u` (a lone surrogate stays a
/// unit of its own).
pub fn units16(s: &[u16], unicode: bool) -> Vec<u32> {
    if !unicode {
        return s.iter().map(|&c| c as u32).collect();
    }
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i] as u32;
        if (0xD800..0xDC00).contains(&c) {
            if let Some(&lo) = s.get(i + 1) {
                if (0xDC00..0xE000).contains(&(lo as u32)) {
                    out.push(0x10000 + ((c - 0xD800) << 10) + (lo as u32 - 0xDC00));
                    i += 2;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

impl Regex {
    /// `new RegExp(source, flags)`.
    pub fn new(source: &str, flags: Flags) -> Result<Regex, Error> {
        Self::from_units(&units(source, flags.unicode), flags)
    }

    /// `new RegExp(source, flags)` for a source held as a JavaScript string.
    pub fn from_utf16(source: &[u16], flags: Flags) -> Result<Regex, Error> {
        Self::from_units(&units16(source, flags.unicode), flags)
    }

    fn from_units(src: &[u32], flags: Flags) -> Result<Regex, Error> {
        let src = src.to_vec();
        let (ngroups_total, has_named) = Parser::prescan(&src);
        let mut p = Parser {
            src: &src,
            i: 0,
            flags,
            ngroups_total,
            has_named,
            names: Vec::new(),
            group_count: 0,
            classes: Vec::new(),
            pending_named: Vec::new(),
        };
        let mut ast = p.parse_disjunction()?;
        if p.i < src.len() {
            // only `)` stops a top-level disjunction early
            return syntax("Unmatched ')'");
        }
        if !p.pending_named.is_empty() {
            let pending = core::mem::take(&mut p.pending_named);
            resolve_named(&mut ast, &pending, &p.names)?;
        }
        let ncap = p.group_count + 1;
        let classes = p.classes;
        let mut c = Compiler { prog: Vec::new(), nreg: 0, flags, classes: &classes, dispatch: Vec::new() };
        c.emit(Inst::Save(0))?;
        c.compile(&ast, false)?;
        c.emit(Inst::Save(1))?;
        c.emit(Inst::Match)?;
        let (prog, nreg, dispatch) = (c.prog, c.nreg, c.dispatch);
        let anchored_start = starts_anchored(&ast);
        let mut re = Regex { prog, classes, ncap, nreg, flags, anchored_start, dispatch };
        for id in 0..re.classes.len() {
            let ascii = (0..128u32).filter(|&c| re.class_has_slow(id, c)).fold(0u128, |m, c| m | 1 << c);
            re.classes[id].ascii = ascii;
        }
        Ok(re)
    }

    /// `regex.test(input)` (no `g`/`y`): is there a match anywhere?
    pub fn test(&self, input: &str) -> Result<bool, Error> {
        self.test_units(&units(input, self.flags.unicode))
    }

    /// [`test`](Self::test) for a JavaScript string.
    pub fn test_utf16(&self, input: &[u16]) -> Result<bool, Error> {
        self.test_units(&units16(input, self.flags.unicode))
    }

    /// `regex.exec(input)` with `lastIndex = start`, as a `g` or `y`-less
    /// search from `start`: the first match that begins at or after `start`
    /// in `text` (the units of [`units`] or [`units16`]). The result holds
    /// two entries per group, group 0 (the whole match) first: start and
    /// end unit offsets, `usize::MAX` for a group that did not take part.
    /// The step budget applies to each call.
    pub fn exec_units(&self, text: &[u32], start: usize) -> Result<Option<Vec<usize>>, Error> {
        let mut budget = STEP_LIMIT;
        // A pattern that starts with `^` (no `m` flag) can only match at 0.
        let last = if self.anchored_start { 0 } else { text.len() };
        let mut caps = vec![usize::MAX; 2 * self.ncap];
        let mut regs = vec![usize::MAX; self.nreg];
        for at in start..=last {
            caps.iter_mut().for_each(|c| *c = usize::MAX);
            regs.iter_mut().for_each(|r| *r = usize::MAX);
            if self.run(0, at, text, &mut caps, &mut regs, &mut budget)? {
                return Ok(Some(caps));
            }
        }
        Ok(None)
    }

    /// Number of capture groups, group 0 included.
    pub fn captures_len(&self) -> usize {
        self.ncap
    }

    fn test_units(&self, text: &[u32]) -> Result<bool, Error> {
        let text = text.to_vec();
        let mut budget = STEP_LIMIT;
        let last = if self.anchored_start { 0 } else { text.len() };
        for start in 0..=last {
            let mut caps = vec![usize::MAX; 2 * self.ncap];
            let mut regs = vec![usize::MAX; self.nreg];
            if self.run(0, start, &text, &mut caps, &mut regs, &mut budget)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn canon(&self, c: u32) -> u32 {
        canonicalize(c, self.flags)
    }

    fn is_word(&self, c: u32) -> bool {
        is_word_char(c) || (self.flags.unicode && self.flags.ignore_case && (c == 0x17F || c == 0x212A))
    }

    fn class_has(&self, id: usize, c: u32) -> bool {
        if c < 128 {
            return self.classes[id].ascii & (1 << c) != 0;
        }
        if !uncased(c) {
            return self.class_has_slow(id, c);
        }
        let cls = &self.classes[id];
        self.items_have(&cls.items, c) != cls.negated
    }

    fn class_has_slow(&self, id: usize, c: u32) -> bool {
        let cls = &self.classes[id];
        let hit = if self.flags.ignore_case {
            let cc = self.canon(c);
            case_variants(c, self.flags)
                .into_iter()
                .flatten()
                .any(|x| self.canon(x) == cc && self.items_have(&cls.items, x))
        } else {
            self.items_have(&cls.items, c)
        };
        hit != cls.negated
    }

    fn items_have(&self, items: &[ClassItem], c: u32) -> bool {
        items.iter().any(|it| match *it {
            ClassItem::Range(a, b) => a <= c && c <= b,
            ClassItem::Digit(neg) => is_digit(c) != neg,
            ClassItem::Word(neg) => self.is_word(c) != neg,
            ClassItem::Space(neg) => is_space(c) != neg,
            ClassItem::Prop(mask, neg) => {
                let hit = c <= 0x10FFFF && mask & (1 << general_category(c)) != 0;
                hit != neg
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        pc0: usize,
        pos0: usize,
        text: &[u32],
        caps: &mut [usize],
        regs: &mut [usize],
        budget: &mut u64,
    ) -> Result<bool, Error> {
        enum Frame {
            Alt(usize, usize),
            Cap(usize, usize),
            Reg(usize, usize),
        }
        let mut stack: Vec<Frame> = Vec::new();
        let (mut pc, mut pos) = (pc0, pos0);
        let n = text.len();
        loop {
            if *budget == 0 {
                return Err(Error::Budget);
            }
            *budget -= 1;
            let mut ok = true;
            match &self.prog[pc] {
                Inst::Match => return Ok(true),
                Inst::Char { c, back } => {
                    let at = if *back { pos.checked_sub(1) } else { Some(pos).filter(|&p| p < n) };
                    match at {
                        Some(p) if (if self.flags.ignore_case { self.canon(text[p]) == *c } else { text[p] == *c }) => {
                            pos = if *back { p } else { p + 1 };
                            pc += 1;
                        }
                        _ => ok = false,
                    }
                }
                Inst::Any { back } => {
                    let at = if *back { pos.checked_sub(1) } else { Some(pos).filter(|&p| p < n) };
                    match at {
                        Some(p) if !is_line_terminator(text[p]) => {
                            pos = if *back { p } else { p + 1 };
                            pc += 1;
                        }
                        _ => ok = false,
                    }
                }
                Inst::Class { id, back } => {
                    let at = if *back { pos.checked_sub(1) } else { Some(pos).filter(|&p| p < n) };
                    match at {
                        Some(p) if self.class_has(*id, text[p]) => {
                            pos = if *back { p } else { p + 1 };
                            pc += 1;
                        }
                        _ => ok = false,
                    }
                }
                Inst::Split(a, b) => {
                    stack.push(Frame::Alt(*b, pos));
                    pc = *a;
                }
                Inst::Jmp(a) => pc = *a,
                Inst::Save(s) => {
                    stack.push(Frame::Cap(*s, caps[*s]));
                    caps[*s] = pos;
                    pc += 1;
                }
                Inst::Assert(a) => {
                    ok = match a {
                        Assert::Start => pos == 0,
                        Assert::End => pos == n,
                        Assert::WordBoundary | Assert::NotWordBoundary => {
                            let before = pos > 0 && self.is_word(text[pos - 1]);
                            let after = pos < n && self.is_word(text[pos]);
                            (before != after) == (*a == Assert::WordBoundary)
                        }
                    };
                    pc += 1;
                }
                Inst::Look { next, negate } => {
                    let mut caps2 = caps.to_vec();
                    let mut regs2 = regs.to_vec();
                    let matched = self.run(pc + 1, pos, text, &mut caps2, &mut regs2, budget)?;
                    if matched == *negate {
                        ok = false;
                    } else {
                        if !negate {
                            for (s, v) in caps2.iter().enumerate() {
                                if caps[s] != *v {
                                    stack.push(Frame::Cap(s, caps[s]));
                                    caps[s] = *v;
                                }
                            }
                        }
                        pc = *next;
                    }
                }
                Inst::Backref { group, back } => {
                    let (s, e) = (caps[2 * group], caps[2 * group + 1]);
                    if s == usize::MAX || e == usize::MAX || e < s {
                        pc += 1;
                    } else {
                        let len = e - s;
                        let eq = |a: u32, b: u32| if self.flags.ignore_case { self.canon(a) == self.canon(b) } else { a == b };
                        if *back {
                            if pos >= len && (0..len).all(|k| eq(text[s + k], text[pos - len + k])) {
                                pos -= len;
                                pc += 1;
                            } else {
                                ok = false;
                            }
                        } else if pos + len <= n && (0..len).all(|k| eq(text[s + k], text[pos + k])) {
                            pos += len;
                            pc += 1;
                        } else {
                            ok = false;
                        }
                    }
                }
                Inst::Mark(r) => {
                    stack.push(Frame::Reg(*r, regs[*r]));
                    regs[*r] = pos;
                    pc += 1;
                }
                Inst::Progress(r) => {
                    if regs[*r] == pos {
                        ok = false;
                    } else {
                        pc += 1;
                    }
                }
                Inst::Dispatch(id) => {
                    let d = &self.dispatch[*id];
                    let list = match text.get(pos) {
                        Some(&u) => {
                            let k = self.canon(u);
                            match d.keys.binary_search_by_key(&k, |e| e.0) {
                                Ok(i) => &d.keys[i].1,
                                Err(_) => &d.other,
                            }
                        }
                        None => &d.other,
                    };
                    match list.split_first() {
                        Some((first, rest)) => {
                            for &b in rest.iter().rev() {
                                stack.push(Frame::Alt(b, pos));
                            }
                            pc = *first;
                        }
                        None => ok = false,
                    }
                }
                Inst::ClearCaps(lo, hi) => {
                    for s in 2 * lo..2 * hi {
                        if caps[s] != usize::MAX {
                            stack.push(Frame::Cap(s, caps[s]));
                            caps[s] = usize::MAX;
                        }
                    }
                    pc += 1;
                }
            }
            if ok {
                continue;
            }
            loop {
                match stack.pop() {
                    None => return Ok(false),
                    Some(Frame::Alt(p, q)) => {
                        pc = p;
                        pos = q;
                        break;
                    }
                    Some(Frame::Cap(s, v)) => caps[s] = v,
                    Some(Frame::Reg(r, v)) => regs[r] = v,
                }
            }
        }
    }
}

fn starts_anchored(n: &Node) -> bool {
    match n {
        Node::Assert(Assert::Start) => true,
        Node::Seq(v) => v.first().is_some_and(starts_anchored),
        Node::Group(b, _) => starts_anchored(b),
        Node::Alt(v) => v.iter().all(starts_anchored),
        _ => false,
    }
}

fn is_line_terminator(c: u32) -> bool {
    matches!(c, 0x0A | 0x0D | 0x2028 | 0x2029)
}

fn is_word_char(c: u32) -> bool {
    is_digit(c) || is_ascii_letter(c) || c == ch('_')
}

fn is_space(c: u32) -> bool {
    matches!(
        c,
        0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

fn single(mut it: impl Iterator<Item = char>) -> Option<char> {
    let a = it.next()?;
    if it.next().is_some() { None } else { Some(a) }
}

/// Code points without case mappings or case folding (Hangul, kana, CJK
/// ideographs, surrogate code units), so that they are their own only case
/// variant and canonicalize to themselves.
fn uncased(c: u32) -> bool {
    matches!(c, 0x1100..=0x11FF | 0x3040..=0x30FF | 0x3130..=0x318F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7A3 | 0xD800..=0xDFFF)
}

/// ECMAScript `Canonicalize(rer, ch)`.
pub fn canonicalize(c: u32, flags: Flags) -> u32 {
    if !flags.ignore_case || uncased(c) {
        return c;
    }
    if flags.unicode {
        let i = tables::FOLD.partition_point(|&(f, _)| f < c);
        return match tables::FOLD.get(i) {
            Some(&(f, t)) if f == c => t,
            _ => c,
        };
    }
    if c < 128 {
        return (c as u8).to_ascii_uppercase() as u32;
    }
    let Some(x) = char::from_u32(c) else {
        return c; // a lone surrogate code unit
    };
    match single(x.to_uppercase()) {
        Some(u) if (u as u32) <= 0xFFFF => {
            if (u as u32) < 128 {
                c
            } else {
                u as u32
            }
        }
        _ => c,
    }
}

/// Characters that may canonicalize to the same value as `c`.
fn case_variants(c: u32, flags: Flags) -> [Option<u32>; 6] {
    let mut out = [Some(c), None, None, None, None, None];
    if let Some(x) = char::from_u32(c) {
        let lower = single(x.to_lowercase());
        let upper = single(x.to_uppercase());
        out[1] = lower.map(|l| l as u32);
        out[2] = upper.map(|u| u as u32);
        out[3] = upper.and_then(|u| single(u.to_lowercase())).map(|l| l as u32);
        out[4] = lower.and_then(|l| single(l.to_uppercase())).map(|u| u as u32);
    }
    out[5] = Some(canonicalize(c, flags));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(src: &str, flags: &str, input: &str) -> Result<bool, Error> {
        Regex::new(src, Flags::parse(flags).unwrap())?.test(input)
    }

    #[test]
    fn uncased_units_are_their_own_case_variants() {
        for c in (0..0x11_0000u32).filter(|&c| uncased(c)) {
            for flags in [
                Flags { ignore_case: true, ..Flags::default() },
                Flags { ignore_case: true, unicode: true },
            ] {
                let i = tables::FOLD.partition_point(|&(f, _)| f < c);
                assert!(tables::FOLD.get(i).is_none_or(|&(f, _)| f != c), "{c:x} folds");
                assert!(case_variants(c, flags).iter().all(|v| v.is_none_or(|v| v == c)), "{c:x} has variants");
            }
        }
    }

    #[test]
    fn dispatch_keeps_branch_order_and_captures() {
        let re = Regex::new("(?:ab|a(c)|[a-c]d|x|(?=a)a.|e?f)(.)", Flags::parse("i").unwrap()).unwrap();
        assert!(!re.dispatch.is_empty());
        let run = |s: &str| re.exec_units(&units(s, false), 0).unwrap();
        assert_eq!(run("ABz"), Some(vec![0, 3, usize::MAX, usize::MAX, 2, 3]));
        assert_eq!(run("acz"), Some(vec![0, 3, 1, 2, 2, 3]));
        assert_eq!(run("Bdz"), Some(vec![0, 3, usize::MAX, usize::MAX, 2, 3]));
        assert_eq!(run("aez"), Some(vec![0, 3, usize::MAX, usize::MAX, 2, 3]));
        assert_eq!(run("fz"), Some(vec![0, 2, usize::MAX, usize::MAX, 1, 2]));
        assert_eq!(run("zzx"), None);
        assert_eq!(run("zzxq"), Some(vec![2, 4, usize::MAX, usize::MAX, 3, 4]));
        // An alternation inside a branch gets its own table.
        let re = Regex::new("(?:a(?:b|c|d|e)|f|g|h|(?:i|j|k|l)m)", Flags::default()).unwrap();
        assert_eq!(re.dispatch.len(), 3);
        for (s, m) in [("ae", true), ("ax", false), ("h", true), ("km", true), ("k", false)] {
            assert_eq!(re.exec_units(&units(s, false), 0).unwrap().is_some(), m, "{s}");
        }
    }

    #[test]
    fn basics() {
        assert_eq!(t("^(?:a[^/]*?b)$", "", "axxb"), Ok(true));
        assert_eq!(t("^(?:a[^/]*?b)$", "", "ax/xb"), Ok(false));
        assert_eq!(t("^(?!\\.)(?=.)[^/]*?\\.js$", "", ".a.js"), Ok(false));
        assert_eq!(t("^(?!\\.)(?=.)[^/]*?\\.js$", "", "a.js"), Ok(true));
        assert_eq!(t("^[^/]$", "", "😀"), Ok(false));
        assert_eq!(t("^[^/][^/]$", "", "😀"), Ok(true));
        assert_eq!(t("^[^/]$", "u", "😀"), Ok(true));
        assert_eq!(t("^A$", "i", "a"), Ok(true));
        assert_eq!(t("^[a-c]$", "i", "B"), Ok(true));
        assert_eq!(t("^(a)\\1$", "", "aa"), Ok(true));
        assert_eq!(t("^\\1(a)$", "", "a"), Ok(true));
        assert_eq!(t("^(?<=a)b", "", "ab"), Ok(false));
        assert_eq!(t("(?<=a)b", "", "ab"), Ok(true));
        assert_eq!(t("(?<!a)b", "", "ab"), Ok(false));
        assert_eq!(t("^(?:a|)*$", "", "aaa"), Ok(true));
        assert_eq!(t("^a{2,3}$", "", "aaaa"), Ok(false));
        assert_eq!(t("^a{2,3}$", "", "aaa"), Ok(true));
        assert_eq!(t("^a{,3}$", "", "a{,3}"), Ok(true));
        assert_eq!(t("^\\p{L}$", "u", "é"), Ok(true));
        assert_eq!(t("^[\\p{L}\\p{Nl}]$", "u", "1"), Ok(false));
        assert_eq!(t("^\\12$", "", "\n"), Ok(true));
        assert_eq!(t("^\\8$", "", "8"), Ok(true));
        assert_eq!(t("^\\c1$", "", "\\c1"), Ok(true));
        assert_eq!(t("^[\\c1]$", "", "\u{11}"), Ok(true));
        assert_eq!(t("^[\\w-a]$", "", "-"), Ok(true));
        assert_eq!(t("^\\k$", "", "k"), Ok(true));
        assert_eq!(t("^(?<n>a)\\k<n>$", "", "aa"), Ok(true));
        assert_eq!(t("^\\u0041$", "", "A"), Ok(true));
        assert_eq!(t("^\\u{41}$", "u", "A"), Ok(true));
        assert_eq!(t("^\\u{41}$", "", "u{41}"), Ok(false));
        assert_eq!(t("^\\u{2}$", "", "uu"), Ok(true));
        assert_eq!(t("^\\x4$", "", "x4"), Ok(true));
        assert_eq!(t("^(?=a)*a$", "", "a"), Ok(true));
        assert_eq!(t("\\bfoo\\b", "", "a foo b"), Ok(true));
        assert_eq!(t("^.$", "", "\n"), Ok(false));
        assert_eq!(t("^[^]$", "", "\n"), Ok(true));
        assert_eq!(t("^[]$", "", ""), Ok(false));
        assert_eq!(t("^\\ſ$", "i", "S"), Ok(false));
        assert_eq!(t("^ſ$", "iu", "s"), Ok(true));
        assert_eq!(t("^ſ$", "i", "s"), Ok(false));
        assert_eq!(t("^K$", "iu", "\u{212A}"), Ok(true));
    }

    #[test]
    fn syntax_errors() {
        for (src, flags) in [
            ("*", ""),
            ("a**", ""),
            ("(", ""),
            (")", ""),
            ("[", ""),
            ("a{2,1}", ""),
            ("\\#", "u"),
            ("\\-", "u"),
            ("{", "u"),
            ("}", "u"),
            ("]", "u"),
            ("(?<a>x)(?<a>y)", ""),
            ("\\k<b>(?<a>x)", ""),
            ("[z-a]", ""),
            ("[\\w-a]", "u"),
            ("^*", ""),
            ("\\b+", ""),
            ("(?<=a)*", ""),
            ("(?=a)*", "u"),
            ("(?x)", ""),
            ("a{1}{2}", ""),
            ("\\", ""),
            ("\\p{Foo}", "u"),
            ("\\1", "u"),
            ("\\c", "u"),
            ("\\x4", "u"),
        ] {
            assert!(matches!(Regex::new(src, Flags::parse(flags).unwrap()), Err(Error::Syntax(_))), "{src} /{flags}");
        }
        for (src, flags) in [("{", ""), ("}", ""), ("]", ""), ("a{", ""), ("a{1", ""), ("\\-", ""), ("\\#", ""), ("\\p", "")] {
            assert!(Regex::new(src, Flags::parse(flags).unwrap()).is_ok(), "{src} /{flags}");
        }
    }

    #[test]
    fn budget() {
        let r = Regex::new("^(a*)*b$", Flags::default()).unwrap();
        assert_eq!(r.test(&"a".repeat(40)), Err(Error::Budget));
    }
}
