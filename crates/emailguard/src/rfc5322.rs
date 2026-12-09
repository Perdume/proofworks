//! RFC 5322 §3.4.1 `addr-spec` and §3.4 `mailbox`, with comments, folding white
//! space (FWS), quoted strings and, optionally, the obsolete syntax of §4.4 and
//! the UTF-8 extension of RFC 6532.
//!
//! The grammar is ambiguous only in where CFWS ends, and nothing that may follow
//! CFWS can start one, so the parser consumes CFWS greedily. Where two CFWS meet
//! (between the words of a display name, and before the "<" after it) it
//! consumes two: in the strict grammar one CFWS holds at most one fold in a row. It is checked
//! against an independent literal reading of the RFC's ABNF
//! (research/emailguard/spec): same membership on the whole corpus.
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// Which grammar to accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Options {
    /// Also accept the obsolete syntax (§4: `obs-local-part`, `obs-domain`,
    /// `obs-FWS` as corrected by verified erratum 1908, `obs-qp`, control characters in quoted strings, comments and
    /// domain literals, routes in angle addresses, `obs-phrase`). Parsers must
    /// accept it; generators must not produce it.
    pub obsolete: bool,
    /// RFC 6532: UTF-8 (non-ASCII characters) in atoms, quoted strings,
    /// comments and domain literals.
    pub utf8: bool,
}

/// A parsed `addr-spec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddrSpec {
    /// The local part's semantic value: quotes, quoted-pair backslashes, CFWS
    /// and the CRLF of folds removed (§3.2.4, §3.4.1).
    pub local: String,
    /// The domain's semantic value.
    pub domain: Domain,
    /// The local part was (or contained) a quoted string.
    pub quoted: bool,
    /// Comments or folding white space appeared (they are not part of the address).
    pub cfws: bool,
    /// Only the obsolete syntax accepts this string.
    pub obsolete: bool,
}

/// The domain of an `addr-spec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Domain {
    /// `dot-atom` or `obs-domain`, with CFWS removed.
    Name(String),
    /// `domain-literal`: the text between the brackets, folds removed.
    Literal(String),
}

impl fmt::Display for Domain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Domain::Name(n) => f.write_str(n),
            Domain::Literal(l) => write!(f, "[{l}]"),
        }
    }
}

/// A parsed `mailbox` (`name-addr` or `addr-spec`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    /// The display name, words joined by single spaces, quotes removed.
    pub display_name: Option<String>,
    /// An obsolete route (`<@a,@b:user@c>`), if any: the domains it lists.
    pub route: Vec<String>,
    /// The address.
    pub addr: AddrSpec,
}

/// Why a string is not an `addr-spec` / `mailbox`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    /// Byte offset where parsing stopped.
    pub at: usize,
    /// What was wrong there.
    pub kind: ErrorKind,
}

/// The kinds of [`Error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Expected a local part (atom or quoted string).
    LocalPart,
    /// Expected `@`.
    At,
    /// Expected a domain (atom or domain literal).
    Domain,
    /// A dot not followed by an atom (or a dot at the start).
    Dot,
    /// A quoted string without its closing quote.
    UnterminatedQuote,
    /// A comment without its closing parenthesis.
    UnterminatedComment,
    /// A domain literal without its closing bracket.
    UnterminatedLiteral,
    /// A character not allowed at this place.
    Char,
    /// Text after the address.
    Trailing,
    /// Expected `>` closing an angle address.
    AngleClose,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            ErrorKind::LocalPart => "expected a local part (atom or quoted string)",
            ErrorKind::At => "expected '@'",
            ErrorKind::Domain => "expected a domain (atom or [domain literal])",
            ErrorKind::Dot => "a dot must sit between two atoms",
            ErrorKind::UnterminatedQuote => "unterminated quoted string",
            ErrorKind::UnterminatedComment => "unterminated comment",
            ErrorKind::UnterminatedLiteral => "unterminated domain literal",
            ErrorKind::Char => "character not allowed here",
            ErrorKind::Trailing => "unexpected text after the address",
            ErrorKind::AngleClose => "expected '>'",
        };
        write!(f, "{what} (at byte {})", self.at)
    }
}

type R<T> = Result<T, Error>;

