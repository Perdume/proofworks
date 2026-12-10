//! Python's `email.utils.parseaddr` (CPython 3.13), strict and legacy.
//!
//! A literal port of `email._parseaddr.AddrlistClass` and of the strict
//! wrapper added for CVE-2023-27043 (`_pre_parse_validation`,
//! `_post_parse_validation`). `strict=False` is the behaviour of every CPython
//! before the fix (3.12.5, 3.11.9 and older), which is still what
//! `getaddresses(..., strict=False)` and `email.utils.parseaddr(x, strict=False)` do.
//! Positions are code points, as in Python `str`.
//!
//! CPython's parser calls itself for every comment inside a comment and for
//! every group inside a group, and so does this port, up to [`MAX_NESTING`].
use alloc::string::String;
use alloc::vec::Vec;

/// How deep comments may nest, and how deep groups may, for the model to
/// answer.
///
/// Past the interpreter's recursion limit `parseaddr` raises `RecursionError`
/// instead of returning (CVE-2023-36632; the CPython developers regard the
/// exception as the intended answer to such input). Where that happens depends
/// on the limit and on how deep the caller already is: with the default limit
/// of 1,000 frames and a call from the top of a script, CPython 3.13 raises at
/// the 496th comment or the 990th group. An address nested as deep as this
/// constant allows, in both ways at once, takes 300 frames more than a plain
/// one, so CPython answers it from any caller less than 689 frames deep, and
/// the model gives that answer (`research/emailguard/oracles/nesting.py`
/// measures both and records the answers in `tests/data/nesting-record.tsv`).
/// Deeper input is outside the model: [`TooDeep`].
pub const MAX_NESTING: usize = 100;

/// The input nests comments or groups deeper than [`MAX_NESTING`]: what
/// CPython returns for it, or whether it raises, is not modeled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooDeep;

const SPECIALS: &str = "()<>@,:;.\"[]";
const LWS: &str = " \t";

fn in_set(c: char, set: &str) -> bool {
    set.contains(c)
}

fn is_atomend(c: char) -> bool {
    in_set(c, SPECIALS) || in_set(c, " \t\r\n")
}

fn is_phraseend(c: char) -> bool {
    c != '.' && is_atomend(c)
}

