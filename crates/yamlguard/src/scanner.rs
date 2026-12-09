//! Tokenizer (YAML 1.2.2 chapters 5-9).
//!
//! The structure follows libyaml's scanner (simple-key bookkeeping, an
//! indentation stack that turns column changes into block start/end tokens),
//! with the YAML 1.2 rules libyaml does not implement: `:` inside plain
//! scalars in flow context, JSON-like keys followed by an adjacent `:`, tabs as
//! separation but never as indentation, indentation of continuation lines of
//! quoted and flow content, leading empty lines in block scalars, anchors that
//! contain `:`, and comments that must follow whitespace.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, ErrorKind, Mark, Result};
use crate::input::is_printable;

/// How a scalar was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScalarStyle {
    Plain,
    SingleQuoted,
    DoubleQuoted,
    Literal,
    Folded,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TokenKind {
    StreamStart,
    StreamEnd,
    VersionDirective(u32, u32),
    TagDirective(String, String),
    ReservedDirective,
    DocumentStart,
    DocumentEnd,
    BlockSequenceStart,
    BlockMappingStart,
    BlockEnd,
    FlowSequenceStart,
    FlowSequenceEnd,
    FlowMappingStart,
    FlowMappingEnd,
    BlockEntry,
    FlowEntry,
    Key,
    Value,
    Alias(String),
    Anchor(String),
    /// Tag handle (`""` for a verbatim tag) and suffix.
    Tag(String, String),
    Scalar(ScalarStyle, String),
}

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub kind: TokenKind,
    pub start: Mark,
    pub end: Mark,
}

#[derive(Clone, Copy, Debug, Default)]
struct SimpleKey {
    possible: bool,
    required: bool,
    token_number: usize,
    mark: Mark,
    pos: usize,
    /// The key was preceded on its line by a tab (it cannot start a block
    /// mapping there).
    after_tab: bool,
}

#[inline]
fn is_break(c: char) -> bool {
    c == '\n' || c == '\r'
}
#[inline]
fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}
#[inline]
fn is_z(c: char) -> bool {
    c == '\0'
}
#[inline]
fn is_breakz(c: char) -> bool {
    is_break(c) || is_z(c)
}
#[inline]
fn is_blankz(c: char) -> bool {
    is_blank(c) || is_breakz(c)
}
#[inline]
fn is_flow_indicator(c: char) -> bool {
    matches!(c, ',' | '[' | ']' | '{' | '}')
}
#[inline]
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}
#[inline]
fn is_uri_char(c: char) -> bool {
    is_word(c) || "#;/?:@&=+$,_.!~*'()[]".contains(c)
}
#[inline]
fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

pub(crate) struct Scanner {
    chars: Vec<char>,
    pos: usize,
    mark: Mark,
    line_start: usize,
    tokens: VecDeque<Token>,
    tokens_parsed: usize,
    token_available: bool,
    stream_start_produced: bool,
    stream_end_produced: bool,
    indent: isize,
    indents: Vec<isize>,
    simple_key_allowed: bool,
    simple_keys: Vec<SimpleKey>,
    flow_level: usize,
    max_flow_level: usize,
    /// The previous token was a JSON-like node (quoted scalar, flow
    /// collection end): in flow context a `:` after it is a value indicator
    /// even without a following space (c-ns-flow-map-adjacent-value).
    json_like: bool,
    /// Columns of `?` keys in block context still waiting for their `:`
    /// (an explicit entry's value may hold a compact collection on the `:`
    /// line; an implicit entry's may not).
    pending_explicit: Vec<isize>,
    /// Inside a quoted scalar (more characters are allowed there).
    in_quoted: bool,
    /// A non-blank character was consumed on the current line.
    content_on_line: bool,
    /// Simple-key slots below this index are known not possible (only the
    /// top slot can become possible again), which keeps the stale-key scan
    /// linear for deeply nested flow collections.
    live_key: usize,
    /// `Limits::libyaml_indentation`: no indentation check for flow content and
    /// quoted-scalar continuation lines.
    lenient_indent: bool,
    error: Option<Error>,
}

impl Scanner {
    pub fn new(chars: Vec<char>, max_depth: usize, lenient_indent: bool) -> Scanner {
        Scanner {
            chars,
            pos: 0,
            mark: Mark::default(),
            line_start: 0,
            tokens: VecDeque::new(),
            tokens_parsed: 0,
            token_available: false,
            stream_start_produced: false,
            stream_end_produced: false,
            indent: -1,
            indents: Vec::new(),
            simple_key_allowed: false,
            simple_keys: Vec::new(),
            flow_level: 0,
            max_flow_level: max_depth,
            json_like: false,
            pending_explicit: Vec::new(),
            in_quoted: false,
            content_on_line: false,
            live_key: 0,
            lenient_indent,
            error: None,
        }
    }

    pub fn mark(&self) -> Mark {
        self.mark
    }

    // ---- character access ----

    #[inline]
    fn ch(&self, n: usize) -> char {
        self.chars.get(self.pos + n).copied().unwrap_or('\0')
    }

    fn skip(&mut self) {
        let c = self.chars[self.pos];
        if !self.in_quoted && !is_printable(c) && self.error.is_none() {
            self.error = Some(Error::new(ErrorKind::Encoding, self.mark, format!("character U+{:04X} is allowed only inside quoted scalars", c as u32)));
        }
        self.pos += 1;
        self.mark.index += c.len_utf8();
        if c == '\n' || (c == '\r' && self.ch(0) != '\n') {
            self.mark.line += 1;
            self.mark.column = 0;
            self.line_start = self.pos;
            self.content_on_line = false;
        } else if c != '\u{FEFF}' || self.mark.column != 0 {
            self.mark.column += 1;
            if !is_blank(c) && c != '\r' {
                self.content_on_line = true;
            }
        }
    }