fn is_wsp(c: char) -> bool {
    c == ' ' || c == '\t'
}
fn is_atext(c: char, o: Options) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c) || (o.utf8 && !c.is_ascii())
}
fn obs_no_ws_ctl(c: char) -> bool {
    matches!(c, '\u{1}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}')
}
fn is_vchar(c: char, o: Options) -> bool {
    ('!'..='~').contains(&c) || (o.utf8 && !c.is_ascii())
}
fn is_qtext(c: char, o: Options) -> bool {
    c == '!'
        || ('#'..='[').contains(&c)
        || (']'..='~').contains(&c)
        || (o.utf8 && !c.is_ascii())
        || (o.obsolete && obs_no_ws_ctl(c))
}
fn is_ctext(c: char, o: Options) -> bool {
    ('!'..='\'').contains(&c)
        || ('*'..='[').contains(&c)
        || (']'..='~').contains(&c)
        || (o.utf8 && !c.is_ascii())
        || (o.obsolete && obs_no_ws_ctl(c))
}
fn is_dtext(c: char, o: Options) -> bool {
    ('!'..='Z').contains(&c)
        || ('^'..='~').contains(&c)
        || (o.utf8 && !c.is_ascii())
        || (o.obsolete && obs_no_ws_ctl(c))
}

struct P<'a> {
    s: &'a str,
    i: usize,
    o: Options,
    cfws: bool,
}

