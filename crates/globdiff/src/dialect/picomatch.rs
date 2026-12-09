//! picomatch, ported from its JavaScript source (`lib/parse.js`,
//! `lib/picomatch.js`, `lib/utils.js`, `lib/constants.js`) for the three
//! versions in use:
//!
//! - **4.0.7**: the current release (tinyglobby, Vite, chokidar users);
//! - **4.0.3**: the copy npm 10 bundles, before the repeated-extglob
//!   (ReDoS) rewrite of 4.0.4 and the `test(/utils/**)` end rule;
//! - **2.3.2**: what micromatch 4 (fast-glob 3, Jest, anymatch) resolves to.
//!
//! The glob becomes the source of a JavaScript regular expression exactly
//! as picomatch builds it (same tokens, same backtracking rebuild, same
//! `slice(0, -0)` quirks), and [`crate::jsre`] runs it. POSIX paths only
//! (`windows: false`, picomatch's default on Linux and macOS).

use crate::js::{self, JsStr, at, cat, eq, includes, is, repeat, slice, slice_from, slice_neg, u, w};
use crate::jsre::{self, Flags, Regex};
use alloc::string::String;
use alloc::vec::Vec;

/// Which picomatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V2_3_2,
    V4_0_3,
    V4_0_7,
}

/// The options globdiff exposes (the rest keep picomatch's defaults).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opts {
    pub dot: bool,
    pub nocase: bool,
    /// `matchBase` / `basename`
    pub match_base: bool,
    /// `posix: true`: `[!` opens a negated class
    pub posix: bool,
}

const DOT_LITERAL: &str = "\\.";
const SLASH_LITERAL: &str = "\\/";
const PLUS_LITERAL: &str = "\\+";
const ONE_CHAR: &str = "(?=.)";
const QMARK: &str = "[^/]";
const DOTS_SLASH: &str = "\\.{1,2}(?:\\/|$)";
const NO_DOT: &str = "(?!\\.)";
const NO_DOTS: &str = "(?!(?:^|\\/)\\.{1,2}(?:\\/|$))";
const NO_DOT_SLASH: &str = "(?!\\.{0,1}(?:\\/|$))";
const NO_DOTS_SLASH: &str = "(?!\\.{1,2}(?:\\/|$))";
const QMARK_NO_DOT: &str = "[^.\\/]";
const STAR: &str = "[^/]*?";
const START_ANCHOR: &str = "(?:^|\\/)";
const MAX_LENGTH: usize = 1024 * 64;

fn posix_class(name: &[u16]) -> Option<&'static str> {
    Some(match js::to_string(name).as_str() {
        "alnum" => "a-zA-Z0-9",
        "alpha" => "a-zA-Z",
        "ascii" => "\\x00-\\x7F",
        "blank" => " \\t",
        "cntrl" => "\\x00-\\x1F\\x7F",
        "digit" => "0-9",
        "graph" => "\\x21-\\x7E",
        "lower" => "a-z",
        "print" => "\\x20-\\x7E ",
        "punct" => "\\-!\"#$%&'()\\*+,./:;<=>?@[\\]^_`{|}~",
        "space" => " \\t\\r\\n\\v\\f",
        "upper" => "A-Z",
        "word" => "A-Za-z0-9_",
        "xdigit" => "A-Fa-f0-9",
        _ => return None,
    })
}

/// Object.prototype members: picomatch 4.0.3's POSIX class table is a plain
/// object, so `[[:constructor:]]` finds a function there and pastes its
/// string form (V8's `Function.prototype.toString`) into the class.
const PROTO_KEYS: &[&str] = &[
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];

/// What `pre + POSIX_REGEX_SOURCE[name]` pastes for an Object.prototype
/// member in picomatch 4.0.3 (node 22 / V8).
fn proto_source(name: &str) -> Option<String> {
    match name {
        "__proto__" => Some("[object Object]".into()),
        "constructor" => Some("function Object() { [native code] }".into()),
        n if PROTO_KEYS.contains(&n) => Some(alloc::format!("function {n}() {{ [native code] }}")),
        _ => None,
    }
}

/// Why picomatch throws (or globdiff cannot answer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// picomatch throws this message.
    Throws(String),
    /// The case is outside what the port models.
    Unsupported(String),
}

fn regex_special(c: u16) -> bool {
    matches!(char::from_u32(c as u32), Some('-' | '*' | '+' | '?' | '.' | '^' | '$' | '{' | '}' | '(' | '|' | ')' | '[' | ']'))
}

/// `utils.escapeRegex`
fn escape_regex(s: &[u16]) -> JsStr {
    let mut o = Vec::with_capacity(s.len() * 2);
    for &c in s {
        if regex_special(c) {
            o.push(u('\\'));
        }
        o.push(c);
    }
    o
}

/// `utils.hasRegexChars`
fn has_regex_chars(s: &[u16]) -> bool {
    s.iter().any(|&c| regex_special(c))
}