    fn skip_n(&mut self, n: usize) {
        for _ in 0..n {
            self.skip();
        }
    }

    /// Consume a line break (CR LF counts as one) and return it normalized.
    fn read_break(&mut self) -> char {
        if self.ch(0) == '\r' && self.ch(1) == '\n' {
            self.skip();
            self.skip();
        } else if is_break(self.ch(0)) {
            self.skip();
        }
        '\n'
    }

    /// Spaces at the start of the current line (tabs not counted).
    fn line_indent(&self) -> usize {
        let mut i = self.line_start;
        if self.chars.get(i) == Some(&'\u{FEFF}') {
            i += 1;
        }
        let mut n = 0;
        while self.chars.get(i) == Some(&' ') {
            i += 1;
            n += 1;
        }
        n
    }

    /// The whitespace right before the current position contains a tab (the
    /// next token is separated by a tab, so it cannot set an indentation).
    fn tab_before(&self) -> bool {
        let mut i = self.pos;
        while i > self.line_start && is_blank(self.chars[i - 1]) {
            if self.chars[i - 1] == '\t' {
                return true;
            }
            i -= 1;
        }
        false
    }

    /// Only blanks between the line start and the current position.
    fn first_on_line(&self) -> bool {
        !self.content_on_line
    }

    fn is_document_marker(&self) -> bool {
        self.mark.column == 0
            && ((self.ch(0) == '-' && self.ch(1) == '-' && self.ch(2) == '-') || (self.ch(0) == '.' && self.ch(1) == '.' && self.ch(2) == '.'))
            && is_blankz(self.ch(3))
    }

    fn err(&self, mark: Mark, msg: impl Into<String>) -> Error {
        Error::new(ErrorKind::Syntax, mark, msg)
    }

    fn tab_err(&self, mark: Mark, msg: impl Into<String>) -> Error {
        Error::new(ErrorKind::Tab, mark, msg)
    }

    // ---- token queue ----

    pub fn peek(&mut self) -> Result<&Token> {
        if !self.token_available {
            self.fetch_more_tokens()?;
        }
        Ok(self.tokens.front().expect("token queue is not empty after fetch"))
    }

    pub fn skip_token(&mut self) {
        self.token_available = false;
        self.tokens_parsed += 1;
        if let Some(t) = self.tokens.pop_front() {
            if t.kind == TokenKind::StreamEnd {
                self.stream_end_produced = true;
            }
        }
    }

    pub fn next_token(&mut self) -> Result<Token> {
        self.peek()?;
        let t = self.tokens.front().cloned().expect("token");
        self.skip_token();
        Ok(t)
    }

