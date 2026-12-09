//! The strict parser for the portable `.env` grammar (SPEC.md).
//!
//! It accepts a file only when all six modelled loaders read it as the same variables with
//! the same values, and returns those variables; anything else is rejected with the rule
//! that applies. The parser follows the LL(1) grammar in [`crate::grammar`] character by
//! character (the two are checked against each other in tests/grammar.rs).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::rules::Rule;

/// How a value was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quoting {
    Bare,
    Single,
    Double,
}

/// One `KEY=value` line (a quoted value may span several lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub key: String,
    pub value: String,
    /// 1-based line of the key.
    pub line: usize,
    pub export: bool,
    pub quoting: Quoting,
}

/// A file the strict parser accepted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    /// In file order; keys are unique.
    pub bindings: Vec<Binding>,
}

impl Document {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.bindings.iter().find(|b| b.key == key).map(|b| b.value.as_str())
    }

    /// The variables every modelled loader sets for this file.
    pub fn to_map(&self) -> BTreeMap<String, String> {
        self.bindings.iter().map(|b| (b.key.clone(), b.value.clone())).collect()
    }
}

/// Where and why a file is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Violation {
    pub rule: Rule,
    /// 1-based line.
    pub line: usize,
    /// 1-based column, counted in characters.
    pub column: usize,
}

/// npm dotenv assigns keys to a plain object, where `__proto__` sets the prototype.
pub const RESERVED_KEY: &str = "__proto__";

/// C0 and C1 control characters (general category Cc).
pub fn is_control(c: char) -> bool {
    c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&c)
}

/// Whitespace to any of the six loaders: the union of Python's `str.isspace`, ECMAScript
/// `\s`, Go's `unicode.IsSpace` and Rust's `char::is_whitespace`.
pub fn is_any_space(c: char) -> bool {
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
            | '\u{feff}'
    )
}

pub fn is_key_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

pub fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// A character an unquoted value may contain (SPEC.md `bare-char`).
pub fn is_bare_char(c: char) -> bool {
    !is_control(c) && !is_any_space(c) && !matches!(c, '"' | '#' | '$' | '\'' | '\\')
}

/// SPEC.md `sq-char`: inside single quotes, on its own or after a backslash.
pub fn is_sq_char(c: char) -> bool {
    c != '\'' && c != '\\' && (!is_control(c) || c == '\t' || c == '\n')
}

/// SPEC.md `dq-char`.
pub fn is_dq_char(c: char) -> bool {
    c != '"' && c != '$' && c != '\\' && (!is_control(c) || c == '\t' || c == '\n')
}

/// SPEC.md `ctext`: comment text.
pub fn is_comment_char(c: char) -> bool {
    (!is_control(c) || c == '\t') && c != '\u{2028}' && c != '\u{2029}'
}