/// `utils.escapeLast`
fn escape_last(input: &[u16], c: u16, last: Option<isize>) -> JsStr {
    let Some(idx) = js::last_index_of(input, c, last) else {
        return input.to_vec();
    };
    if idx >= 1 && input[idx - 1] == u('\\') {
        return escape_last(input, c, Some(idx as isize - 1));
    }
    cat(&[&input[..idx], &w("\\"), &input[idx..]])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum T {
    Bos,
    Text,
    Paren,
    Bracket,
    Brace,
    Comma,
    Slash,
    Dot,
    Dots,
    Qmark,
    Negate,
    Plus,
    Star,
    At,
    Globstar,
    MaybeSlash,
}

#[derive(Clone, Debug)]
struct Tok {
    ty: T,
    value: JsStr,
    output: Option<JsStr>,
    prev: Option<usize>,
    star: bool,
    posix: bool,
    extglob: bool,
    dots: bool,
    comma: bool,
    output_index: usize,
    tokens_index: usize,
}

impl Tok {
    fn new(ty: T, value: JsStr, output: Option<JsStr>) -> Tok {
        Tok {
            ty,
            value,
            output,
            prev: None,
            star: false,
            posix: false,
            extglob: false,
            dots: false,
            comma: false,
            output_index: 0,
            tokens_index: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct Ext {
    ty: T,
    close: JsStr,
    inner: JsStr,
    parens: i32,
    output: JsStr,
    start_index: isize,
    tokens_index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Parens,
    Braces,
    Brackets,
}

/// The parse result picomatch's `makeRe` uses.
struct Parsed {
    output: JsStr,
    negated: bool,
}

struct Parser<'a> {
    v: Version,
    opts: &'a Opts,
    fastpaths: bool,
    input: JsStr,
    len: usize,
    index: isize,
    start: isize,
    output: JsStr,
    negated: bool,
    backtrack: bool,
    brackets: i32,
    braces: i32,
    parens: i32,
    quotes: i32,
    arena: Vec<Tok>,
    tokens: Vec<usize>,
    prev: usize,
    extglobs: Vec<Ext>,
    braces_stack: Vec<usize>,
    stack: Vec<Kind>,
    star: JsStr,
}

fn globstar(dot: bool) -> JsStr {
    w(&alloc::format!("(?:(?:(?!{START_ANCHOR}{}).)*?)", if dot { DOTS_SLASH } else { DOT_LITERAL }))
}

impl<'a> Parser<'a> {
    fn eos(&self) -> bool {
        self.index == self.len as isize - 1
    }
    fn peek(&self, n: isize) -> Option<u16> {
        let i = self.index + n;
        if i < 0 { None } else { at(&self.input, i as usize) }
    }
    fn peek_is(&self, n: isize, c: char) -> bool {
        self.peek(n) == Some(u(c))
    }
    fn advance(&mut self) -> JsStr {
        self.index += 1;
        match at(&self.input, self.index as usize) {
            Some(c) => alloc::vec![c],
            None => Vec::new(),
        }
    }
    fn remaining(&self) -> JsStr {
        slice_from(&self.input, (self.index + 1) as usize)
    }
    fn append(&mut self, output: Option<&[u16]>, value: &[u16]) {
        match output {
            Some(o) => self.output.extend_from_slice(o),
            None => self.output.extend_from_slice(value),
        }
    }
    fn increment(&mut self, k: Kind) {
        match k {
            Kind::Parens => self.parens += 1,
            Kind::Braces => self.braces += 1,
            Kind::Brackets => self.brackets += 1,
        }
        self.stack.push(k);
    }
    fn decrement(&mut self, k: Kind) {
        match k {
            Kind::Parens => self.parens -= 1,
            Kind::Braces => self.braces -= 1,
            Kind::Brackets => self.brackets -= 1,
        }
        self.stack.pop();
    }
    fn tok(&self, i: usize) -> &Tok {
        &self.arena[i]
    }
    fn out_of(&self, i: usize) -> JsStr {
        let t = &self.arena[i];
        t.output.clone().unwrap_or_else(|| t.value.clone())
    }
    /// `x.output += s` with JavaScript's `undefined + s`.
    fn output_add(&mut self, i: usize, s: &[u16]) {
        let t = &mut self.arena[i];
        let mut o = t.output.take().unwrap_or_else(|| w("undefined"));
        o.extend_from_slice(s);
        t.output = Some(o);
    }

    fn push(&mut self, mut tok: Tok) -> usize {
        let p = self.prev;
        if self.arena[p].ty == T::Globstar {
            let is_brace = self.braces > 0 && (tok.ty == T::Comma || tok.ty == T::Brace);
            let is_extglob = tok.extglob || (!self.extglobs.is_empty() && tok.ty == T::Paren);
            if tok.ty != T::Slash && tok.ty != T::Paren && !is_brace && !is_extglob {
                let plen = self.out_of(p).len();
                self.output = slice_neg(&self.output, plen);
                let star = self.star.clone();
                let t = &mut self.arena[p];
                t.ty = T::Star;
                t.value = w("*");
                t.output = Some(star.clone());
                self.output.extend_from_slice(&star);
            }
        }
        if !self.extglobs.is_empty() && tok.ty != T::Paren {
            let v = tok.value.clone();
            self.extglobs.last_mut().unwrap().inner.extend_from_slice(&v);
        }
        if !tok.value.is_empty() || tok.output.as_ref().is_some_and(|o| !o.is_empty()) {
            let (o, v) = (tok.output.clone(), tok.value.clone());
            self.append(o.as_deref(), &v);
        }
        if self.arena[p].ty == T::Text && tok.ty == T::Text {
            let t = &mut self.arena[p];
            if self.v == Version::V2_3_2 {
                t.value.extend_from_slice(&tok.value);
                let mut o = t.output.take().filter(|o| !o.is_empty()).unwrap_or_default();
                o.extend_from_slice(&tok.value);
                t.output = Some(o);
            } else {
                let mut o = t.output.clone().filter(|o| !o.is_empty()).unwrap_or_else(|| t.value.clone());
                o.extend_from_slice(&tok.value);
                t.output = Some(o);
                t.value.extend_from_slice(&tok.value);
            }
            return p;
        }
        tok.prev = Some(p);
        self.arena.push(tok);
        let id = self.arena.len() - 1;
        self.tokens.push(id);
        self.prev = id;
        id
    }

    fn extglob_open(&mut self, ty: T, value: u16) {
        let close = match value {
            0x21 => cat(&[&w("))"), &w(STAR), &w(")")]), // '!'
            0x3F => w(")?"),
            0x2B => w(")+"),
            0x2A => w(")*"),
            _ => w(")"),
        };
        let open = if value == u('!') { w("(?:(?!(?:") } else { w("(?:") };
        let ext = Ext {
            ty,
            close,
            inner: Vec::new(),
            parens: self.parens,
            output: self.output.clone(),
            start_index: self.index,
            tokens_index: self.tokens.len(),
        };
        self.increment(Kind::Parens);
        let first = if self.output.is_empty() { w(ONE_CHAR) } else { Vec::new() };
        self.push(Tok::new(ty, alloc::vec![value], Some(first)));
        let paren_value = self.advance();
        let mut t = Tok::new(T::Paren, paren_value, Some(open));
        t.extglob = true;
        self.push(t);
        self.extglobs.push(ext);
    }

    fn extglob_close(&mut self, mut token: Ext, value: JsStr) -> Result<(), Fail> {
        if self.v != Version::V4_0_3 {
            let si = token.start_index as usize;
            let literal = slice(&self.input, si, (self.index + 1) as usize);
            let body = slice(&self.input, si + 2, self.index as usize);
            let analysis = analyze_repeated_extglob(&body, self.v);
            if (token.ty == T::Plus || token.ty == T::Star) && analysis.risky {
                let safe = analysis.safe_output.map(|s| {
                    let mut o = if token.output.is_empty() { w(ONE_CHAR) } else { Vec::new() };
                    o.extend_from_slice(&s);
                    o
                });
                let open = self.tokens[token.tokens_index];
                let open_out = match safe {
                    Some(s) if !s.is_empty() => s,
                    _ => escape_regex(&literal),
                };
                {
                    let t = &mut self.arena[open];
                    t.ty = T::Text;
                    t.value = literal;
                    t.output = Some(open_out.clone());
                }
                for k in token.tokens_index + 1..self.tokens.len() {
                    let id = self.tokens[k];
                    self.arena[id].value = Vec::new();
                    self.arena[id].output = Some(Vec::new());
                }
                self.output = cat(&[&token.output, &open_out]);
                self.backtrack = true;
                let mut t = Tok::new(T::Paren, value, Some(Vec::new()));
                t.extglob = true;
                self.push(t);
                self.decrement(Kind::Parens);
                return Ok(());
            }
        }
        let mut output = token.close.clone();
        if token.ty == T::Negate {
            let mut extglob_star = self.star.clone();
            if token.inner.len() > 1 && includes(&token.inner, '/') {
                extglob_star = globstar(self.opts.dot);
            }
            let rem = self.remaining();
            if extglob_star != self.star || self.eos() || (!rem.is_empty() && rem.iter().all(|&c| c == u(')'))) {
                output = cat(&[&w(")$))"), &extglob_star]);
                token.close = output.clone();
            }
            if includes(&token.inner, '*') && !rem.is_empty() && is(&rem, 0, '.') && rem.len() > 1 && rem[1..].iter().all(|&c| c != u('\\') && c != u('/') && c != u('.')) {
                let sub = Parser::run(self.v, self.opts, &rem, false)?;
                output = cat(&[&w(")"), &sub.output, &w(")"), &extglob_star, &w(")")]);
                token.close = output.clone();
            }
        }
        let mut t = Tok::new(T::Paren, value, Some(output));
        t.extglob = true;
        self.push(t);
        self.decrement(Kind::Parens);
        Ok(())
    }

    fn negate(&mut self) -> bool {
        let mut count = 1;
        while self.peek_is(1, '!') && (!self.peek_is(2, '(') || self.peek_is(3, '?')) {
            self.advance();
            self.start += 1;
            count += 1;
        }
        if count % 2 == 0 {
            return false;
        }
        self.negated = true;
        self.start += 1;
        true
    }

    /// `parse(input, options)`; `fastpaths` false is the `{ fastpaths: false }`
    /// of the recursive call in `extglobClose`.
    fn run(v: Version, opts: &Opts, input0: &[u16], fastpaths: bool) -> Result<Parsed, Fail> {
        let mut input = replacements(input0).unwrap_or_else(|| input0.to_vec());
        if input.len() > MAX_LENGTH {
            return Err(Fail::Throws(alloc::format!(
                "Input length: {}, exceeds maximum allowed length: {MAX_LENGTH}",
                input.len()
            )));
        }
        let star = w(STAR);
        let bos = Tok::new(T::Bos, Vec::new(), Some(Vec::new()));
        // utils.removePrefix
        if js::starts_with(&input, "./") {
            input = input[2..].to_vec();
        }
        let len = input.len();
        let mut p = Parser {
            v,
            opts,
            fastpaths,
            input,
            len,
            index: -1,
            start: 0,
            output: Vec::new(),
            negated: false,
            backtrack: false,
            brackets: 0,
            braces: 0,
            parens: 0,
            quotes: 0,
            arena: alloc::vec![bos],
            tokens: alloc::vec![0],
            prev: 0,
            extglobs: Vec::new(),
            braces_stack: Vec::new(),
            stack: Vec::new(),
            star,
        };
        if let Some(out) = p.fast_path() {
            return Ok(Parsed { output: out, negated: false });
        }
        p.tokenize()?;
        Ok(Parsed { output: p.output, negated: p.negated })
    }

    /// The fast path at the top of `parse` (no `*`/`!` start, no
    /// `/()[]{}"`): a regex replace over runs of non-word characters.
    fn fast_path(&self) -> Option<JsStr> {
        if !self.fastpaths {
            return None;
        }
        let s = &self.input;
        if s.first().is_some_and(|&c| c == u('*') || c == u('!'))
            || s.iter().any(|&c| matches!(char::from_u32(c as u32), Some('/' | '(' | ')' | '[' | ']' | '{' | '}' | '"')))
        {
            return None;
        }
        let qmark_no_dot = if self.opts.dot { QMARK } else { QMARK_NO_DOT };
        let mut out = Vec::new();
        let mut backslashes = false;
        let mut i = 0;
        // REGEX_SPECIAL_CHARS_BACKREF = /(\\?)((\W)(\3*))/g
        while i < s.len() {
            let c = s[i];
            let (esc, first_at) = if c == u('\\') && i + 1 < s.len() && !js::is_word(s[i + 1]) {
                (true, i + 1)
            } else if !js::is_word(c) {
                (false, i)
            } else {
                out.push(c);
                i += 1;
                continue;
            };
            let first = s[first_at];
            let mut end = first_at + 1;
            while end < s.len() && s[end] == first {
                end += 1;
            }
            let m = &s[i..end];
            let chars_len = end - first_at;
            let rest_len = chars_len - 1;
            let esc_s: &[u16] = if esc { &s[i..i + 1] } else { &[] };
            let index = i;
            let rep: JsStr = if first == u('\\') {
                backslashes = true;
                m.to_vec()
            } else if first == u('?') {
                if esc {
                    cat(&[esc_s, &[first], &repeat(&w(QMARK), rest_len)])
                } else if index == 0 {
                    cat(&[&w(qmark_no_dot), &repeat(&w(QMARK), rest_len)])
                } else {
                    repeat(&w(QMARK), chars_len)
                }
            } else if first == u('.') {
                repeat(&w(DOT_LITERAL), chars_len)
            } else if first == u('*') {
                if esc {
                    cat(&[esc_s, &[first], if rest_len > 0 { &self.star } else { &[] }])
                } else {
                    self.star.clone()
                }
            } else if esc {
                m.to_vec()
            } else {
                cat(&[&w("\\"), m])
            };
            out.extend_from_slice(&rep);
            i = end;
        }
        if backslashes {
            let mut o = Vec::with_capacity(out.len());
            let mut k = 0;
            while k < out.len() {
                if out[k] == u('\\') {
                    let st = k;
                    while k < out.len() && out[k] == u('\\') {
                        k += 1;
                    }
                    if (k - st) % 2 == 0 {
                        o.extend_from_slice(&w("\\\\"));
                    } else {
                        o.push(u('\\'));
                    }
                } else {
                    o.push(out[k]);
                    k += 1;
                }
            }
            out = o;
        }
        Some(cat(&[&w("^(?:"), &out, &w(")$")]))
    }

    fn tokenize(&mut self) -> Result<(), Fail> {
        let opts = *self.opts;
        let nodot: JsStr = if opts.dot { Vec::new() } else { w(NO_DOT) };
        let qmark_no_dot = if opts.dot { QMARK } else { QMARK_NO_DOT };
        while !self.eos() {
            if self.index >= self.len as isize - 1 {
                // `state.index` only grows, so once it is past the last
                // character `eos()` never holds again.
                return Err(Fail::Unsupported("picomatch: globdiff does not model this pattern (the parser runs past its end)".into()));
            }
            let mut value = self.advance();
            let c = value[0];
            if c == 0 {
                continue;
            }
            // escaped characters
            if c == u('\\') {
                let next = self.peek(1);
                if next == Some(u('/')) {
                    continue;
                }
                if next == Some(u('.')) || next == Some(u(';')) {
                    continue;
                }
                if next.is_none() {
                    value.push(u('\\'));
                    self.push(Tok::new(T::Text, value, None));
                    continue;
                }
                let rem = self.remaining();
                let n = rem.iter().take_while(|&&x| x == u('\\')).count();
                if n > 2 {
                    self.index += n as isize;
                    if n % 2 != 0 {
                        value.push(u('\\'));
                    }
                }
                let a = self.advance();
                value.extend_from_slice(&a);
                if self.brackets == 0 {
                    self.push(Tok::new(T::Text, value, None));
                    continue;
                }
            }
            // inside brackets
            let pv = self.tok(self.prev).value.clone();
            if self.brackets > 0 && (!eq(&value, "]") || eq(&pv, "[") || eq(&pv, "[^")) {
                if eq(&value, ":") {
                    let inner = slice_from(&pv, 1);
                    if includes(&inner, '[') {
                        let prev = self.prev;
                        self.arena[prev].posix = true;
                        if includes(&inner, ':') {
                            let idx = js::last_index_of(&pv, u('['), None).unwrap();
                            let pre = slice(&pv, 0, idx);
                            let rest = slice_from(&pv, idx + 2);
                            let mut posix = posix_class(&rest).map(w);
                            if posix.is_none() && self.v == Version::V4_0_3 {
                                posix = proto_source(&js::to_string(&rest)).map(|t| w(&t));
                            }
                            if let Some(px) = posix.take() {
                                self.arena[prev].value = cat(&[&pre, &px]);
                                self.backtrack = true;
                                self.advance();
                                let bos_empty = self.arena[0].output.as_ref().is_none_or(|o| o.is_empty());
                                if bos_empty && self.tokens.iter().position(|&t| t == prev) == Some(1) {
                                    self.arena[0].output = Some(w(ONE_CHAR));
                                }
                                continue;
                            }
                        }
                    }
                }
                if (eq(&value, "[") && !self.peek_is(1, ':')) || (eq(&value, "-") && self.peek_is(1, ']')) {
                    value = cat(&[&w("\\"), &value]);
                }
                if eq(&value, "]") && (eq(&pv, "[") || eq(&pv, "[^")) {
                    value = cat(&[&w("\\"), &value]);
                }
                if self.opts.posix && eq(&value, "!") && eq(&pv, "[") {
                    value = w("^");
                }
                let prev = self.prev;
                self.arena[prev].value.extend_from_slice(&value);
                self.append(None, &value);
                continue;
            }
            // inside quotes
            if self.quotes == 1 && !eq(&value, "\"") {
                value = escape_regex(&value);
                let prev = self.prev;
                self.arena[prev].value.extend_from_slice(&value);
                self.append(None, &value);
                continue;
            }
            if eq(&value, "\"") {
                self.quotes = if self.quotes == 1 { 0 } else { 1 };
                continue;
            }
            // parentheses
            if eq(&value, "(") {
                self.increment(Kind::Parens);
                self.push(Tok::new(T::Paren, value, None));
                continue;
            }
            if eq(&value, ")") {
                if let Some(ext) = self.extglobs.last() {
                    if self.parens == ext.parens + 1 {
                        let ext = self.extglobs.pop().unwrap();
                        self.extglob_close(ext, value)?;
                        continue;
                    }
                }
                let out = if self.parens != 0 { w(")") } else { w("\\)") };
                self.push(Tok::new(T::Paren, value, Some(out)));
                self.decrement(Kind::Parens);
                continue;
            }
            // square brackets
            if eq(&value, "[") {
                if !includes(&self.remaining(), ']') {
                    value = w("\\[");
                } else {
                    self.increment(Kind::Brackets);
                }
                self.push(Tok::new(T::Bracket, value, None));
                continue;
            }
            if eq(&value, "]") {
                let prev = self.prev;
                if self.tok(prev).ty == T::Bracket && self.tok(prev).value.len() == 1 {
                    self.push(Tok::new(T::Text, value, Some(w("\\]"))));
                    continue;
                }
                if self.brackets == 0 {
                    self.push(Tok::new(T::Text, value, Some(w("\\]"))));
                    continue;
                }
                self.decrement(Kind::Brackets);
                let prev_value = slice_from(&self.tok(prev).value, 1);
                if !self.tok(prev).posix && is(&prev_value, 0, '^') && !includes(&prev_value, '/') {
                    value = w("/]");
                }
                self.arena[prev].value.extend_from_slice(&value);
                self.append(None, &value);
                if has_regex_chars(&prev_value) {
                    continue;
                }
                let pvalue = self.tok(prev).value.clone();
                let escaped = escape_regex(&pvalue);
                self.output = slice_neg(&self.output, pvalue.len());
                let nv = cat(&[&w("(?:"), &escaped, &w("|"), &pvalue, &w(")")]);
                self.arena[prev].value = nv.clone();
                self.output.extend_from_slice(&nv);
                continue;
            }
            // braces
            if eq(&value, "{") {
                self.increment(Kind::Braces);
                let mut t = Tok::new(T::Brace, value, Some(w("(")));
                t.output_index = self.output.len();
                t.tokens_index = self.tokens.len();
                let id = self.push(t);
                self.braces_stack.push(id);
                continue;
            }
            if eq(&value, "}") {
                let Some(&brace) = self.braces_stack.last() else {
                    self.push(Tok::new(T::Text, value.clone(), Some(value)));
                    continue;
                };
                let mut output = w(")");
                if self.tok(brace).dots {
                    let arr = self.tokens.clone();
                    let mut range: Vec<JsStr> = Vec::new();
                    for k in (0..arr.len()).rev() {
                        self.tokens.pop();
                        if self.arena[arr[k]].ty == T::Brace {
                            break;
                        }
                        if self.arena[arr[k]].ty != T::Dots {
                            range.insert(0, self.arena[arr[k]].value.clone());
                        }
                    }
                    output = expand_range(range);
                    self.backtrack = true;
                }
                if !self.tok(brace).comma && !self.tok(brace).dots {
                    let out = slice(&self.output, 0, self.tok(brace).output_index);
                    let toks: Vec<usize> = self.tokens[self.tok(brace).tokens_index.min(self.tokens.len())..].to_vec();
                    self.arena[brace].value = w("\\{");
                    self.arena[brace].output = Some(w("\\{"));
                    value = w("\\}");
                    output = w("\\}");
                    self.output = out;
                    for t in toks {
                        let tk = &self.arena[t];
                        let o = match &tk.output {
                            Some(o) if !o.is_empty() => o.clone(),
                            _ => tk.value.clone(),
                        };
                        self.output.extend_from_slice(&o);
                    }
                }
                self.push(Tok::new(T::Brace, value, Some(output)));
                self.decrement(Kind::Braces);
                self.braces_stack.pop();
                continue;
            }
            // pipes
            if eq(&value, "|") {
                self.push(Tok::new(T::Text, value, None));
                continue;
            }
            // commas
            if eq(&value, ",") {
                let mut output = value.clone();
                if let Some(&brace) = self.braces_stack.last() {
                    if self.stack.last() == Some(&Kind::Braces) {
                        self.arena[brace].comma = true;
                        output = w("|");
                    }
                }
                self.push(Tok::new(T::Comma, value, Some(output)));
                continue;
            }
            // slashes
            if eq(&value, "/") {
                if self.tok(self.prev).ty == T::Dot && self.index == self.start + 1 {
                    self.start = self.index + 1;
                    self.output = Vec::new();
                    self.tokens.pop();
                    self.prev = 0;
                    continue;
                }
                self.push(Tok::new(T::Slash, value, Some(w(SLASH_LITERAL))));
                continue;
            }
            // dots
            if eq(&value, ".") {
                let prev = self.prev;
                if self.braces > 0 && self.tok(prev).ty == T::Dot {
                    if eq(&self.tok(prev).value, ".") {
                        self.arena[prev].output = Some(w(DOT_LITERAL));
                    }
                    let brace = *self.braces_stack.last().unwrap();
                    self.arena[prev].ty = T::Dots;
                    self.output_add(prev, &value);
                    self.arena[prev].value.extend_from_slice(&value);
                    self.arena[brace].dots = true;
                    continue;
                }
                if self.braces + self.parens == 0 && self.tok(prev).ty != T::Bos && self.tok(prev).ty != T::Slash {
                    self.push(Tok::new(T::Text, value, Some(w(DOT_LITERAL))));
                    continue;
                }
                self.push(Tok::new(T::Dot, value, Some(w(DOT_LITERAL))));
                continue;
            }
            // question marks
            if eq(&value, "?") {
                let is_group = eq(&self.tok(self.prev).value, "(");
                if !is_group && self.peek_is(1, '(') && !self.peek_is(2, '?') {
                    self.extglob_open(T::Qmark, u('?'));
                    continue;
                }
                if self.tok(self.prev).ty == T::Paren {
                    let next = self.peek(1);
                    let mut output = value.clone();
                    let special = |c: Option<u16>| matches!(c.and_then(|c| char::from_u32(c as u32)), Some('!' | '=' | '<' | ':'));
                    let lookbehind_ok = {
                        // /<([!=]|\w+>)/.test(remaining())
                        let r = self.remaining();
                        (0..r.len()).any(|k| {
                            r[k] == u('<')
                                && (matches!(at(&r, k + 1).and_then(|c| char::from_u32(c as u32)), Some('!' | '='))
                                    || {
                                        let n = r[k + 1..].iter().take_while(|&&c| js::is_word(c)).count();
                                        n > 0 && at(&r, k + 1 + n) == Some(u('>'))
                                    })
                        })
                    };
                    if (eq(&self.tok(self.prev).value, "(") && !special(next)) || (next == Some(u('<')) && !lookbehind_ok) {
                        output = w("\\?");
                    }
                    self.push(Tok::new(T::Text, value, Some(output)));
                    continue;
                }
                let pt = self.tok(self.prev).ty;
                if !opts.dot && (pt == T::Slash || pt == T::Bos) {
                    self.push(Tok::new(T::Qmark, value, Some(w(QMARK_NO_DOT))));
                    continue;
                }
                self.push(Tok::new(T::Qmark, value, Some(w(QMARK))));
                continue;
            }
            // exclamation
            if eq(&value, "!") {
                if self.peek_is(1, '(') {
                    let p3 = self.peek(3);
                    if !self.peek_is(2, '?') || !matches!(p3.and_then(|c| char::from_u32(c as u32)), Some('!' | '=' | '<' | ':')) {
                        self.extglob_open(T::Negate, u('!'));
                        continue;
                    }
                }
                if self.index == 0 {
                    self.negate();
                    continue;
                }
            }
            // plus
            if eq(&value, "+") {
                if self.peek_is(1, '(') && !self.peek_is(2, '?') {
                    self.extglob_open(T::Plus, u('+'));
                    continue;
                }
                let prev = self.prev;
                if eq(&self.tok(prev).value, "(") {
                    self.push(Tok::new(T::Plus, value, Some(w(PLUS_LITERAL))));
                    continue;
                }
                let pt = self.tok(prev).ty;
                if pt == T::Bracket || pt == T::Paren || pt == T::Brace || self.parens > 0 {
                    self.push(Tok::new(T::Plus, value, None));
                    continue;
                }
                self.push(Tok::new(T::Plus, w(PLUS_LITERAL), None));
                continue;
            }
            // at
            if eq(&value, "@") {
                if self.peek_is(1, '(') && !self.peek_is(2, '?') {
                    let mut t = Tok::new(T::At, value, Some(Vec::new()));
                    t.extglob = true;
                    self.push(t);
                    continue;
                }
                self.push(Tok::new(T::Text, value, None));
                continue;
            }
            // plain text
            if !eq(&value, "*") {
                if eq(&value, "$") || eq(&value, "^") {
                    value = cat(&[&w("\\"), &value]);
                }
                let rem = self.remaining();
                let n = rem
                    .iter()
                    .take_while(|&&c| !matches!(char::from_u32(c as u32), Some('@' | '!' | '[' | ']' | '.' | ',' | '$' | '*' | '+' | '?' | '^' | '{' | '}' | '(' | ')' | '|' | '\\' | '/')))
                    .count();
                if n > 0 {
                    value.extend_from_slice(&rem[..n]);
                    self.index += n as isize;
                }
                self.push(Tok::new(T::Text, value, None));
                continue;
            }
            // stars
            let prev = self.prev;
            if self.tok(prev).ty == T::Globstar || self.tok(prev).star {
                let star = self.star.clone();
                let t = &mut self.arena[prev];
                t.ty = T::Star;
                t.star = true;
                t.value.extend_from_slice(&value);
                t.output = Some(star);
                self.backtrack = true;
                continue;
            }
            let mut rest = self.remaining();
            if is(&rest, 0, '(') && rest.len() > 1 && rest[1] != u('?') {
                self.extglob_open(T::Star, u('*'));
                continue;
            }
            if self.tok(prev).ty == T::Star {
                let prior = self.tok(prev).prev.unwrap();
                let before = self.tok(prior).prev;
                let prior_ty = self.tok(prior).ty;
                let is_start = prior_ty == T::Slash || prior_ty == T::Bos;
                let after_star = before.is_some_and(|b| matches!(self.tok(b).ty, T::Star | T::Globstar));
                let is_brace = self.braces > 0 && (prior_ty == T::Comma || prior_ty == T::Brace);
                let is_extglob = !self.extglobs.is_empty() && prior_ty == T::Paren;
                if !is_start && prior_ty != T::Paren && !is_brace && !is_extglob {
                    self.push(Tok::new(T::Star, value, Some(Vec::new())));
                    continue;
                }
                while js::starts_with(&rest, "/**") {
                    let after = at(&self.input, (self.index + 4) as usize);
                    if after.is_some_and(|a| a != u('/')) {
                        break;
                    }
                    rest = slice_from(&rest, 3);
                    self.index += 3;
                }
                let is_end = if self.v == Version::V4_0_7 {
                    self.eos()
                        || (self.parens > 0
                            && rest.len() == self.parens as usize
                            && rest.iter().all(|&c| c == u(')'))
                            && !self.extglobs.iter().any(|e| e.ty == T::Negate))
                } else {
                    self.eos()
                };
                let gs = globstar(opts.dot);
                if prior_ty == T::Bos && self.eos() {
                    let t = &mut self.arena[prev];
                    t.ty = T::Globstar;
                    t.value.extend_from_slice(&value);
                    t.output = Some(gs.clone());
                    self.output = gs;
                    continue;
                }
                let prior_prev_bos = self.tok(prior).prev.is_some_and(|pp| self.tok(pp).ty == T::Bos);
                if prior_ty == T::Slash && !prior_prev_bos && !after_star && is_end {
                    let l = self.out_of(prior).len() + self.out_of(prev).len();
                    self.output = slice_neg(&self.output, l);
                    let po = cat(&[&w("(?:"), &self.out_of(prior)]);
                    self.arena[prior].output = Some(po.clone());
                    let o = cat(&[&gs, &w("|$)")]);
                    let t = &mut self.arena[prev];
                    t.ty = T::Globstar;
                    t.output = Some(o.clone());
                    t.value.extend_from_slice(&value);
                    self.output.extend_from_slice(&po);
                    self.output.extend_from_slice(&o);
                    continue;
                }
                if prior_ty == T::Slash && !prior_prev_bos && is(&rest, 0, '/') {
                    let end = if rest.len() > 1 { w("|$") } else { Vec::new() };
                    let l = self.out_of(prior).len() + self.out_of(prev).len();
                    self.output = slice_neg(&self.output, l);
                    let po = cat(&[&w("(?:"), &self.out_of(prior)]);
                    self.arena[prior].output = Some(po.clone());
                    let o = cat(&[&gs, &w(SLASH_LITERAL), &w("|"), &w(SLASH_LITERAL), &end, &w(")")]);
                    let t = &mut self.arena[prev];
                    t.ty = T::Globstar;
                    t.output = Some(o.clone());
                    t.value.extend_from_slice(&value);
                    self.output.extend_from_slice(&po);
                    self.output.extend_from_slice(&o);
                    self.advance();
                    self.push(Tok::new(T::Slash, w("/"), Some(Vec::new())));
                    continue;
                }
                if prior_ty == T::Bos && is(&rest, 0, '/') {
                    let o = cat(&[&w("(?:^|"), &w(SLASH_LITERAL), &w("|"), &gs, &w(SLASH_LITERAL), &w(")")]);
                    let t = &mut self.arena[prev];
                    t.ty = T::Globstar;
                    t.value.extend_from_slice(&value);
                    t.output = Some(o.clone());
                    self.output = o;
                    self.advance();
                    self.push(Tok::new(T::Slash, w("/"), Some(Vec::new())));
                    continue;
                }
                let l = self.out_of(prev).len();
                self.output = slice_neg(&self.output, l);
                let t = &mut self.arena[prev];
                t.ty = T::Globstar;
                t.output = Some(gs.clone());
                t.value.extend_from_slice(&value);
                self.output.extend_from_slice(&gs);
                continue;
            }
            let token = Tok::new(T::Star, value, Some(self.star.clone()));
            let pt = self.tok(prev).ty;
            if self.index == self.start || pt == T::Slash || pt == T::Dot {
                let add: JsStr = if pt == T::Dot {
                    w(NO_DOT_SLASH)
                } else if opts.dot {
                    w(NO_DOTS_SLASH)
                } else {
                    nodot.clone()
                };
                self.output.extend_from_slice(&add);
                self.output_add(prev, &add);
                if !self.peek_is(1, '*') {
                    self.output.extend_from_slice(&w(ONE_CHAR));
                    self.output_add(prev, &w(ONE_CHAR));
                }
            }
            self.push(token);
        }
        let _ = qmark_no_dot;
        while self.brackets > 0 {
            self.output = escape_last(&self.output, u('['), None);
            self.decrement(Kind::Brackets);
        }
        while self.parens > 0 {
            self.output = escape_last(&self.output, u('('), None);
            self.decrement(Kind::Parens);
        }
        while self.braces > 0 {
            self.output = escape_last(&self.output, u('{'), None);
            self.decrement(Kind::Braces);
        }
        let pt = self.tok(self.prev).ty;
        if pt == T::Star || pt == T::Bracket {
            self.push(Tok::new(T::MaybeSlash, Vec::new(), Some(cat(&[&w(SLASH_LITERAL), &w("?")]))));
        }
        if self.backtrack {
            let mut o = Vec::new();
            for &t in &self.tokens {
                o.extend_from_slice(&self.out_of(t));
            }
            self.output = o;
        }
        Ok(())
    }
}

fn replacements(s: &[u16]) -> Option<JsStr> {
    if eq(s, "***") {
        Some(w("*"))
    } else if eq(s, "**/**") || eq(s, "**/**/**") {
        Some(w("**"))
    } else {
        None
    }
}

/// `expandRange` without a user function: `[a-b]` if that is a valid
/// regular expression, else the escaped values joined with `..`.
fn expand_range(mut args: Vec<JsStr>) -> JsStr {
    args.sort();
    let mut v = w("[");
    for (k, a) in args.iter().enumerate() {
        if k > 0 {
            v.push(u('-'));
        }
        v.extend_from_slice(a);
    }
    v.push(u(']'));
    if Regex::from_utf16(&v, Flags::default()).is_ok() {
        return v;
    }
    let mut o = Vec::new();
    for (k, a) in args.iter().enumerate() {
        if k > 0 {
            o.extend_from_slice(&w(".."));
        }
        o.extend_from_slice(&escape_regex(a));
    }
    o
}

// ---- repeated extglob analysis (2.3.2 and 4.0.4+) ----

fn split_top_level(input: &[u16]) -> Vec<JsStr> {
    let mut parts = Vec::new();
    let (mut bracket, mut paren, mut quote) = (0i32, 0i32, 0);
    let mut value = Vec::new();
    let mut escaped = false;
    for &c in input {
        if escaped {
            value.push(c);
            escaped = false;
            continue;
        }
        if c == u('\\') {
            value.push(c);
            escaped = true;
            continue;
        }
        if c == u('"') {
            quote = if quote == 1 { 0 } else { 1 };
            value.push(c);
            continue;
        }
        if quote == 0 {
            if c == u('[') {
                bracket += 1;
            } else if c == u(']') && bracket > 0 {
                bracket -= 1;
            } else if bracket == 0 {
                if c == u('(') {
                    paren += 1;
                } else if c == u(')') && paren > 0 {
                    paren -= 1;
                } else if c == u('|') && paren == 0 {
                    parts.push(core::mem::take(&mut value));
                    continue;
                }
            }
        }
        value.push(c);
    }
    parts.push(value);
    parts
}

fn is_plain_branch(b: &[u16]) -> bool {
    let mut escaped = false;
    for &c in b {
        if escaped {
            escaped = false;
            continue;
        }
        if c == u('\\') {
            escaped = true;
            continue;
        }
        if matches!(char::from_u32(c as u32), Some('?' | '*' | '+' | '@' | '!' | '(' | ')' | '[' | ']' | '{' | '}')) {
            return false;
        }
    }
    true
}

fn normalize_simple_branch(branch: &[u16]) -> Option<JsStr> {
    let mut value = js::trim(branch);
    loop {
        // /^@\([^\\()[\]{}|]+\)$/
        let ok = value.len() >= 4
            && js::starts_with(&value, "@(")
            && js::ends_with(&value, ")")
            && value[2..value.len() - 1]
                .iter()
                .all(|&c| !matches!(char::from_u32(c as u32), Some('\\' | '(' | ')' | '[' | ']' | '{' | '}' | '|')));
        if !ok {
            break;
        }
        value = value[2..value.len() - 1].to_vec();
    }
    if !is_plain_branch(&value) {
        return None;
    }
    // value.replace(/\\(.)/g, '$1')
    let mut o = Vec::new();
    let mut k = 0;
    while k < value.len() {
        if value[k] == u('\\') && k + 1 < value.len() && js::is_dot(value[k + 1]) {
            o.push(value[k + 1]);
            k += 2;
        } else {
            o.push(value[k]);
            k += 1;
        }
    }
    Some(o)
}

fn has_repeated_char_prefix_overlap(branches: &[JsStr]) -> bool {
    let values: Vec<JsStr> = branches.iter().filter_map(|b| normalize_simple_branch(b)).filter(|v| !v.is_empty()).collect();
    for i in 0..values.len() {
        for j in i + 1..values.len() {
            let (a, b) = (&values[i], &values[j]);
            let c = a[0];
            if !a.iter().all(|&x| x == c) || !b.iter().all(|&x| x == c) {
                continue;
            }
            if a == b || a.starts_with(b) || b.starts_with(a) {
                return true;
            }
        }
    }
    false
}

struct Repeated {
    ty: u16,
    body: JsStr,
    end: usize,
}

fn parse_repeated_extglob(p: &[u16], require_end: bool) -> Option<Repeated> {
    if !(is(p, 0, '+') || is(p, 0, '*')) || !is(p, 1, '(') {
        return None;
    }
    let (mut bracket, mut paren, mut quote) = (0i32, 0i32, 0);
    let mut escaped = false;
    for i in 1..p.len() {
        let c = p[i];
        if escaped {
            escaped = false;
            continue;
        }
        if c == u('\\') {
            escaped = true;
            continue;
        }
        if c == u('"') {
            quote = if quote == 1 { 0 } else { 1 };
            continue;
        }
        if quote == 1 {
            continue;
        }
        if c == u('[') {
            bracket += 1;
            continue;
        }
        if c == u(']') && bracket > 0 {
            bracket -= 1;
            continue;
        }
        if bracket > 0 {
            continue;
        }
        if c == u('(') {
            paren += 1;
            continue;
        }
        if c == u(')') {
            paren -= 1;
            if paren == 0 {
                if require_end && i != p.len() - 1 {
                    return None;
                }
                return Some(Repeated { ty: p[0], body: slice(p, 2, i), end: i });
            }
        }
    }
    None
}

fn star_sequence_chars(p: &[u16]) -> Option<Vec<JsStr>> {
    let mut index = 0;
    let mut chars = Vec::new();
    while index < p.len() {
        let m = parse_repeated_extglob(&p[index..], false)?;
        if m.ty != u('*') {
            return None;
        }
        let branches: Vec<JsStr> = split_top_level(&m.body).iter().map(|b| js::trim(b)).collect();
        if branches.len() != 1 {
            return None;
        }
        let b = normalize_simple_branch(&branches[0])?;
        if b.len() != 1 {
            return None;
        }
        chars.push(b);
        index += m.end + 1;
    }
    if chars.is_empty() { None } else { Some(chars) }
}

fn char_class_star(chars: &[JsStr]) -> JsStr {
    let mut s = if chars.len() == 1 {
        escape_regex(&chars[0])
    } else {
        let mut v = w("[");
        for c in chars {
            v.extend_from_slice(&escape_regex(c));
        }
        v.push(u(']'));
        v
    };
    s.push(u('*'));
    s
}

fn repeated_extglob_recursion(p: &[u16]) -> usize {
    let mut depth = 0;
    let mut m = parse_repeated_extglob(&js::trim(p), true);
    while let Some(r) = m {
        depth += 1;
        m = parse_repeated_extglob(&js::trim(&r.body), true);
    }
    depth
}

struct Analysis {
    risky: bool,
    safe_output: Option<JsStr>,
}

fn analyze_repeated_extglob(body: &[u16], v: Version) -> Analysis {
    let max = 0; // DEFAULT_MAX_EXTGLOB_RECURSION
    let branches: Vec<JsStr> = split_top_level(body).iter().map(|b| js::trim(b)).collect();
    let risky = Analysis { risky: true, safe_output: None };
    if branches.len() > 1
        && (branches.iter().any(|b| b.is_empty())
            || branches.iter().any(|b| b.iter().all(|&c| c == u('*') || c == u('?')))
            || has_repeated_char_prefix_overlap(&branches))
    {
        return risky;
    }
    if v == Version::V2_3_2 {
        for b in &branches {
            if let Some(chars) = star_sequence_chars(b) {
                return Analysis { risky: true, safe_output: Some(char_class_star(&chars)) };
            }
            if repeated_extglob_recursion(b) > max {
                return risky;
            }
        }
        return Analysis { risky: false, safe_output: None };
    }
    let mut safe: Vec<JsStr> = Vec::new();
    let mut saw = false;
    let mut combinable = true;
    for b in &branches {
        if let Some(chars) = star_sequence_chars(b) {
            saw = true;
            safe.extend(chars);
            continue;
        }
        if let Some(l) = normalize_simple_branch(b) {
            if l.len() == 1 {
                safe.push(l);
                continue;
            }
        }
        combinable = false;
        if repeated_extglob_recursion(b) > max {
            return risky;
        }
    }
    if saw {
        if combinable {
            let mut uniq: Vec<JsStr> = Vec::new();
            for c in safe {
                if !uniq.contains(&c) {
                    uniq.push(c);
                }
            }
            return Analysis { risky: true, safe_output: Some(char_class_star(&uniq)) };
        }
        return risky;
    }
    Analysis { risky: false, safe_output: None }
}

// ---- parse.fastpaths ----

fn fastpaths(input: &[u16], opts: &Opts) -> Option<JsStr> {
    let input = replacements(input).unwrap_or_else(|| input.to_vec());
    let nodot = if opts.dot { NO_DOTS } else { NO_DOT };
    let slash_dot = if opts.dot { NO_DOTS_SLASH } else { NO_DOT };
    let gs = globstar(opts.dot);
    let gs = js::to_string(&gs);
    fn create(s: &[u16], nodot: &str, slash_dot: &str, gs: &str) -> Option<JsStr> {
        let r = match js::to_string(s).as_str() {
            "*" => alloc::format!("{nodot}{ONE_CHAR}{STAR}"),
            ".*" => alloc::format!("{DOT_LITERAL}{ONE_CHAR}{STAR}"),
            "*.*" => alloc::format!("{nodot}{STAR}{DOT_LITERAL}{ONE_CHAR}{STAR}"),
            "*/*" => alloc::format!("{nodot}{STAR}{SLASH_LITERAL}{ONE_CHAR}{slash_dot}{STAR}"),
            "**" => alloc::format!("{nodot}{gs}"),
            "**/*" => alloc::format!("(?:{nodot}{gs}{SLASH_LITERAL})?{slash_dot}{ONE_CHAR}{STAR}"),
            "**/*.*" => alloc::format!("(?:{nodot}{gs}{SLASH_LITERAL})?{slash_dot}{STAR}{DOT_LITERAL}{ONE_CHAR}{STAR}"),
            "**/.*" => alloc::format!("(?:{nodot}{gs}{SLASH_LITERAL})?{DOT_LITERAL}{ONE_CHAR}{STAR}"),
            _ => {
                // /^(.*?)\.(\w+)$/
                let mut found = None;
                for (k, &c) in s.iter().enumerate() {
                    if !js::is_dot(c) {
                        break;
                    }
                    if c == u('.') && k + 1 < s.len() && s[k + 1..].iter().all(|&x| js::is_word(x)) {
                        found = Some(k);
                        break;
                    }
                }
                let k = found?;
                let src = create(&s[..k], nodot, slash_dot, gs)?;
                return Some(cat(&[&src, &w(DOT_LITERAL), &s[k + 1..]]));
            }
        };
        Some(w(&r))
    }
    let mut o = input.clone();
    if js::starts_with(&o, "./") {
        o = o[2..].to_vec();
    }
    let mut src = create(&o, nodot, slash_dot, &gs)?;
    src.extend_from_slice(&w(SLASH_LITERAL));
    src.push(u('?'));
    Some(src)
}

// ---- picomatch(), makeRe, test ----

/// A compiled picomatch matcher.
#[derive(Clone, Debug)]
pub struct Matcher {
    v: Version,
    glob: JsStr,
    /// `None`: `toRegex` caught a SyntaxError and returned `/$^/`.
    regex: Option<Regex>,
    source: JsStr,
    opts: Opts,
}

impl Matcher {
    /// `picomatch(glob, options)`.
    pub fn new(v: Version, glob: &str, opts: Opts) -> Result<Matcher, Fail> {
        let glob = w(glob);
        if glob.is_empty() {
            return Err(Fail::Throws("Expected pattern to be a non-empty string".into()));
        }
        // makeRe
        let mut parsed = None;
        if is(&glob, 0, '.') || is(&glob, 0, '*') {
            if glob.len() > MAX_LENGTH {
                return Err(Fail::Throws(alloc::format!(
                    "Input length: {}, exceeds maximum allowed length: {MAX_LENGTH}",
                    glob.len()
                )));
            }
            if let Some(out) = fastpaths(&glob, &opts) {
                parsed = Some(Parsed { output: out, negated: false });
            }
        }
        let parsed = match parsed {
            Some(p) => p,
            None => Parser::run(v, &opts, &glob, true)?,
        };
        // compileRe
        let mut source = cat(&[&w("^(?:"), &parsed.output, &w(")$")]);
        if parsed.negated {
            source = cat(&[&w("^(?!"), &source, &w(").*$")]);
        }
        let flags = Flags { ignore_case: opts.nocase, unicode: false };
        let regex = match Regex::from_utf16(&source, flags) {
            Ok(r) => Some(r),
            Err(jsre::Error::Syntax(_)) => None,
            Err(e) => return Err(Fail::Unsupported(alloc::format!("{e}"))),
        };
        Ok(Matcher { v, glob, regex, source, opts })
    }

    /// The regular expression source picomatch builds.
    pub fn source(&self) -> String {
        js::to_string(&self.source)
    }

    /// Did `new RegExp` reject the source (so nothing but `""` matches)?
    pub fn regex_rejected(&self) -> bool {
        self.regex.is_none()
    }

    fn regex_test(&self, s: &[u16]) -> Result<bool, Fail> {
        match &self.regex {
            None => Ok(s.is_empty()),
            Some(r) => r.test_utf16(s).map_err(|e| Fail::Unsupported(alloc::format!("{e}"))),
        }
    }

    /// `isMatch(input)`.
    pub fn is_match(&self, input: &str) -> Result<bool, Fail> {
        let input = w(input);
        if input.is_empty() {
            return Ok(false);
        }
        if input == self.glob {
            return Ok(true);
        }
        if self.opts.match_base {
            let base = if self.v == Version::V2_3_2 { node_basename(&input) } else { split_basename(&input) };
            return self.regex_test(&base);
        }
        self.regex_test(&input)
    }
}

/// picomatch 4 `utils.basename`: the last `/`-separated segment, or the one
/// before it when the path ends in `/`.
fn split_basename(p: &[u16]) -> JsStr {
    let segs: Vec<&[u16]> = p.split(|&c| c == u('/')).collect();
    let last = segs[segs.len() - 1];
    if last.is_empty() {
        return segs.get(segs.len().wrapping_sub(2)).map_or_else(|| w("undefined"), |s| s.to_vec());
    }
    last.to_vec()
}

/// Node's `path.posix.basename`.
fn node_basename(p: &[u16]) -> JsStr {
    let mut end = p.len();
    while end > 0 && p[end - 1] == u('/') {
        end -= 1;
    }
    if end == 0 {
        return Vec::new();
    }
    let start = p[..end].iter().rposition(|&c| c == u('/')).map_or(0, |i| i + 1);
    p[start..end].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(v: Version, g: &str) -> String {
        Matcher::new(v, g, Opts::default()).unwrap().source()
    }

    #[test]
    fn sources_match_picomatch() {
        // node -e "console.log(require('picomatch').makeRe(G).source)" (4.0.7)
        let v = Version::V4_0_7;
        assert_eq!(src(v, "*.js"), "^(?:(?!\\.)(?=.)[^/]*?\\.js\\/?)$");
        assert_eq!(src(v, "**/*.js"), "^(?:(?:(?!\\.)(?:(?:(?!(?:^|\\/)\\.).)*?)\\/)?(?!\\.)(?=.)[^/]*?\\.js\\/?)$");
        assert_eq!(src(v, "a/**"), "^(?:a(?:\\/(?!\\.)(?:(?:(?!(?:^|\\/)\\.).)*?)|$))$");
        assert_eq!(src(v, "a/{b,c}/d"), "^(?:a\\/(b|c)\\/d)$");
        assert_eq!(src(v, "!(a)"), "^(?:(?=.)(?:(?!(?:a)$))[^/]*?)$");
    }

    #[test]
    fn answers() {
        let m = |g: &str, p: &str| Matcher::new(Version::V4_0_7, g, Opts::default()).unwrap().is_match(p).unwrap();
        assert!(m("*.js", "a.js"));
        assert!(!m("*.js", ".a.js"));
        assert!(m("**/*.js", "a/b/c.js"));
        assert!(m("**/*.js", "c.js"));
        assert!(m("a/**", "a"));
        assert!(!m("!a", "a"));
        assert!(m("!a", "b"));
        assert!(m("!a", "!a"));
    }
}

/// [`crate::matches`] for picomatch `v`.
pub fn matches(v: Version, pattern: &str, path: &str, o: &crate::Options) -> Result<bool, crate::PatternError> {
    let opts = Opts { dot: o.dot, nocase: o.nocase, match_base: o.match_base, posix: o.posix };
    let conv = |f: Fail| match f {
        Fail::Throws(m) => crate::PatternError::Rejected(m),
        Fail::Unsupported(m) => crate::PatternError::Unsupported(m),
    };
    Matcher::new(v, pattern, opts).map_err(conv)?.is_match(path).map_err(conv)
}
