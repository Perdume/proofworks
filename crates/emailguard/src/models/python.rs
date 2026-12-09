//! Python's `email.utils.parseaddr` (CPython 3.13), strict and legacy.
//!
//! A literal port of `email._parseaddr.AddrlistClass` and of the strict
//! wrapper added for CVE-2023-27043 (`_pre_parse_validation`,
//! `_post_parse_validation`). `strict=False` is the behaviour of every CPython
//! before the fix (3.12.5, 3.11.9 and older), which is still what
//! `getaddresses(..., strict=False)` and `email.utils.parseaddr(x, strict=False)` do.
//! Positions are code points, as in Python `str`.
use alloc::string::String;
use alloc::vec::Vec;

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
}

impl Parser {
    fn at(&self) -> char {
        self.f[self.pos]
    }
    fn more(&self) -> bool {
        self.pos < self.f.len()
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
        self.getdelimited('(', ")\r", true)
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

fn address_list(field: &str) -> Vec<(bool, String)> {
    if field.is_empty() {
        return Vec::new();
    }
    let mut p = Parser { f: field.chars().collect(), pos: 0 };
    p.getaddrlist()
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
pub fn parseaddr(s: &str) -> Option<String> {
    if !check_parenthesis(s) {
        return None;
    }
    let addrs = address_list(s);
    if addrs.len() != 1 {
        return None;
    }
    let (_, a) = addrs.into_iter().next()?;
    if a.contains('[') || a.is_empty() {
        return None;
    }
    Some(a)
}

/// `email.utils.parseaddr(s, strict=False)`: the parser before the fix.
pub fn parseaddr_legacy(s: &str) -> Option<String> {
    let a = address_list(s).into_iter().next()?.1;
    if a.is_empty() { None } else { Some(a) }
}