impl P<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }
    fn peek_at(&self, j: usize) -> Option<char> {
        self.s.get(j..).and_then(|t| t.chars().next())
    }
    fn err<T>(&self, kind: ErrorKind) -> R<T> {
        Err(Error { at: self.i, kind })
    }
    fn wsp_run(&self, mut j: usize) -> usize {
        while self.peek_at(j).is_some_and(is_wsp) {
            j += 1;
        }
        j
    }
    fn crlf_wsp(&self, j: usize) -> Option<usize> {
        // CRLF 1*WSP at j: the end of the WSP run
        if self.s[j..].starts_with("\r\n") {
            let k = self.wsp_run(j + 2);
            if k > j + 2 {
                return Some(k);
            }
        }
        None
    }
    /// Greedy FWS; appends its semantic value (the WSP, without CRLF) to `out`.
    fn fws(&mut self, out: &mut String) -> bool {
        let start = self.i;
        let end = if self.o.obsolete {
            // obs-FWS = 1*([CRLF] WSP) (erratum 1908), which contains the strict form
            let mut e = start;
            loop {
                if self.peek_at(e).is_some_and(is_wsp) {
                    e += 1;
                } else if self.s[e..].starts_with("\r\n") && self.peek_at(e + 2).is_some_and(is_wsp) {
                    e += 3;
                } else {
                    break e;
                }
            }
        } else {
            // ([*WSP CRLF] 1*WSP)
            let w = self.wsp_run(start);
            self.crlf_wsp(w).unwrap_or(w)
        };
        if end == start {
            return false;
        }
        out.extend(self.s[start..end].chars().filter(|&c| is_wsp(c)));
        self.i = end;
        self.cfws = true;
        true
    }
    fn comment(&mut self) -> R<()> {
        // at "(". Comments nest as deep as the input likes (the RFC sets no
        // limit), so the open ones are kept in a list, not on the call stack.
        let mut open = Vec::new();
        open.push(self.i);
        self.i += 1;
        while let Some(&innermost) = open.last() {
            let mut sink = String::new();
            self.fws(&mut sink);
            match self.peek() {
                None => return Err(Error { at: innermost, kind: ErrorKind::UnterminatedComment }),
                Some(')') => {
                    self.i += 1;
                    open.pop();
                }
                Some('(') => {
                    open.push(self.i);
                    self.i += 1;
                }
                Some('\\') => {
                    self.quoted_pair()?;
                }
                Some(c) if is_ctext(c, self.o) => self.i += c.len_utf8(),
                Some(_) => return self.err(ErrorKind::Char),
            }
        }
        Ok(())
    }
    fn quoted_pair(&mut self) -> R<char> {
        // at "\"
        let c = self.peek_at(self.i + 1);
        let ok = match c {
            Some(c) => {
                is_vchar(c, self.o)
                    || is_wsp(c)
                    || (self.o.obsolete && (c == '\0' || obs_no_ws_ctl(c) || c == '\n' || c == '\r'))
            }
            None => false,
        };
        if !ok {
            return self.err(ErrorKind::Char);
        }
        let c = c.unwrap();
        self.i += 1 + c.len_utf8();
        Ok(c)
    }
    /// Greedy optional CFWS.
    fn cfws(&mut self) -> R<()> {
        loop {
            let mut sink = String::new();
            self.fws(&mut sink);
            if self.peek() == Some('(') {
                self.cfws = true;
                self.comment()?;
            } else {
                return Ok(());
            }
        }
    }
    fn atext_run(&mut self) -> &str {
        let start = self.i;
        while let Some(c) = self.peek() {
            if !is_atext(c, self.o) {
                break;
            }
            self.i += c.len_utf8();
        }
        &self.s[start..self.i]
    }
    /// DQUOTE *([FWS] qcontent) [FWS] DQUOTE, at the quote; the semantic value.
    fn quoted_string(&mut self) -> R<String> {
        let open = self.i;
        self.i += 1;
        let mut v = String::new();
        loop {
            self.fws(&mut v);
            match self.peek() {
                None => return Err(Error { at: open, kind: ErrorKind::UnterminatedQuote }),
                Some('"') => {
                    self.i += 1;
                    return Ok(v);
                }
                Some('\\') => {
                    let c = self.quoted_pair()?;
                    v.push(c);
                }
                Some(c) if is_qtext(c, self.o) => {
                    v.push(c);
                    self.i += c.len_utf8();
                }
                Some(_) => return self.err(ErrorKind::Char),
            }
        }
    }
    /// "[" *([FWS] dtext) [FWS] "]", at the bracket.
    fn domain_literal(&mut self) -> R<String> {
        let open = self.i;
        self.i += 1;
        let mut v = String::new();
        loop {
            self.fws(&mut v);
            match self.peek() {
                None => return Err(Error { at: open, kind: ErrorKind::UnterminatedLiteral }),
                Some(']') => {
                    self.i += 1;
                    return Ok(v);
                }
                Some('\\') if self.o.obsolete => {
                    // obs-dtext = obs-NO-WS-CTL / quoted-pair
                    let c = self.quoted_pair()?;
                    v.push(c);
                }
                Some(c) if is_dtext(c, self.o) => {
                    v.push(c);
                    self.i += c.len_utf8();
                }
                Some(_) => return self.err(ErrorKind::Char),
            }
        }
    }
    fn local_part(&mut self) -> R<(String, bool)> {
        let mut v = String::new();
        let mut quoted = false;
        if !self.o.obsolete {
            // dot-atom / quoted-string
            self.cfws()?;
            if self.peek() == Some('"') {
                v = self.quoted_string()?;
                quoted = true;
            } else {
                v.push_str(&self.dot_atom_text()?);
            }
            self.cfws()?;
            return Ok((v, quoted));
        }
        // obs-local-part = word *("." word)
        loop {
            self.cfws()?;
            if self.peek() == Some('"') {
                v.push_str(&self.quoted_string()?);
                quoted = true;
            } else {
                let a = self.atext_run();
                if a.is_empty() {
                    return self.err(if v.is_empty() { ErrorKind::LocalPart } else { ErrorKind::Dot });
                }
                v.push_str(a);
            }
            self.cfws()?;
            if self.peek() == Some('.') {
                self.i += 1;
                v.push('.');
            } else {
                return Ok((v, quoted));
            }
        }
    }
    fn dot_atom_text(&mut self) -> R<String> {
        let mut v = String::new();
        loop {
            let a = self.atext_run();
            if a.is_empty() {
                return self.err(if v.is_empty() { ErrorKind::LocalPart } else { ErrorKind::Dot });
            }
            v.push_str(a);
            if self.peek() == Some('.') {
                self.i += 1;
                v.push('.');
            } else {
                return Ok(v);
            }
        }
    }
    fn domain(&mut self) -> R<Domain> {
        self.cfws()?;
        if self.peek() == Some('[') {
            let l = self.domain_literal()?;
            self.cfws()?;
            return Ok(Domain::Literal(l));
        }
        if !self.o.obsolete {
            let at = self.i;
            let d =
                self.dot_atom_text().map_err(|e| if e.at == at { Error { at, kind: ErrorKind::Domain } } else { e })?;
            self.cfws()?;
            return Ok(Domain::Name(d));
        }
        // obs-domain = atom *("." atom)
        let mut v = String::new();
        loop {
            let a = self.atext_run();
            if a.is_empty() {
                return self.err(if v.is_empty() { ErrorKind::Domain } else { ErrorKind::Dot });
            }
            v.push_str(a);
            self.cfws()?;
            if self.peek() == Some('.') {
                self.i += 1;
                v.push('.');
                self.cfws()?;
            } else {
                return Ok(Domain::Name(v));
            }
        }
    }
    fn addr_spec(&mut self) -> R<AddrSpec> {
        let (local, quoted) = self.local_part()?;
        if self.peek() != Some('@') {
            return self.err(ErrorKind::At);
        }
        self.i += 1;
        let domain = self.domain()?;
        Ok(AddrSpec { local, domain, quoted, cfws: self.cfws, obsolete: self.o.obsolete })
    }
}