/// `str.isspace()` for one code point (CPython 3.13: bidirectional class WS,
/// B or S, or general category Zs).
pub(crate) fn py_isspace(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r'
            | '\u{1c}'..='\u{20}'
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// `not s.strip()`: empty or only whitespace.
fn blank(s: &str) -> bool {
    s.chars().all(py_isspace)
}

struct Parser {
    f: Vec<char>,
    pos: usize,
    /// Comments open around the current position.
    comments: usize,
    /// Groups open around the current position.
    groups: usize,
    /// Nesting went past [`MAX_NESTING`]; the parse was abandoned.
    too_deep: bool,
}

impl Parser {
    fn at(&self) -> char {
        self.f[self.pos]
    }
    fn more(&self) -> bool {
        self.pos < self.f.len()
    }

    /// Abandon the parse: with nothing left to read, every loop of the parser
    /// ends, and the callers return without going deeper.
    fn give_up(&mut self) {
        self.too_deep = true;
        self.pos = self.f.len();
    }

    /// `gotonext`: skip white space and comments; returns the skipped blanks.
    fn gotonext(&mut self) -> String {
        let mut ws = String::new();
        while self.more() {
            let c = self.at();
            if in_set(c, " \t\n\r") {
                if c != '\n' && c != '\r' {
                    ws.push(c);
                }
                self.pos += 1;
            } else if c == '(' {
                self.getcomment();
            } else {
                break;
            }
        }
        ws
    }

    fn getaddrlist(&mut self) -> Vec<(bool, String)> {
        // (has an address tuple, address). Display names are not modeled.
        let mut result = Vec::new();
        while self.more() {
            let ad = self.getaddress();
            if ad.is_empty() {
                result.push((false, String::new()));
            } else {
                result.extend(ad.into_iter().map(|a| (true, a)));
            }
        }
        result
    }

    fn getaddress(&mut self) -> Vec<String> {
        self.gotonext();
        let oldpos = self.pos;
        let plist = self.getphraselist();
        self.gotonext();
        let mut returnlist = Vec::new();
        if !self.more() {
            if let Some(p) = plist.into_iter().next() {
                returnlist.push(p);
            }
        } else if in_set(self.at(), ".@") {
            self.pos = oldpos;
            let a = self.getaddrspec();
            returnlist.push(a);
        } else if self.at() == ':' {
            if self.groups == MAX_NESTING {
                self.give_up();
                return returnlist;
            }
            self.groups += 1;
            let fieldlen = self.f.len();
            self.pos += 1;
            while self.more() {
                self.gotonext();
                if self.pos < fieldlen && self.at() == ';' {
                    self.pos += 1;
                    break;
                }
                let more = self.getaddress();
                returnlist.extend(more);
            }
            self.groups -= 1;
        } else if self.at() == '<' {
            let r = self.getrouteaddr();
            returnlist.push(r);
        } else if let Some(p) = plist.into_iter().next() {
            returnlist.push(p);
        } else if in_set(self.at(), SPECIALS) {
            self.pos += 1;
        }
        self.gotonext();
        if self.more() && self.at() == ',' {
            self.pos += 1;
        }
        returnlist
    }

    fn getrouteaddr(&mut self) -> String {
        if self.at() != '<' {
            return String::new();
        }
        let mut expectroute = false;
        self.pos += 1;
        self.gotonext();
        let mut adlist = String::new();
        while self.more() {
            if expectroute {
                self.getdomain();
                expectroute = false;
            } else if self.at() == '>' {
                self.pos += 1;
                break;
            } else if self.at() == '@' {
                self.pos += 1;
                expectroute = true;
            } else if self.at() == ':' {
                self.pos += 1;
            } else {
                adlist = self.getaddrspec();
                self.pos += 1;
                break;
            }
            self.gotonext();
        }
        adlist
    }

    fn getaddrspec(&mut self) -> String {
        let mut aslist: Vec<String> = Vec::new();
        self.gotonext();
        while self.more() {
            let mut preserve_ws = true;
            let c = self.at();
            if c == '.' {
                if aslist.last().is_some_and(|l| blank(l)) {
                    aslist.pop();
                }
                aslist.push(".".into());
                self.pos += 1;
                preserve_ws = false;
            } else if c == '"' {
                let q = self.getquote();
                let mut s = String::from("\"");
                for ch in q.chars() {
                    if ch == '\\' || ch == '"' {
                        s.push('\\');
                    }
                    s.push(ch);
                }
                s.push('"');
                aslist.push(s);
            } else if is_atomend(c) {
                if aslist.last().is_some_and(|l| blank(l)) {
                    aslist.pop();
                }
                break;
            } else {
                let a = self.getatom(false);
                aslist.push(a);
            }
            let ws = self.gotonext();
            if preserve_ws && !ws.is_empty() {
                aslist.push(ws);
            }
        }
        if !self.more() || self.at() != '@' {
            return aslist.concat();
        }
        aslist.push("@".into());
        self.pos += 1;
        self.gotonext();
        let domain = self.getdomain();
        if domain.is_empty() {
            return String::new();
        }
        aslist.concat() + &domain
    }

    fn getdomain(&mut self) -> String {
        let mut sdlist = String::new();
        while self.more() {
            let c = self.at();
            if in_set(c, LWS) {
                self.pos += 1;
            } else if c == '(' {
                self.getcomment();
            } else if c == '[' {
                let d = self.getdelimited('[', "]\r", false);
                sdlist.push('[');
                sdlist.push_str(&d);
                sdlist.push(']');
            } else if c == '.' {
                self.pos += 1;
                sdlist.push('.');
            } else if c == '@' {
                return String::new();
            } else if is_atomend(c) {
                break;
            } else {
                let a = self.getatom(false);
                sdlist.push_str(&a);
            }
        }
        sdlist
    }

    fn getdelimited(&mut self, begin: char, ends: &str, allowcomments: bool) -> String {
        if self.at() != begin {
            return String::new();
        }
        let mut s = String::new();
        let mut quote = false;
        self.pos += 1;
        while self.more() {
            let c = self.at();
            if quote {
                s.push(c);
                quote = false;
            } else if in_set(c, ends) {
                self.pos += 1;
                break;
            } else if allowcomments && c == '(' {
                let inner = self.getcomment();
                s.push_str(&inner);
                continue;
            } else if c == '\\' {
                quote = true;
            } else {
                s.push(c);
            }
            self.pos += 1;
        }
        s
    }

    fn getquote(&mut self) -> String {
        self.getdelimited('"', "\"\r", false)
    }

    fn getcomment(&mut self) -> String {
        if self.comments == MAX_NESTING {
            self.give_up();
            return String::new();
        }
        self.comments += 1;
        let comment = self.getdelimited('(', ")\r", true);
        self.comments -= 1;
        comment
    }

    fn getatom(&mut self, phrase: bool) -> String {
        let mut s = String::new();
        while self.more() {
            let c = self.at();
            if if phrase { is_phraseend(c) } else { is_atomend(c) } {
                break;
            }
            s.push(c);
            self.pos += 1;
        }
        s
    }

    fn getphraselist(&mut self) -> Vec<String> {
        let mut plist = Vec::new();
        while self.more() {
            let c = self.at();
            if in_set(c, " \t\r\n") {
                self.pos += 1;
            } else if c == '"' {
                let q = self.getquote();
                plist.push(q);
            } else if c == '(' {
                self.getcomment();
            } else if is_phraseend(c) {
                break;
            } else {
                let a = self.getatom(true);
                plist.push(a);
            }
        }
        plist
    }
}

fn address_list(field: &str) -> Result<Vec<(bool, String)>, TooDeep> {
    if field.is_empty() {
        return Ok(Vec::new());
    }
    let mut p = Parser { f: field.chars().collect(), pos: 0, comments: 0, groups: 0, too_deep: false };
    let list = p.getaddrlist();
    if p.too_deep { Err(TooDeep) } else { Ok(list) }
}

/// `_iter_escaped_chars`: (is a plain character, character).
fn escaped_chars(s: &[char]) -> Vec<(usize, Option<char>)> {
    // None stands for a two-character escape ("\\" + c) or a trailing "\\".
    let mut out = Vec::new();
    let mut escape = false;
    let mut last = 0;
    for (pos, &c) in s.iter().enumerate() {
        last = pos;
        if escape {
            out.push((pos, None));
            escape = false;
        } else if c == '\\' {
            escape = true;
        } else {
            out.push((pos, Some(c)));
        }
    }
    if escape {
        out.push((last, None));
    }
    out
}

fn strip_quoted_realnames(s: &[char]) -> Vec<char> {
    if !s.contains(&'"') {
        return s.to_vec();
    }
    let mut start = 0;
    let mut open: Option<usize> = None;
    let mut out = Vec::new();
    for (pos, c) in escaped_chars(s) {
        if c == Some('"') {
            match open {
                None => open = Some(pos),
                Some(o) => {
                    if start != o {
                        out.extend_from_slice(&s[start..o]);
                    }
                    start = pos + 1;
                    open = None;
                }
            }
        }
    }
    if start < s.len() {
        out.extend_from_slice(&s[start..]);
    }
    out
}

fn check_parenthesis(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    let stripped = strip_quoted_realnames(&chars);
    let mut opens: i64 = 0;
    for (_, c) in escaped_chars(&stripped) {
        if c == Some('(') {
            opens += 1;
        } else if c == Some(')') {
            opens -= 1;
            if opens < 0 {
                return false;
            }
        }
    }
    opens == 0
}

/// `email.utils.parseaddr(s)` (strict, the default since the CVE-2023-27043
/// fix): the address, or `None` for `('', '')`-style failures and empty
/// addresses.
///
/// Parentheses that do not pair up are refused before the parser runs, as in
/// CPython, so only comments that close can be [`TooDeep`] here.
pub fn parseaddr(s: &str) -> Result<Option<String>, TooDeep> {
    if !check_parenthesis(s) {
        return Ok(None);
    }
    let addrs = address_list(s)?;
    if addrs.len() != 1 {
        return Ok(None);
    }
    let Some((_, a)) = addrs.into_iter().next() else { return Ok(None) };
    if a.contains('[') || a.is_empty() {
        return Ok(None);
    }
    Ok(Some(a))
}

/// `email.utils.parseaddr(s, strict=False)`: the parser before the fix.
pub fn parseaddr_legacy(s: &str) -> Result<Option<String>, TooDeep> {
    let Some((_, a)) = address_list(s)?.into_iter().next() else { return Ok(None) };
    Ok(if a.is_empty() { None } else { Some(a) })
}
