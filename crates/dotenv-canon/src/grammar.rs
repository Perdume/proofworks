//! The portable `.env` grammar as data, its LL(1) analysis, and a table-driven parser.
//!
//! Terminals are classes of characters ([`Class`]); every Unicode scalar value belongs to
//! exactly one class. The grammar is LL(1) over these classes ([`ll1_conflicts`] is empty,
//! which tests/grammar.rs checks), so it is unambiguous: a file in the language has exactly
//! one derivation, hence one reading of every key and value. The language accepted by
//! [`crate::parse`] is this context-free language intersected with the side conditions of
//! SPEC.md (keys are unique, `export` needs a value, the `export` keyword, no python-dotenv
//! interpolation inside single quotes, no `#` after whitespace in an inline comment, no
//! `__proto__` key).
//! [`table_parse`] parses by the LL(1) table alone and applies the side conditions to its
//! derivation; tests/grammar.rs compares it with the hand-written parser.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::canon::{is_any_space, is_control, python_interpolates};

/// Character classes: the coarsest partition the grammar needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Class {
    Lf,
    Cr,
    Sp,
    Tab,
    Hash,
    Eq,
    SQuote,
    DQuote,
    Backslash,
    Dollar,
    Backtick,
    Dot,
    Underscore,
    /// the letter `n` (the `\n` escape)
    N,
    /// ASCII letters other than `n`
    Alpha,
    Digit,
    /// U+2028 LINE SEPARATOR, U+2029 PARAGRAPH SEPARATOR
    LineSep,
    /// whitespace to some loader that is neither a control character nor a line separator
    OtherSpace,
    /// control characters other than tab, LF and CR
    Control,
    /// everything else
    Other,
}

pub const CLASSES: [Class; 20] = [
    Class::Lf,
    Class::Cr,
    Class::Sp,
    Class::Tab,
    Class::Hash,
    Class::Eq,
    Class::SQuote,
    Class::DQuote,
    Class::Backslash,
    Class::Dollar,
    Class::Backtick,
    Class::Dot,
    Class::Underscore,
    Class::N,
    Class::Alpha,
    Class::Digit,
    Class::LineSep,
    Class::OtherSpace,
    Class::Control,
    Class::Other,
];

pub fn class(c: char) -> Class {
    match c {
        '\n' => Class::Lf,
        '\r' => Class::Cr,
        ' ' => Class::Sp,
        '\t' => Class::Tab,
        '#' => Class::Hash,
        '=' => Class::Eq,
        '\'' => Class::SQuote,
        '"' => Class::DQuote,
        '\\' => Class::Backslash,
        '$' => Class::Dollar,
        '`' => Class::Backtick,
        '.' => Class::Dot,
        '_' => Class::Underscore,
        'n' => Class::N,
        c if c.is_ascii_alphabetic() => Class::Alpha,
        c if c.is_ascii_digit() => Class::Digit,
        '\u{2028}' | '\u{2029}' => Class::LineSep,
        c if is_control(c) => Class::Control,
        c if is_any_space(c) => Class::OtherSpace,
        _ => Class::Other,
    }
}

type Set = u32;

const fn set(cs: &[Class]) -> Set {
    let mut s = 0;
    let mut i = 0;
    while i < cs.len() {
        s |= 1 << cs[i] as u8;
        i += 1;
    }
    s
}

const ALL: Set = (1 << 20) - 1;
const fn minus(a: Set, cs: &[Class]) -> Set {
    a & !set(cs)
}

use Class::*;

pub const KEY_START: Set = set(&[Underscore, N, Alpha]);
pub const KEY_CHAR: Set = set(&[Underscore, N, Alpha, Digit, Dot]);
pub const BARE_FIRST: Set = set(&[Other, Eq, Dot, Underscore, N, Alpha, Digit]);
pub const BARE_CHAR: Set = BARE_FIRST | set(&[Backtick]);
pub const SQ_CHAR: Set = minus(ALL, &[SQuote, Backslash, Control, Cr]);
pub const DQ_CHAR: Set = minus(ALL, &[DQuote, Backslash, Dollar, Control, Cr]);
pub const CTEXT: Set = minus(ALL, &[Lf, Cr, Control, LineSep]);

/// What a terminal's characters are, for reading values out of a derivation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Syntax,
    Word,
    Value,
    /// the backslash of `\n` inside double quotes
    Escape,
    /// the `n` of `\n`
    EscapeN,
    Comment,
}