fn run<T>(s: &str, o: Options, f: impl Fn(&mut P<'_>) -> R<T>) -> R<T> {
    let mut p = P { s, i: 0, o, cfws: false };
    let v = f(&mut p)?;
    if p.i != s.len() {
        return p.err(ErrorKind::Trailing);
    }
    Ok(v)
}

/// Parse `s` as an RFC 5322 `addr-spec`. With `obsolete`, the result says
/// whether the strict grammar alone would have accepted it.
pub fn parse_addr_spec(s: &str, o: Options) -> R<AddrSpec> {
    let strict = Options { obsolete: false, ..o };
    match run(s, strict, |p| p.addr_spec()) {
        Ok(a) => Ok(a),
        Err(e) if o.obsolete => run(s, o, |p| p.addr_spec()).map_err(|_| e),
        Err(e) => Err(e),
    }
}

impl P<'_> {
    /// display-name = phrase (1*word / obs-phrase), then the leading CFWS of the
    /// angle-addr. Between two words, and between the last word and "<", two
    /// CFWS meet (one word's trailing, the next item's leading), so two folds in
    /// a row are allowed there even in the strict grammar.
    fn phrase(&mut self) -> R<Option<String>> {
        let mut words: Vec<String> = Vec::new();
        loop {
            self.cfws()?;
            if !words.is_empty() {
                self.cfws()?;
            }
            match self.peek() {
                Some('"') => {
                    let q = self.quoted_string()?;
                    words.push(q);
                }
                Some('.') if self.o.obsolete && !words.is_empty() => {
                    self.i += 1;
                    words.push(".".into());
                }
                Some(c) if is_atext(c, self.o) => {
                    let a = self.atext_run().into();
                    words.push(a);
                }
                _ => break,
            }
        }
        Ok(if words.is_empty() { None } else { Some(words.join(" ")) })
    }
    fn route(&mut self) -> R<Vec<String>> {
        // obs-domain-list = *(CFWS / ",") "@" domain *("," [CFWS] ["@" domain]), then ":"
        let mut out = Vec::new();
        loop {
            self.cfws()?;
            if self.peek() == Some(',') {
                self.i += 1;
            } else {
                break;
            }
        }
        if self.peek() != Some('@') {
            return self.err(ErrorKind::At);
        }
        self.i += 1;
        out.push(self.domain()?.to_string());
        while self.peek() == Some(',') {
            self.i += 1;
            self.cfws()?;
            if self.peek() == Some('@') {
                self.i += 1;
                out.push(self.domain()?.to_string());
            }
        }
        if self.peek() != Some(':') {
            return self.err(ErrorKind::Char);
        }
        self.i += 1;
        Ok(out)
    }
    fn mailbox(&mut self) -> R<Mailbox> {
        let start = self.i;
        if let Ok(addr) = self.addr_spec() {
            if self.i == self.s.len() {
                return Ok(Mailbox { display_name: None, route: Vec::new(), addr });
            }
        }
        // name-addr = [display-name] angle-addr
        self.i = start;
        self.cfws = false;
        let display_name = self.phrase()?;
        if self.peek() != Some('<') {
            return self.err(if display_name.is_some() { ErrorKind::Char } else { ErrorKind::LocalPart });
        }
        self.i += 1;
        let mut route = Vec::new();
        if self.o.obsolete {
            let save = self.i;
            let mut probe = P { s: self.s, i: self.i, o: self.o, cfws: false };
            if probe.cfws().is_ok() && matches!(probe.peek(), Some('@') | Some(',')) {
                route = self.route()?;
            } else {
                self.i = save;
            }
        }
        let addr = self.addr_spec()?;
        if self.peek() != Some('>') {
            return self.err(ErrorKind::AngleClose);
        }
        self.i += 1;
        self.cfws()?;
        Ok(Mailbox { display_name, route, addr: AddrSpec { cfws: self.cfws || addr.cfws, ..addr } })
    }
}

/// Parse `s` as an RFC 5322 `mailbox`: `addr-spec` or `[display-name] <addr-spec>`.
pub fn parse_mailbox(s: &str, o: Options) -> R<Mailbox> {
    let strict = Options { obsolete: false, ..o };
    match run(s, strict, |p| p.mailbox()) {
        Ok(m) => Ok(m),
        Err(e) if o.obsolete => run(s, o, |p| p.mailbox()).map_err(|_| e),
        Err(e) => Err(e),
    }
}