    fn fetch_more_tokens(&mut self) -> Result<()> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        loop {
            let mut need_more = self.tokens.is_empty();
            if !need_more {
                self.stale_simple_keys()?;
                // possible keys are ordered by token number (deeper flow
                // levels were saved later), so the first one decides
                need_more = self.first_possible_key().is_some_and(|i| self.simple_keys[i].token_number == self.tokens_parsed);
            }
            if !need_more {
                break;
            }
            let r = self.fetch_next_token();
            if let Some(e) = &self.error {
                return Err(e.clone());
            }
            if let Err(e) = r {
                self.error = Some(e.clone());
                return Err(e);
            }
        }
        self.token_available = true;
        Ok(())
    }

    fn push(&mut self, kind: TokenKind, start: Mark, end: Mark) {
        self.tokens.push_back(Token { kind, start, end });
    }

    fn fetch_next_token(&mut self) -> Result<()> {
        if self.stream_end_produced {
            return Err(self.err(self.mark, "no tokens after the end of the stream"));
        }
        if !self.stream_start_produced {
            self.stream_start_produced = true;
            self.simple_key_allowed = true;
            self.simple_keys.push(SimpleKey::default());
            self.push(TokenKind::StreamStart, self.mark, self.mark);
            return Ok(());
        }
        self.scan_to_next_token()?;
        let json_like = core::mem::replace(&mut self.json_like, false);
        self.stale_simple_keys()?;
        self.unroll_indent(self.mark.column as isize);

        let c = self.ch(0);
        if is_z(c) && self.pos >= self.chars.len() {
            return self.fetch_stream_end();
        }

        // Indentation made of tabs, or flow content not indented enough.
        if self.first_on_line() && !self.is_document_marker() && !(c == '%' && self.mark.column == 0) {
            let sp = self.line_indent() as isize;
            if self.tab_before() && self.flow_level == 0 && sp <= self.indent {
                return Err(self.tab_err(self.mark, "tab character used as indentation"));
            }
            if self.flow_level > 0 && sp <= self.indent && self.indent >= 0 && !self.lenient_indent {
                return Err(self.err(self.mark, "flow content is not indented more than the enclosing block"));
            }
        }

        if self.mark.column == 0 && c == '%' {
            return self.fetch_directive();
        }
        if self.is_document_marker() {
            return self.fetch_document_indicator(c == '-');
        }
        match c {
            '[' => return self.fetch_flow_collection_start(TokenKind::FlowSequenceStart),
            '{' => return self.fetch_flow_collection_start(TokenKind::FlowMappingStart),
            ']' => return self.fetch_flow_collection_end(TokenKind::FlowSequenceEnd),
            '}' => return self.fetch_flow_collection_end(TokenKind::FlowMappingEnd),
            ',' => return self.fetch_flow_entry(),
            _ => {}
        }
        let c1 = self.ch(1);
        if c == '-' && is_blankz(c1) {
            return self.fetch_block_entry();
        }
        if c == '?' && is_blankz(c1) {
            return self.fetch_key();
        }
        if c == ':' && (is_blankz(c1) || (self.flow_level > 0 && (is_flow_indicator(c1) || json_like))) {
            return self.fetch_value();
        }
        match c {
            '*' => return self.fetch_anchor(true),
            '&' => return self.fetch_anchor(false),
            '!' => return self.fetch_tag(),
            '|' if self.flow_level == 0 => return self.fetch_block_scalar(true),
            '>' if self.flow_level == 0 => return self.fetch_block_scalar(false),
            '\'' => return self.fetch_flow_scalar(true),
            '"' => return self.fetch_flow_scalar(false),
            _ => {}
        }
        // ns-plain-first
        let indicator = "-?:,[]{}#&*!|>'\"%@`".contains(c);
        let plain_safe_next = !is_blankz(c1) && !(self.flow_level > 0 && is_flow_indicator(c1));
        if !(is_blankz(c) || indicator) || (matches!(c, '-' | '?' | ':') && plain_safe_next) {
            return self.fetch_plain_scalar();
        }
        let what = match c {
            '\t' => String::from("a tab character that cannot start any token"),
            '#' => String::from("'#' that is not preceded by whitespace (a comment needs a space before it)"),
            '@' | '`' => format!("reserved indicator '{c}' that cannot start a plain scalar"),
            _ => format!("character '{c}' that cannot start any token"),
        };
        Err(self.err(self.mark, format!("found {what}")))
    }

    fn scan_to_next_token(&mut self) -> Result<()> {
        loop {
            if self.mark.column == 0 && self.ch(0) == '\u{FEFF}' {
                self.skip();
            }
            while is_blank(self.ch(0)) {
                self.skip();
            }
            if self.ch(0) == '#' {
                let prev = if self.pos == 0 { ' ' } else { self.chars[self.pos - 1] };
                if is_blank(prev) || is_break(prev) || prev == '\u{FEFF}' || self.pos == 0 {
                    while !is_breakz(self.ch(0)) {
                        self.skip();
                    }
                }
            }
            if is_break(self.ch(0)) {
                self.read_break();
                if self.flow_level == 0 {
                    self.simple_key_allowed = true;
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    // ---- simple keys ----

    fn first_possible_key(&mut self) -> Option<usize> {
        while self.live_key < self.simple_keys.len() && !self.simple_keys[self.live_key].possible {
            self.live_key += 1;
        }
        (self.live_key < self.simple_keys.len()).then_some(self.live_key)
    }

    /// Keys that can no longer be implicit keys (on an earlier line, or more
    /// than 1024 characters back). Possible keys are ordered by position, so
    /// the stale ones are a prefix.
    fn stale_simple_keys(&mut self) -> Result<()> {
        let (line, pos) = (self.mark.line, self.pos);
        // at the end of input no ':' can follow, so every key is stale
        let end = pos >= self.chars.len();
        while let Some(i) = self.first_possible_key() {
            let k = self.simple_keys[i];
            // go-yaml v4 keeps a key possible across lines (a ':' on a later line
            // just cannot use it) and reports a required one where it is dropped
            let stale = if self.lenient_indent { end } else { end || k.mark.line < line || k.pos + 1024 < pos };
            if !stale {
                break;
            }
            if k.required {
                let at = if self.lenient_indent { self.mark } else { k.mark };
                return Err(self.err(at, "could not find expected ':' after this implicit key"));
            }
            self.simple_keys[i].possible = false;
        }
        Ok(())
    }

    fn save_simple_key(&mut self) -> Result<()> {
        let required = self.flow_level == 0 && self.indent == self.mark.column as isize;
        if self.simple_key_allowed {
            let k = SimpleKey {
                possible: true,
                required,
                token_number: self.tokens_parsed + self.tokens.len(),
                mark: self.mark,
                pos: self.pos,
                after_tab: self.tab_before(),
            };
            self.remove_simple_key()?;
            *self.simple_keys.last_mut().expect("simple key slot") = k;
            self.live_key = self.live_key.min(self.simple_keys.len() - 1);
        }
        Ok(())
    }

    fn remove_simple_key(&mut self) -> Result<()> {
        let at = self.mark;
        let lenient = self.lenient_indent;
        let k = self.simple_keys.last_mut().expect("simple key slot");
        if k.possible && k.required {
            let m = if lenient { at } else { k.mark };
            return Err(self.err(m, "could not find expected ':' after this implicit key"));
        }
        k.possible = false;
        Ok(())
    }

    // ---- indentation ----

    fn roll_indent(&mut self, column: isize, number: Option<usize>, kind: TokenKind, mark: Mark, after_tab: bool) -> Result<()> {
        if self.flow_level > 0 {
            return Ok(());
        }
        if self.indent < column {
            if after_tab {
                return Err(self.tab_err(mark, "tab character used as indentation of a block collection"));
            }
            self.indents.push(self.indent);
            self.indent = column;
            let t = Token { kind, start: mark, end: mark };
            match number {
                Some(n) => self.tokens.insert(n - self.tokens_parsed, t),
                None => self.tokens.push_back(t),
            }
        }
        Ok(())
    }

    fn unroll_indent(&mut self, column: isize) {
        if self.flow_level > 0 {
            return;
        }
        while self.indent > column {
            self.push(TokenKind::BlockEnd, self.mark, self.mark);
            self.indent = self.indents.pop().unwrap_or(-1);
        }
        while self.pending_explicit.last().is_some_and(|&c| c > self.indent) {
            self.pending_explicit.pop();
        }
    }

    // ---- fetchers ----

    fn fetch_stream_end(&mut self) -> Result<()> {
        // libyaml moves the mark to a new line here; the end of input keeps
        // its real position so that every mark matches its byte index.
        self.unroll_indent(-1);
        self.remove_simple_key()?;
        self.simple_key_allowed = false;
        self.push(TokenKind::StreamEnd, self.mark, self.mark);
        Ok(())
    }

    fn fetch_directive(&mut self) -> Result<()> {
        self.unroll_indent(-1);
        self.remove_simple_key()?;
        self.simple_key_allowed = false;
        let t = self.scan_directive()?;
        self.tokens.push_back(t);
        Ok(())
    }

    fn fetch_document_indicator(&mut self, start: bool) -> Result<()> {
        self.unroll_indent(-1);
        self.remove_simple_key()?;
        self.simple_key_allowed = false;
        let m = self.mark;
        self.skip_n(3);
        if !start {
            // l-document-suffix: only a comment may follow `...`
            let mut i = 0;
            while is_blank(self.ch(i)) {
                i += 1;
            }
            let c = self.ch(i);
            if !(is_breakz(c) || (c == '#' && i > 0)) {
                return Err(self.err(self.mark, "only a comment may follow the document end marker '...'"));
            }
        }
        let kind = if start { TokenKind::DocumentStart } else { TokenKind::DocumentEnd };
        self.push(kind, m, self.mark);
        Ok(())
    }

    fn fetch_flow_collection_start(&mut self, kind: TokenKind) -> Result<()> {
        self.save_simple_key()?;
        self.simple_keys.push(SimpleKey::default());
        self.flow_level += 1;
        if self.flow_level > self.max_flow_level {
            return Err(Error::new(ErrorKind::Limit, self.mark, format!("flow collections nested deeper than {}", self.max_flow_level)));
        }
        self.simple_key_allowed = true;
        let m = self.mark;
        self.skip();
        self.push(kind, m, self.mark);
        Ok(())
    }

    fn fetch_flow_collection_end(&mut self, kind: TokenKind) -> Result<()> {
        if self.flow_level == 0 {
            let c = self.ch(0);
            return Err(self.err(self.mark, format!("found '{c}' outside a flow collection")));
        }
        self.remove_simple_key()?;
        self.simple_keys.pop();
        self.flow_level -= 1;
        self.simple_key_allowed = false;
        let m = self.mark;
        self.skip();
        self.push(kind, m, self.mark);
        self.json_like = true;
        Ok(())
    }

    fn fetch_flow_entry(&mut self) -> Result<()> {
        if self.flow_level == 0 {
            return Err(self.err(self.mark, "found ',' outside a flow collection"));
        }
        self.remove_simple_key()?;
        self.simple_key_allowed = true;
        let m = self.mark;
        self.skip();
        self.push(TokenKind::FlowEntry, m, self.mark);
        Ok(())
    }

    fn fetch_block_entry(&mut self) -> Result<()> {
        if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return Err(self.err(self.mark, "block sequence entries are not allowed in this context"));
            }
            self.roll_indent(self.mark.column as isize, None, TokenKind::BlockSequenceStart, self.mark, self.tab_before())?;
        } else {
            return Err(self.err(self.mark, "'- ' (a block sequence entry) is not allowed inside a flow collection"));
        }
        self.remove_simple_key()?;
        self.simple_key_allowed = true;
        let m = self.mark;
        self.skip();
        self.push(TokenKind::BlockEntry, m, self.mark);
        Ok(())
    }

    fn fetch_key(&mut self) -> Result<()> {
        if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return Err(self.err(self.mark, "mapping keys are not allowed in this context"));
            }
            self.roll_indent(self.mark.column as isize, None, TokenKind::BlockMappingStart, self.mark, self.tab_before())?;
            let col = self.mark.column as isize;
            if self.pending_explicit.last() != Some(&col) {
                self.pending_explicit.push(col);
            }
        }
        self.remove_simple_key()?;
        self.simple_key_allowed = self.flow_level == 0;
        let m = self.mark;
        self.skip();
        self.push(TokenKind::Key, m, self.mark);
        Ok(())
    }

    fn fetch_value(&mut self) -> Result<()> {
        // go-yaml v4 (not libyaml) rejects a flow `:` that is no deeper than the block
        if self.lenient_indent && self.flow_level > 0 && (self.mark.column as isize) <= self.indent {
            return Err(self.err(self.mark, "mapping values are not allowed in this context"));
        }
        let k = *self.simple_keys.last().expect("simple key slot");
        if k.possible && (!self.lenient_indent || k.mark.line == self.mark.line) {
            let t = Token { kind: TokenKind::Key, start: k.mark, end: k.mark };
            self.tokens.insert(k.token_number - self.tokens_parsed, t);
            self.roll_indent(k.mark.column as isize, Some(k.token_number), TokenKind::BlockMappingStart, k.mark, k.after_tab)?;
            self.simple_keys.last_mut().expect("slot").possible = false;
            self.simple_key_allowed = false;
            // an implicit key ends a pending explicit entry at its column
            if self.flow_level == 0 && self.pending_explicit.last() == Some(&(k.mark.column as isize)) {
                self.pending_explicit.pop();
            }
        } else if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return Err(self.err(self.mark, "mapping values are not allowed in this context"));
            }
            let col = self.mark.column as isize;
            self.roll_indent(col, None, TokenKind::BlockMappingStart, self.mark, self.tab_before())?;
            // `:` answering a `?` at this column may be followed by a compact
            // collection (`? a\n: - b`); `:` with an empty implicit key may not
            // (`: - b` alone is invalid, the value needs a new line).
            if self.pending_explicit.last() == Some(&col) {
                self.pending_explicit.pop();
                self.simple_key_allowed = true;
            } else {
                self.simple_key_allowed = false;
            }
        } else {
            self.simple_key_allowed = false;
        }
        let m = self.mark;
        self.skip();
        self.push(TokenKind::Value, m, self.mark);
        Ok(())
    }

    fn fetch_anchor(&mut self, alias: bool) -> Result<()> {
        self.save_simple_key()?;
        self.simple_key_allowed = false;
        let m = self.mark;
        self.skip();
        let mut name = String::new();
        while !is_blankz(self.ch(0)) && !is_flow_indicator(self.ch(0)) {
            name.push(self.ch(0));
            self.skip();
        }
        if name.is_empty() {
            let what = if alias { "alias" } else { "anchor" };
            return Err(self.err(m, format!("{what} name is empty")));
        }
        let kind = if alias { TokenKind::Alias(name) } else { TokenKind::Anchor(name) };
        self.push(kind, m, self.mark);
        Ok(())
    }

    fn fetch_tag(&mut self) -> Result<()> {
        self.save_simple_key()?;
        self.simple_key_allowed = false;
        let m = self.mark;
        let (handle, suffix);
        if self.ch(1) == '<' {
            self.skip_n(2);
            suffix = self.scan_uri(true, m)?;
            if self.ch(0) != '>' {
                return Err(self.err(self.mark, "did not find the expected '>' closing a verbatim tag"));
            }
            if suffix.is_empty() {
                return Err(self.err(m, "verbatim tag is empty"));
            }
            self.skip();
            handle = String::new();
        } else {
            // '!' word* '!'?  -> a named or secondary handle, or the primary
            // handle followed by the start of the suffix.
            let mut i = 1;
            while is_word(self.ch(i)) {
                i += 1;
            }
            if self.ch(i) == '!' {
                let mut h = String::new();
                for _ in 0..=i {
                    h.push(self.ch(0));
                    self.skip();
                }
                handle = h;
                suffix = self.scan_uri(false, m)?;
                if suffix.is_empty() {
                    return Err(self.err(m, format!("tag {handle} has no suffix")));
                }
            } else {
                self.skip();
                handle = String::from("!");
                suffix = self.scan_uri(false, m)?;
            }
        }
        let c = self.ch(0);
        if !(is_blankz(c) || (self.flow_level > 0 && is_flow_indicator(c))) {
            return Err(self.err(self.mark, format!("found '{c}' after a tag (expected whitespace)")));
        }
        self.push(TokenKind::Tag(handle, suffix), m, self.mark);
        Ok(())
    }

    /// URI characters with %-escapes decoded. `verbatim` allows `!` and flow
    /// indicators (ns-uri-char); otherwise ns-tag-char.
    fn scan_uri(&mut self, verbatim: bool, start: Mark) -> Result<String> {
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let c = self.ch(0);
            if c == '%' {
                if !(is_hex(self.ch(1)) && is_hex(self.ch(2))) {
                    return Err(self.err(self.mark, "invalid %-escape in a tag (expected two hex digits)"));
                }
                let v = (self.ch(1).to_digit(16).unwrap() * 16 + self.ch(2).to_digit(16).unwrap()) as u8;
                bytes.push(v);
                self.skip_n(3);
                continue;
            }
            let ok = is_uri_char(c) && (verbatim || (c != '!' && !is_flow_indicator(c)));
            if !ok {
                break;
            }
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            self.skip();
        }
        String::from_utf8(bytes).map_err(|_| self.err(start, "%-escapes in a tag do not form UTF-8"))
    }

    fn scan_directive(&mut self) -> Result<Token> {
        let m = self.mark;
        self.skip();
        let mut name = String::new();
        while !is_blankz(self.ch(0)) {
            name.push(self.ch(0));
            self.skip();
        }
        if name.is_empty() {
            return Err(self.err(m, "directive name is empty"));
        }
        let kind = match name.as_str() {
            "YAML" => {
                self.skip_separation(m, "%YAML needs a version")?;
                let major = self.scan_version_number()?;
                if self.ch(0) != '.' {
                    return Err(self.err(self.mark, "%YAML version must be <major>.<minor>"));
                }
                self.skip();
                let minor = self.scan_version_number()?;
                TokenKind::VersionDirective(major, minor)
            }
            "TAG" => {
                self.skip_separation(m, "%TAG needs a handle and a prefix")?;
                let handle = self.scan_directive_handle()?;
                self.skip_separation(m, "%TAG needs a prefix after the handle")?;
                let pm = self.mark;
                let prefix = self.scan_uri(true, pm)?;
                if prefix.is_empty() {
                    return Err(self.err(pm, "%TAG prefix is empty"));
                }
                if prefix.starts_with(['[', ']', '{', '}', ',']) {
                    return Err(self.err(pm, "%TAG prefix cannot start with a flow indicator"));
                }
                TokenKind::TagDirective(handle, prefix)
            }
            _ => {
                if self.lenient_indent {
                    // libyaml knows only %YAML and %TAG
                    return Err(self.err(m, "found unknown directive name"));
                }
                // Reserved directive: parameters are any non-space runs.
                loop {
                    while is_blank(self.ch(0)) {
                        self.skip();
                    }
                    if self.ch(0) == '#' || is_breakz(self.ch(0)) {
                        break;
                    }
                    while !is_blankz(self.ch(0)) {
                        self.skip();
                    }
                }
                TokenKind::ReservedDirective
            }
        };
        let end = self.mark;
        // s-l-comments
        let mut sep = self.pos > 0 && is_blank(self.chars[self.pos - 1]);
        while is_blank(self.ch(0)) {
            sep = true;
            self.skip();
        }
        if self.ch(0) == '#' && sep {
            while !is_breakz(self.ch(0)) {
                self.skip();
            }
        }
        if !is_breakz(self.ch(0)) {
            return Err(self.err(self.mark, "did not find expected comment or line break after a directive"));
        }
        Ok(Token { kind, start: m, end })
    }

    fn skip_separation(&mut self, m: Mark, msg: &str) -> Result<()> {
        if !is_blank(self.ch(0)) {
            return Err(self.err(m, String::from(msg)));
        }
        while is_blank(self.ch(0)) {
            self.skip();
        }
        Ok(())
    }

    fn scan_version_number(&mut self) -> Result<u32> {
        let mut v: u32 = 0;
        let mut n = 0;
        while self.ch(0).is_ascii_digit() {
            n += 1;
            if n > 9 {
                return Err(self.err(self.mark, "%YAML version number is too long"));
            }
            v = v * 10 + self.ch(0).to_digit(10).unwrap();
            self.skip();
        }
        if n == 0 {
            return Err(self.err(self.mark, "%YAML version must be <major>.<minor> digits"));
        }
        Ok(v)
    }

    fn scan_directive_handle(&mut self) -> Result<String> {
        let m = self.mark;
        if self.ch(0) != '!' {
            return Err(self.err(m, "%TAG handle must start with '!'"));
        }
        let mut h = String::from("!");
        self.skip();
        while is_word(self.ch(0)) {
            h.push(self.ch(0));
            self.skip();
        }
        if self.ch(0) == '!' {
            h.push('!');
            self.skip();
        } else if h.len() > 1 {
            return Err(self.err(m, "%TAG handle must end with '!'"));
        }
        if !is_blank(self.ch(0)) {
            return Err(self.err(self.mark, "%TAG handle must be followed by whitespace"));
        }
        Ok(h)
    }

    // ---- scalars ----

    fn fetch_block_scalar(&mut self, literal: bool) -> Result<()> {
        if self.first_on_line() && self.mark.column as isize <= self.indent {
            // At the indentation of the enclosing block collection only an
            // entry ('-', '?', ':' or a key) may start a line.
            return Err(self.err(self.mark, "block scalar is not indented more than its parent collection"));
        }
        self.remove_simple_key()?;
        self.simple_key_allowed = true;
        let t = self.scan_block_scalar(literal)?;
        self.tokens.push_back(t);
        Ok(())
    }

    fn scan_block_scalar(&mut self, literal: bool) -> Result<Token> {
        let start = self.mark;
        self.skip();
        let mut chomping = 0i8;
        let mut increment: usize = 0;
        let c = self.ch(0);
        if c == '+' || c == '-' {
            chomping = if c == '+' { 1 } else { -1 };
            self.skip();
            if self.ch(0).is_ascii_digit() {
                if self.ch(0) == '0' {
                    return Err(self.err(self.mark, "block scalar indentation indicator must be 1-9"));
                }
                increment = self.ch(0).to_digit(10).unwrap() as usize;
                self.skip();
            }
        } else if c.is_ascii_digit() {
            if c == '0' {
                return Err(self.err(self.mark, "block scalar indentation indicator must be 1-9"));
            }
            increment = c.to_digit(10).unwrap() as usize;
            self.skip();
            let c = self.ch(0);
            if c == '+' || c == '-' {
                chomping = if c == '+' { 1 } else { -1 };
                self.skip();
            }
        }
        let mut sep = false;
        while is_blank(self.ch(0)) {
            sep = true;
            self.skip();
        }
        if self.ch(0) == '#' {
            if !sep {
                return Err(self.err(self.mark, "a comment after a block scalar header needs whitespace before '#'"));
            }
            while !is_breakz(self.ch(0)) {
                self.skip();
            }
        }
        if !is_breakz(self.ch(0)) {
            return Err(self.err(self.mark, "did not find expected comment or line break after a block scalar header"));
        }
        if is_break(self.ch(0)) {
            self.read_break();
        } else {
            // the input ends on the header line: no content lines at all
            let style = if literal { ScalarStyle::Literal } else { ScalarStyle::Folded };
            return Ok(Token { kind: TokenKind::Scalar(style, String::new()), start, end: self.mark });
        }
        let mut end = self.mark;
        let parent = self.indent;
        let mut indent: Option<usize> = if increment > 0 { Some(if parent >= 0 { parent as usize + increment } else { increment - 1 }) } else { None };
        let mut string = String::new();
        let mut leading_break = String::new();
        let mut trailing_breaks = String::new();
        self.block_scalar_breaks(&mut indent, &mut trailing_breaks, start, &mut end)?;
        let indent = indent.expect("indent is set");
        let mut leading_blank = false;
        while self.mark.column == indent && !(is_z(self.ch(0)) && self.pos >= self.chars.len()) {
            if self.is_document_marker() {
                break;
            }
            let trailing_blank = is_blank(self.ch(0));
            if !literal && leading_break.starts_with('\n') && !leading_blank && !trailing_blank {
                if trailing_breaks.is_empty() {
                    string.push(' ');
                }
                leading_break.clear();
            } else {
                string.push_str(&leading_break);
                leading_break.clear();
            }
            string.push_str(&trailing_breaks);
            trailing_breaks.clear();
            leading_blank = is_blank(self.ch(0));
            while !is_breakz(self.ch(0)) {
                string.push(self.ch(0));
                self.skip();
            }
            if is_z(self.ch(0)) && self.pos >= self.chars.len() {
                // the end of the input ends the last line like a line break
                leading_break.push('\n');
                break;
            }
            leading_break.push(self.read_break());
            let mut ind = Some(indent);
            self.block_scalar_breaks(&mut ind, &mut trailing_breaks, start, &mut end)?;
        }
        if chomping != -1 {
            string.push_str(&leading_break);
        }
        if chomping == 1 {
            string.push_str(&trailing_breaks);
        }
        let style = if literal { ScalarStyle::Literal } else { ScalarStyle::Folded };
        Ok(Token { kind: TokenKind::Scalar(style, string), start, end })
    }

    /// Leading or trailing empty lines of a block scalar; determines the
    /// content indentation when it is not given.
    fn block_scalar_breaks(&mut self, indent: &mut Option<usize>, breaks: &mut String, start: Mark, end: &mut Mark) -> Result<()> {
        let auto = indent.is_none();
        let mut max_empty = 0usize;
        *end = self.mark;
        loop {
            // Empty lines hold only spaces up to the indentation. A tab there
            // either starts content (auto-detection: the line is the first
            // non-empty one) or ends the scalar (the scanner then checks it).
            while indent.is_none_or(|i| self.mark.column < i) && self.ch(0) == ' ' {
                self.skip();
            }
            if self.ch(0) == '\t' && indent.is_none_or(|i| self.mark.column < i) {
                // In auto-detection a tab after more spaces than the parent's
                // indentation starts the first content line; anywhere else it
                // would be indentation.
                if !(indent.is_none() && (self.mark.column as isize) > self.indent) {
                    return Err(self.tab_err(self.mark, "tab character used as indentation in a block scalar"));
                }
            }
            let eof = is_z(self.ch(0)) && self.pos >= self.chars.len();
            if eof && self.mark.column > 0 {
                // a last line of spaces without a line break
                if indent.is_none() && self.mark.column > max_empty {
                    max_empty = self.mark.column;
                }
                breaks.push('\n');
                *end = self.mark;
                break;
            }
            if !is_break(self.ch(0)) {
                break;
            }
            if indent.is_none() && self.mark.column > max_empty {
                max_empty = self.mark.column;
            }
            breaks.push(self.read_break());
            *end = self.mark;
        }
        if auto {
            let col = self.mark.column;
            let at_end = is_z(self.ch(0)) && self.pos >= self.chars.len();
            // The first non-empty line counts even when it is a document
            // marker that ends the scalar (the reference parser agrees).
            let first_line_here = !at_end && (col as isize) > self.indent;
            let content = first_line_here && !self.is_document_marker();
            if first_line_here && max_empty > col {
                return Err(self.err(start, "a leading empty line of this block scalar has more spaces than its first content line"));
            }
            let min = if self.indent >= 0 { self.indent as usize + 1 } else { 0 };
            let mut ind = if content { col } else { max_empty };
            if ind < min {
                ind = min;
            }
            if !content && ind < max_empty {
                ind = max_empty;
            }
            *indent = Some(ind);
        }
        Ok(())
    }

    fn fetch_flow_scalar(&mut self, single: bool) -> Result<()> {
        self.save_simple_key()?;
        self.simple_key_allowed = false;
        let t = self.scan_flow_scalar(single)?;
        self.tokens.push_back(t);
        self.json_like = true;
        Ok(())
    }

    fn scan_flow_scalar(&mut self, single: bool) -> Result<Token> {
        let start = self.mark;
        self.in_quoted = true;
        self.skip();
        let r = self.scan_flow_scalar_body(single, start);
        self.in_quoted = false;
        let string = r?;
        // closing quote
        self.skip();
        let style = if single { ScalarStyle::SingleQuoted } else { ScalarStyle::DoubleQuoted };
        Ok(Token { kind: TokenKind::Scalar(style, string), start, end: self.mark })
    }

    fn scan_flow_scalar_body(&mut self, single: bool, start: Mark) -> Result<String> {
        let quote = if single { '\'' } else { '"' };
        let mut string = String::new();
        let mut whitespaces = String::new();
        let mut trailing_breaks = String::new();
        let mut leading_break: Option<char>;
        loop {
            if self.is_document_marker() {
                return Err(self.err(self.mark, "found a document marker inside a quoted scalar"));
            }
            if is_z(self.ch(0)) && self.pos >= self.chars.len() {
                return Err(self.err(start, "found end of stream inside a quoted scalar"));
            }
            let mut leading_blanks = false;
            leading_break = None;
            while !is_blankz(self.ch(0)) || (is_z(self.ch(0)) && self.pos < self.chars.len()) {
                let c = self.ch(0);
                if single && c == '\'' && self.ch(1) == '\'' {
                    string.push('\'');
                    self.skip_n(2);
                } else if c == quote {
                    break;
                } else if !single && c == '\\' && is_break(self.ch(1)) {
                    self.skip();
                    self.read_break();
                    leading_blanks = true;
                    break;
                } else if !single && c == '\\' {
                    let m = self.mark;
                    let e = self.ch(1);
                    let simple = match e {
                        '0' => Some('\0'),
                        'a' => Some('\x07'),
                        'b' => Some('\x08'),
                        't' | '\t' => Some('\t'),
                        'n' => Some('\n'),
                        'v' => Some('\x0B'),
                        'f' => Some('\x0C'),
                        'r' => Some('\r'),
                        'e' => Some('\x1B'),
                        ' ' => Some(' '),
                        '"' => Some('"'),
                        '/' => Some('/'),
                        '\\' => Some('\\'),
                        'N' => Some('\u{85}'),
                        '_' => Some('\u{A0}'),
                        'L' => Some('\u{2028}'),
                        'P' => Some('\u{2029}'),
                        _ => None,
                    };
                    if let Some(ch) = simple {
                        string.push(ch);
                        self.skip_n(2);
                    } else {
                        let len = match e {
                            'x' => 2,
                            'u' => 4,
                            'U' => 8,
                            _ => return Err(self.err(m, format!("unknown escape sequence '\\{e}' in a double-quoted scalar"))),
                        };
                        let mut v: u32 = 0;
                        for k in 0..len {
                            let d = self.ch(2 + k);
                            if !is_hex(d) {
                                return Err(self.err(m, format!("escape '\\{e}' needs {len} hex digits")));
                            }
                            v = v * 16 + d.to_digit(16).unwrap();
                        }
                        match char::from_u32(v) {
                            Some(ch) => string.push(ch),
                            None => return Err(self.err(m, format!("escape '\\{e}' gives U+{v:X}, which is not a Unicode scalar value"))),
                        }
                        self.skip_n(2 + len);
                    }
                } else {
                    string.push(c);
                    self.skip();
                }
            }
            if self.ch(0) == quote {
                break;
            }
            // whitespace and line breaks
            while is_blank(self.ch(0)) || is_break(self.ch(0)) {
                if is_blank(self.ch(0)) {
                    if !leading_blanks {
                        whitespaces.push(self.ch(0));
                    }
                    self.skip();
                } else {
                    let b = self.read_break();
                    if !leading_blanks {
                        whitespaces.clear();
                        leading_break = Some(b);
                        leading_blanks = true;
                    } else {
                        trailing_breaks.push(b);
                    }
                }
            }
            if leading_blanks {
                // a continuation line: indentation must be deeper than the
                // enclosing block (s-flow-line-prefix)
                if !(is_z(self.ch(0)) && self.pos >= self.chars.len()) && self.indent >= 0 && (self.line_indent() as isize) <= self.indent && !self.lenient_indent {
                    return Err(self.err(self.mark, "continuation line of a quoted scalar is not indented enough"));
                }
                match leading_break {
                    Some(_) => {
                        if trailing_breaks.is_empty() {
                            string.push(' ');
                        } else {
                            string.push_str(&trailing_breaks);
                        }
                    }
                    None => string.push_str(&trailing_breaks),
                }
                trailing_breaks.clear();
            } else {
                string.push_str(&whitespaces);
            }
            whitespaces.clear();
        }
        Ok(string)
    }

    fn fetch_plain_scalar(&mut self) -> Result<()> {
        self.save_simple_key()?;
        self.simple_key_allowed = false;
        let t = self.scan_plain_scalar()?;
        self.tokens.push_back(t);
        Ok(())
    }

    fn scan_plain_scalar(&mut self) -> Result<Token> {
        let start = self.mark;
        let mut end = self.mark;
        let indent = self.indent + 1;
        let mut string = String::new();
        let mut leading_break: Option<char> = None;
        let mut trailing_breaks = String::new();
        let mut whitespaces = String::new();
        let mut leading_blanks = false;
        loop {
            if self.is_document_marker() {
                break;
            }
            if self.ch(0) == '#' {
                break;
            }
            while !is_blankz(self.ch(0)) {
                let c = self.ch(0);
                if c == ':' {
                    let c1 = self.ch(1);
                    if is_blankz(c1) || (self.flow_level > 0 && is_flow_indicator(c1)) {
                        break;
                    }
                }
                if self.flow_level > 0 && is_flow_indicator(c) {
                    break;
                }
                if leading_blanks || !whitespaces.is_empty() {
                    if leading_blanks {
                        if leading_break.is_some() && trailing_breaks.is_empty() {
                            string.push(' ');
                        } else {
                            string.push_str(&trailing_breaks);
                        }
                        trailing_breaks.clear();
                        leading_break = None;
                        leading_blanks = false;
                    } else {
                        string.push_str(&whitespaces);
                        whitespaces.clear();
                    }
                }
                string.push(c);
                self.skip();
                end = self.mark;
            }
            if !(is_blank(self.ch(0)) || is_break(self.ch(0))) {
                break;
            }
            while is_blank(self.ch(0)) || is_break(self.ch(0)) {
                if is_blank(self.ch(0)) {
                    if !leading_blanks {
                        whitespaces.push(self.ch(0));
                    }
                    self.skip();
                } else {
                    let b = self.read_break();
                    if !leading_blanks {
                        whitespaces.clear();
                        leading_break = Some(b);
                        leading_blanks = true;
                    } else {
                        trailing_breaks.push(b);
                    }
                }
            }
            if self.flow_level == 0 && (self.mark.column as isize) < indent {
                break;
            }
            if leading_blanks {
                let c = self.ch(0);
                let content = !(c == '#' || (is_z(c) && self.pos >= self.chars.len()) || self.is_document_marker());
                if content && (self.line_indent() as isize) < indent && self.indent >= 0 && !(self.lenient_indent && self.flow_level > 0) {
                    if self.flow_level == 0 {
                        return Err(self.tab_err(self.mark, "tab character used as indentation"));
                    }
                    return Err(self.err(self.mark, "flow content is not indented more than the enclosing block"));
                }
            }
        }
        if leading_blanks {
            self.simple_key_allowed = true;
        }
        Ok(Token { kind: TokenKind::Scalar(ScalarStyle::Plain, string), start, end })
    }
}