#[derive(Clone, Copy, Debug)]
pub enum Sym {
    T(Set, Role),
    N(Nt),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nt {
    File,
    Rest,
    Eol,
    Line,
    Ctext,
    Binding,
    Word,
    WordTail,
    B1,
    B2,
    B3,
    B4,
    ValuePart,
    Lead,
    Value,
    BareRest,
    SqBody,
    SqItem,
    DqBody,
    DqItem,
    Tail,
}

pub const NONTERMINALS: [Nt; 21] = [
    Nt::File,
    Nt::Rest,
    Nt::Eol,
    Nt::Line,
    Nt::Ctext,
    Nt::Binding,
    Nt::Word,
    Nt::WordTail,
    Nt::B1,
    Nt::B2,
    Nt::B3,
    Nt::B4,
    Nt::ValuePart,
    Nt::Lead,
    Nt::Value,
    Nt::BareRest,
    Nt::SqBody,
    Nt::SqItem,
    Nt::DqBody,
    Nt::DqItem,
    Nt::Tail,
];

const fn t(s: Set) -> Sym {
    Sym::T(s, Role::Syntax)
}
const fn tr(s: Set, r: Role) -> Sym {
    Sym::T(s, r)
}
const fn n(x: Nt) -> Sym {
    Sym::N(x)
}

/// The alternatives of a nonterminal. (Printed in SPEC.md section 2.)
pub fn rules(x: Nt) -> Vec<Vec<Sym>> {
    let sp = set(&[Sp]);
    let eq = set(&[Eq]);
    match x {
        // file = line rest ; rest = eol file / ""   (lines separated by line ends)
        Nt::File => vec![vec![n(Nt::Line), n(Nt::Rest)]],
        Nt::Rest => vec![vec![n(Nt::Eol), n(Nt::File)], vec![]],
        Nt::Eol => vec![vec![t(set(&[Lf]))], vec![t(set(&[Cr])), t(set(&[Lf]))]],
        // line = "" / "#" *ctext / binding
        Nt::Line => vec![vec![], vec![t(set(&[Hash])), n(Nt::Ctext)], vec![n(Nt::Binding)]],
        Nt::Ctext => vec![vec![], vec![tr(CTEXT, Role::Comment), n(Nt::Ctext)]],
        // binding = word b1 ; b1 = "=" value-part / SP b2 ; b2 = SP b2 / "=" value-part / word b3
        // b3 = "=" value-part / SP b4 ; b4 = SP b4 / "=" value-part
        Nt::Binding => vec![vec![n(Nt::Word), n(Nt::B1)]],
        Nt::Word => vec![vec![tr(KEY_START, Role::Word), n(Nt::WordTail)]],
        Nt::WordTail => vec![vec![], vec![tr(KEY_CHAR, Role::Word), n(Nt::WordTail)]],
        Nt::B1 => vec![vec![t(eq), n(Nt::ValuePart)], vec![t(sp), n(Nt::B2)]],
        Nt::B2 => vec![vec![t(sp), n(Nt::B2)], vec![t(eq), n(Nt::ValuePart)], vec![n(Nt::Word), n(Nt::B3)]],
        Nt::B3 => vec![vec![t(eq), n(Nt::ValuePart)], vec![t(sp), n(Nt::B4)]],
        Nt::B4 => vec![vec![t(sp), n(Nt::B4)], vec![t(eq), n(Nt::ValuePart)]],
        // value-part = "" / SP lead / value tail ; lead = SP lead / value tail
        Nt::ValuePart => vec![vec![], vec![t(sp), n(Nt::Lead)], vec![n(Nt::Value), n(Nt::Tail)]],
        Nt::Lead => vec![vec![t(sp), n(Nt::Lead)], vec![n(Nt::Value), n(Nt::Tail)]],
        // value = bare-first *bare-char / "'" sq-body / DQUOTE dq-body
        Nt::Value => vec![
            vec![tr(BARE_FIRST, Role::Value), n(Nt::BareRest)],
            vec![t(set(&[SQuote])), n(Nt::SqBody)],
            vec![t(set(&[DQuote])), n(Nt::DqBody)],
        ],
        Nt::BareRest => vec![vec![], vec![tr(BARE_CHAR, Role::Value), n(Nt::BareRest)]],
        Nt::SqBody => vec![vec![t(set(&[SQuote]))], vec![n(Nt::SqItem), n(Nt::SqBody)]],
        Nt::SqItem => {
            vec![vec![tr(SQ_CHAR, Role::Value)], vec![tr(set(&[Backslash]), Role::Value), tr(SQ_CHAR, Role::Value)]]
        }
        Nt::DqBody => vec![vec![t(set(&[DQuote]))], vec![n(Nt::DqItem), n(Nt::DqBody)]],
        Nt::DqItem => vec![
            vec![tr(DQ_CHAR, Role::Value)],
            vec![tr(set(&[Backslash]), Role::Escape), tr(set(&[N]), Role::EscapeN)],
        ],
        // tail = "" / SP "#" *ctext
        Nt::Tail => vec![vec![], vec![t(sp), t(set(&[Hash])), n(Nt::Ctext)]],
    }
}

/// Set of classes; bit 20 stands for end of input.
const END: u32 = 1 << 20;

struct Analysis {
    nullable: BTreeMap<Nt, bool>,
    first: BTreeMap<Nt, u32>,
    follow: BTreeMap<Nt, u32>,
}

fn first_of_seq(seq: &[Sym], a: &Analysis) -> (u32, bool) {
    let mut f = 0;
    for s in seq {
        match *s {
            Sym::T(set, _) => return (f | set, false),
            Sym::N(x) => {
                f |= a.first[&x];
                if !a.nullable[&x] {
                    return (f, false);
                }
            }
        }
    }
    (f, true)
}

fn analyse() -> Analysis {
    let mut a = Analysis { nullable: BTreeMap::new(), first: BTreeMap::new(), follow: BTreeMap::new() };
    for x in NONTERMINALS {
        a.nullable.insert(x, false);
        a.first.insert(x, 0);
        a.follow.insert(x, 0);
    }
    a.follow.insert(Nt::File, END);
    let mut changed = true;
    while changed {
        changed = false;
        for x in NONTERMINALS {
            for alt in rules(x) {
                let (f, nul) = first_of_seq(&alt, &a);
                let ff = a.first[&x] | f;
                if ff != a.first[&x] {
                    a.first.insert(x, ff);
                    changed = true;
                }
                if nul && !a.nullable[&x] {
                    a.nullable.insert(x, true);
                    changed = true;
                }
                // follow sets
                for (i, s) in alt.iter().enumerate() {
                    if let Sym::N(y) = *s {
                        let (f2, nul2) = first_of_seq(&alt[i + 1..], &a);
                        let mut fy = a.follow[&y] | f2;
                        if nul2 {
                            fy |= a.follow[&x];
                        }
                        if fy != a.follow[&y] {
                            a.follow.insert(y, fy);
                            changed = true;
                        }
                    }
                }
            }
        }
    }
    a
}

/// LL(1) conflicts: (nonterminal, alternative i, alternative j, overlapping lookahead set).
/// Empty means the grammar is LL(1).
pub fn ll1_conflicts() -> Vec<(Nt, usize, usize, u32)> {
    let a = analyse();
    let mut out = Vec::new();
    for x in NONTERMINALS {
        let alts = rules(x);
        let select: Vec<u32> = alts
            .iter()
            .map(|alt| {
                let (f, nul) = first_of_seq(alt, &a);
                if nul { f | a.follow[&x] } else { f }
            })
            .collect();
        let nullable_alts = alts.iter().filter(|alt| first_of_seq(alt, &a).1).count();
        for i in 0..select.len() {
            for j in i + 1..select.len() {
                let both = select[i] & select[j];
                if both != 0 {
                    out.push((x, i, j, both));
                }
            }
        }
        if nullable_alts > 1 {
            out.push((x, usize::MAX, usize::MAX, 0));
        }
    }
    out
}

/// The predict table: for each nonterminal and lookahead (class index, or 20 for end of
/// input), the alternative to use.
pub fn table() -> BTreeMap<(Nt, u8), usize> {
    let a = analyse();
    let mut tab = BTreeMap::new();
    for x in NONTERMINALS {
        for (i, alt) in rules(x).iter().enumerate() {
            let (f, nul) = first_of_seq(alt, &a);
            let sel = if nul { f | a.follow[&x] } else { f };
            for b in 0..=20u8 {
                if sel & (1 << b) != 0 {
                    tab.insert((x, b), i);
                }
            }
        }
    }
    tab
}

/// Parse by the LL(1) table, then apply the side conditions. Returns the bindings
/// (key, value) in file order, or None if the file is not in the language.
pub fn table_parse(text: &str) -> Option<Vec<(String, String)>> {
    LlParser::new().parse(text)
}

/// [`table_parse`] with the predict table built once.
pub struct LlParser {
    tab: BTreeMap<(Nt, u8), usize>,
    rules: BTreeMap<Nt, Vec<Vec<Sym>>>,
}

impl Default for LlParser {
    fn default() -> Self {
        Self::new()
    }
}

impl LlParser {
    pub fn new() -> Self {
        LlParser { tab: table(), rules: NONTERMINALS.iter().map(|&x| (x, rules(x))).collect() }
    }