/// Does python-dotenv interpolate somewhere in `v`? (`\$\{[^}:]*(:-[^}]*)?\}`, its
/// `_posix_variable`, which it applies to single-quoted values too.)
pub fn python_interpolates(v: &[char]) -> Option<usize> {
    let mut i = 0;
    while i + 1 < v.len() {
        if v[i] == '$' && v[i + 1] == '{' {
            let mut j = i + 2;
            while j < v.len() && v[j] != '}' && v[j] != ':' {
                j += 1;
            }
            if j < v.len() && v[j] == '}' {
                return Some(i);
            }
            if j + 1 < v.len() && v[j] == ':' && v[j + 1] == '-' {
                let mut k = j + 2;
                while k < v.len() && v[k] != '}' {
                    k += 1;
                }
                if k < v.len() {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

struct Parser<'a> {
    s: &'a [char],
    pos: usize,
    line: usize,
    col: usize,
}

type R<T> = Result<T, Violation>;

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.pos).copied()
    }
    fn peek_at(&self, k: usize) -> Option<char> {
        self.s.get(self.pos + k).copied()
    }
    fn bump(&mut self) -> char {
        let c = self.s[self.pos];
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        c
    }
    fn err(&self, rule: Rule) -> Violation {
        Violation { rule, line: self.line, column: self.col }
    }
    /// At a line end (LF, CR LF, or end of input)?
    fn at_eol(&self) -> bool {
        match self.peek() {
            None | Some('\n') => true,
            Some('\r') => self.peek_at(1) == Some('\n'),
            _ => false,
        }
    }
    fn eol(&mut self) {
        if self.peek() == Some('\r') {
            self.bump();
        }
        if self.peek() == Some('\n') {
            self.bump();
        }
    }
    /// The rule for a character that cannot appear here at all.
    fn stray(&self, c: char) -> Rule {
        if c == '\u{2028}' || c == '\u{2029}' {
            Rule::LineSeparator
        } else if is_control(c) && c != '\t' {
            Rule::ControlCharacter
        } else {
            Rule::UnquotedWhitespace
        }
    }

    /// `line`: one blank line, comment or binding, including its line end.
    fn line(&mut self) -> R<Option<Binding>> {
        let c = match self.peek() {
            None => return Ok(None),
            Some(c) => c,
        };
        if self.at_eol() {
            self.eol();
            return Ok(None);
        }
        if c == '#' {
            self.bump();
            self.comment_text()?;
            self.eol();
            return Ok(None);
        }
        if is_key_start(c) {
            return self.binding().map(Some);
        }
        Err(self.err(if self.pos == 0 && c == '\u{feff}' {
            Rule::Bom
        } else if c == ' ' || c == '\t' {
            Rule::Indented
        } else if is_control(c) {
            Rule::ControlCharacter
        } else if c == '\u{2028}' || c == '\u{2029}' {
            Rule::LineSeparator
        } else if is_any_space(c) {
            Rule::Indented
        } else {
            Rule::BadKey
        }))
    }

    /// `*ctext` up to the line end (after `#`).
    fn comment_text(&mut self) -> R<()> {
        loop {
            match self.peek() {
                None | Some('\n') => return Ok(()),
                Some('\r') if self.peek_at(1) == Some('\n') => return Ok(()),
                Some(c) if !is_comment_char(c) => return Err(self.err(self.stray(c))),
                Some(_) => {
                    self.bump();
                }
            }
        }
    }

    fn word(&mut self) -> String {
        let mut w = String::new();
        while let Some(c) = self.peek().filter(|&c| is_key_char(c)) {
            w.push(c);
            self.bump();
        }
        w
    }

    /// After a key (and after the spaces that follow it): what to report when `=` is missing.
    fn missing_equals(&self) -> Violation {
        match self.peek() {
            None | Some('\n') | Some(':') => self.err(Rule::NoEquals),
            Some('\r') if self.peek_at(1) == Some('\n') => self.err(Rule::NoEquals),
            Some(c) if is_control(c) && c != '\t' => self.err(Rule::ControlCharacter),
            Some('\u{2028}' | '\u{2029}') => self.err(Rule::LineSeparator),
            Some(_) => self.err(Rule::BadKey),
        }
    }

    fn spaces(&mut self) -> usize {
        let mut n = 0;
        while self.peek() == Some(' ') {
            self.bump();
            n += 1;
        }
        n
    }

    /// `binding = word b1` (see grammar.rs for b1..b4).
    fn binding(&mut self) -> R<Binding> {
        let line = self.line;
        let mut key_at = self.err(Rule::ReservedKey);
        let first = self.word();
        let mut key = first.clone();
        let mut export = false;
        if self.spaces() > 0 && first == "export" {
            match self.peek() {
                Some(c) if is_key_start(c) => {
                    key_at = self.err(Rule::ReservedKey);
                    key = self.word();
                    export = true;
                    self.spaces();
                }
                Some('=') => return Err(self.err(Rule::ExportAmbiguous)),
                _ => {}
            }
        }
        if key == RESERVED_KEY {
            return Err(key_at);
        }
        if self.peek() != Some('=') {
            if self.at_eol() && self.pos > 0 && self.s[self.pos - 1] == ' ' {
                return Err(self.err(Rule::TrailingWhitespace));
            }
            return Err(self.missing_equals());
        }
        self.bump(); // '='
        let lead = self.spaces();
        let (value, quoting) = match self.peek() {
            _ if self.at_eol() => {
                if lead > 0 {
                    return Err(self.err(Rule::TrailingWhitespace));
                }
                if export {
                    return Err(self.err(Rule::ExportEmpty));
                }
                (String::new(), Quoting::Bare)
            }
            Some('#') => {
                return Err(self.err(if lead > 0 { Rule::CommentAfterEmpty } else { Rule::UnquotedHash }));
            }
            Some('\'') => (self.single()?, Quoting::Single),
            Some('"') => (self.double()?, Quoting::Double),
            Some('`') => return Err(self.err(Rule::UnquotedQuote)),
            Some('$') => return Err(self.err(Rule::Dollar)),
            Some('\\') => return Err(self.err(Rule::Backslash)),
            Some(c) if is_bare_char(c) => (self.bare()?, Quoting::Bare),
            Some(c) => return Err(self.err(self.stray(c))),
            None => unreachable!(),
        };
        // after the value: [ SP "#" *ctext ] then the line end
        if !self.at_eol() {
            match self.peek() {
                Some(' ') => {
                    if self.peek_at(1) == Some('#') {
                        self.bump();
                        self.bump();
                        self.inline_comment()?;
                    } else {
                        let mut k = 1;
                        while self.peek_at(k) == Some(' ') || self.peek_at(k) == Some('\t') {
                            k += 1;
                        }
                        let next = self.peek_at(k);
                        let at_end = matches!(next, None | Some('\n'))
                            || (next == Some('\r') && self.peek_at(k + 1) == Some('\n'));
                        return Err(self.err(if at_end {
                            Rule::TrailingWhitespace
                        } else if next == Some('#') {
                            Rule::CommentSpacing
                        } else if quoting == Quoting::Bare {
                            Rule::UnquotedWhitespace
                        } else {
                            Rule::AfterQuote
                        }));
                    }
                }
                Some('\t') => {
                    let mut k = 1;
                    while self.peek_at(k) == Some(' ') || self.peek_at(k) == Some('\t') {
                        k += 1;
                    }
                    let next = self.peek_at(k);
                    let at_end =
                        matches!(next, None | Some('\n')) || (next == Some('\r') && self.peek_at(k + 1) == Some('\n'));
                    return Err(self.err(if at_end {
                        Rule::TrailingWhitespace
                    } else if next == Some('#') {
                        Rule::CommentSpacing
                    } else if quoting == Quoting::Bare {
                        Rule::UnquotedWhitespace
                    } else {
                        Rule::AfterQuote
                    }));
                }
                Some(c) if quoting != Quoting::Bare => {
                    return Err(self.err(if is_control(c) { Rule::ControlCharacter } else { Rule::AfterQuote }));
                }
                Some(c) => return Err(self.err(self.bare_stop(c))),
                None => unreachable!(),
            }
        }
        self.eol();
        Ok(Binding { key, value, line, export, quoting })
    }

    /// Why an unquoted value cannot continue with `c`.
    fn bare_stop(&self, c: char) -> Rule {
        match c {
            '#' => Rule::UnquotedHash,
            '$' => Rule::Dollar,
            '\\' => Rule::Backslash,
            '\'' | '"' => Rule::UnquotedQuote,
            c => self.stray(c),
        }
    }

    /// `bare = bare-first *bare-char` (the caller has checked the first character).
    fn bare(&mut self) -> R<String> {
        let mut v = String::new();
        while let Some(c) = self.peek().filter(|&c| is_bare_char(c) || c == '`') {
            v.push(c);
            self.bump();
        }
        Ok(v)
    }

    /// `squoted = "'" *( sq-char / "\" sq-char ) "'"`, with no python-dotenv interpolation.
    fn single(&mut self) -> R<String> {
        let (open_line, open_col) = (self.line, self.col);
        self.bump();
        let mut v: Vec<char> = Vec::new();
        let mut at: Vec<(usize, usize)> = Vec::new();
        loop {
            let pos = (self.line, self.col);
            match self.peek() {
                None => {
                    return Err(Violation { rule: Rule::UnterminatedQuote, line: open_line, column: open_col });
                }
                Some('\'') => {
                    self.bump();
                    break;
                }
                Some('\\') => {
                    match self.peek_at(1) {
                        Some(n) if is_sq_char(n) => {}
                        None => {
                            return Err(Violation { rule: Rule::UnterminatedQuote, line: open_line, column: open_col });
                        }
                        Some(_) => return Err(self.err(Rule::Backslash)),
                    }
                    v.push(self.bump());
                    at.push(pos);
                    let p2 = (self.line, self.col);
                    v.push(self.bump());
                    at.push(p2);
                }
                Some(c) if is_sq_char(c) => {
                    v.push(self.bump());
                    at.push(pos);
                }
                Some(c) => return Err(self.err(self.stray(c))),
            }
        }
        if let Some(i) = python_interpolates(&v) {
            let (line, column) = at[i];
            return Err(Violation { rule: Rule::SingleQuoteInterpolation, line, column });
        }
        Ok(v.into_iter().collect())
    }

    /// `dquoted = DQUOTE *( dq-char / "\n" ) DQUOTE`.
    fn double(&mut self) -> R<String> {
        let (open_line, open_col) = (self.line, self.col);
        self.bump();
        let mut v = String::new();
        loop {
            match self.peek() {
                None => {
                    return Err(Violation { rule: Rule::UnterminatedQuote, line: open_line, column: open_col });
                }
                Some('"') => {
                    self.bump();
                    return Ok(v);
                }
                Some('\\') => {
                    if self.peek_at(1) == Some('n') {
                        self.bump();
                        self.bump();
                        v.push('\n');
                    } else {
                        return Err(self.err(Rule::Backslash));
                    }
                }
                Some('$') => return Err(self.err(Rule::Dollar)),
                Some(c) if is_dq_char(c) => v.push(self.bump()),
                Some(c) => return Err(self.err(self.stray(c))),
            }
        }
    }

    /// After ` #`: comment text, in which `#` must not follow a space, tab or no-break space.
    fn inline_comment(&mut self) -> R<()> {
        let mut prev = '#';
        loop {
            match self.peek() {
                None | Some('\n') => break,
                Some('\r') if self.peek_at(1) == Some('\n') => break,
                Some('#') if matches!(prev, ' ' | '\t' | '\u{a0}') => {
                    return Err(self.err(Rule::CommentHash));
                }
                Some(c) if !is_comment_char(c) => return Err(self.err(self.stray(c))),
                Some(c) => {
                    prev = c;
                    self.bump();
                }
            }
        }
        Ok(())
    }
}

/// Parse a whole file; the first violation rejects it.
pub fn parse(text: &str) -> Result<Document, Violation> {
    let s: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &s, pos: 0, line: 1, col: 1 };
    let mut doc = Document::default();
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    while p.pos < s.len() {
        let line = p.line;
        if let Some(b) = p.line()? {
            if seen.insert(b.key.clone(), ()).is_some() {
                return Err(Violation { rule: Rule::DuplicateKey, line, column: 1 });
            }
            doc.bindings.push(b);
        }
    }
    Ok(doc)
}

/// Every violation, at most one per line: after a violation the parser resumes at the next
/// line break. Lines inside a quoted value that was rejected can be misreported.
pub fn check(text: &str) -> Vec<Violation> {
    let s: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &s, pos: 0, line: 1, col: 1 };
    let mut out = Vec::new();
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    while p.pos < s.len() {
        let line = p.line;
        match p.line() {
            Ok(Some(b)) => {
                if seen.insert(b.key.clone(), ()).is_some() {
                    out.push(Violation { rule: Rule::DuplicateKey, line, column: 1 });
                }
            }
            Ok(None) => {}
            Err(v) => {
                out.push(v);
                // resume after the line break that ends the line where parsing stopped
                while p.pos < s.len() && s[p.pos] != '\n' {
                    p.bump();
                }
                if p.pos < s.len() {
                    p.bump();
                }
            }
        }
    }
    out
}