    pub fn parse(&self, text: &str) -> Option<Vec<(String, String)>> {
        let tab = &self.tab;
        let chars: Vec<char> = text.chars().collect();
        let mut stack: Vec<Sym> = vec![Sym::N(Nt::File)];
        let mut pos = 0;
        // what the derivation says about one binding
        #[derive(Default)]
        struct Item {
            words: Vec<String>,
            /// a space between the first word and `=`
            spaced: bool,
            eq: bool,
            value: String,
            /// a value was written (possibly an empty quoted one)
            has_value: bool,
            squote: bool,
            comment: Vec<char>,
        }
        let mut items: Vec<Item> = Vec::new();
        let mut cur: Option<Item> = None;
        let mut prev_word = false;
        while let Some(top) = stack.pop() {
            let look = chars.get(pos).map(|&c| class(c) as u8).unwrap_or(20);
            match top {
                Sym::T(set, role) => {
                    if look == 20 || set & (1 << look) == 0 {
                        return None;
                    }
                    let c = chars[pos];
                    pos += 1;
                    if let Some(it) = cur.as_mut() {
                        match role {
                            Role::Word => {
                                if !prev_word {
                                    it.words.push(String::new());
                                }
                                it.words.last_mut()?.push(c);
                            }
                            Role::Value => {
                                it.value.push(c);
                                it.has_value = true;
                            }
                            Role::Escape => it.has_value = true,
                            Role::EscapeN => it.value.push('\n'),
                            Role::Comment => it.comment.push(c),
                            Role::Syntax => match c {
                                '=' if !it.eq => it.eq = true,
                                ' ' if !it.eq && it.words.len() == 1 => it.spaced = true,
                                '\'' => {
                                    it.squote = true;
                                    it.has_value = true;
                                }
                                '"' => it.has_value = true,
                                _ => {}
                            },
                        }
                    }
                    prev_word = role == Role::Word;
                }
                Sym::N(x) => {
                    let alt = *tab.get(&(x, look))?;
                    if x == Nt::Line {
                        if let Some(it) = cur.take() {
                            items.push(it);
                        }
                    }
                    if x == Nt::Binding {
                        cur = Some(Item::default());
                    }
                    for s in self.rules[&x][alt].iter().rev() {
                        stack.push(*s);
                    }
                }
            }
        }
        if pos != chars.len() {
            return None;
        }
        if let Some(it) = cur.take() {
            items.push(it);
        }
        // the side conditions
        let mut out: Vec<(String, String)> = Vec::new();
        for it in items {
            let (key, export) = match it.words.len() {
                1 if it.words[0] == "export" && it.spaced => return None, // `export =`
                1 => (it.words[0].clone(), false),
                2 if it.words[0] == "export" => (it.words[1].clone(), true),
                _ => return None, // a key with a space in it
            };
            if key == crate::canon::RESERVED_KEY {
                return None;
            }
            if export && !it.has_value {
                return None;
            }
            if it.squote {
                let v: Vec<char> = it.value.chars().collect();
                if python_interpolates(&v).is_some() {
                    return None;
                }
            }
            // inline comment text: no `#` right after a space, tab or no-break space
            for w in it.comment.windows(2) {
                if w[1] == '#' && matches!(w[0], ' ' | '\t' | '\u{a0}') {
                    return None;
                }
            }
            if out.iter().any(|(k, _)| *k == key) {
                return None;
            }
            out.push((key, it.value));
        }
        Some(out)
    }
}
