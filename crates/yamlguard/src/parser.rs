//! Event parser: a state machine over scanner tokens (YAML 1.2.2 chapter 9
//! streams/documents, chapters 7-8 node structure).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Limits;
use crate::error::{Error, ErrorKind, Mark, Result};
use crate::event::{Event, EventKind};
use crate::scanner::{ScalarStyle, Scanner, Token, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    StreamStart,
    DocumentStart,
    DocumentContent,
    DocumentEnd,
    BlockNode,
    BlockSequenceFirstEntry,
    BlockSequenceEntry,
    IndentlessSequenceEntry,
    BlockMappingFirstKey,
    BlockMappingKey,
    BlockMappingValue,
    FlowSequenceFirstEntry,
    FlowSequenceEntry,
    FlowSequenceEntryMappingKey,
    FlowSequenceEntryMappingValue,
    FlowSequenceEntryMappingEnd,
    FlowMappingFirstKey,
    FlowMappingKey,
    FlowMappingValue,
    End,
}

/// A pull parser: an iterator of [`Event`]s. After the first error it yields
/// nothing more.
pub struct Parser {
    scanner: Scanner,
    state: State,
    states: Vec<State>,
    tags: Vec<(String, String)>,
    /// No document has started yet.
    first_document: bool,
    /// The previous document ended with `...` (a bare document or directives
    /// may follow).
    explicit_end: bool,
    depth: usize,
    max_depth: usize,
    failed: bool,
}

fn is(t: &Token, k: &TokenKind) -> bool {
    core::mem::discriminant(&t.kind) == core::mem::discriminant(k)
}

impl Parser {
    /// Parse text (it may start with a byte order mark).
    pub fn new(text: &str) -> Result<Parser> {
        Parser::with_limits(text, &Limits::default())
    }

    pub fn with_limits(text: &str, limits: &Limits) -> Result<Parser> {
        let chars = crate::input::chars(text)?;
        Ok(Parser {
            scanner: Scanner::new(chars, limits.max_depth),
            state: State::StreamStart,
            states: Vec::new(),
            tags: Vec::new(),
            first_document: true,
            explicit_end: false,
            depth: 0,
            max_depth: limits.max_depth,
            failed: false,
        })
    }

    fn err(&self, mark: Mark, msg: impl Into<String>) -> Error {
        Error::new(ErrorKind::Syntax, mark, msg)
    }

    fn peek(&mut self) -> Result<Token> {
        self.scanner.peek().cloned()
    }

    fn ev(kind: EventKind, start: Mark, end: Mark) -> Event {
        Event { kind, start, end }
    }

    fn empty_scalar(mark: Mark) -> Event {
        Parser::ev(EventKind::Scalar { anchor: None, tag: None, value: String::new(), style: ScalarStyle::Plain }, mark, mark)
    }

    fn pop_state(&mut self) -> State {
        self.states.pop().unwrap_or(State::End)
    }

    fn enter(&mut self, mark: Mark) -> Result<()> {
        self.depth += 1;
        if self.depth > self.max_depth {
            return Err(Error::new(ErrorKind::Limit, mark, format!("collections nested deeper than {}", self.max_depth)));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Next event, or `None` after the stream end (or an error).
    pub fn next_event(&mut self) -> Option<Result<Event>> {
        if self.failed || self.state == State::End {
            return None;
        }
        match self.step() {
            Ok(e) => Some(Ok(e)),
            Err(e) => {
                self.failed = true;
                Some(Err(e))
            }
        }
    }

    fn step(&mut self) -> Result<Event> {
        match self.state {
            State::StreamStart => {
                let t = self.scanner.next_token()?;
                debug_assert!(t.kind == TokenKind::StreamStart);
                self.state = State::DocumentStart;
                Ok(Parser::ev(EventKind::StreamStart, t.start, t.end))
            }
            State::DocumentStart => self.document_start(),
            State::DocumentContent => {
                let t = self.peek()?;
                match t.kind {
                    TokenKind::VersionDirective(..)
                    | TokenKind::TagDirective(..)
                    | TokenKind::ReservedDirective
                    | TokenKind::DocumentStart
                    | TokenKind::DocumentEnd
                    | TokenKind::StreamEnd => {
                        self.state = self.pop_state();
                        Ok(Parser::empty_scalar(t.start))
                    }
                    _ => self.node(true, false),
                }
            }
            State::DocumentEnd => {
                let t = self.peek()?;
                let (start, mut end) = (t.start, t.start);
                let explicit = t.kind == TokenKind::DocumentEnd;
                if explicit {
                    end = t.end;
                    self.scanner.skip_token();
                }
                self.explicit_end = explicit;
                self.tags.clear();
                self.state = State::DocumentStart;
                Ok(Parser::ev(EventKind::DocumentEnd { explicit }, start, end))
            }
            State::BlockNode => self.node(true, false),
            State::BlockSequenceFirstEntry => {
                self.scanner.skip_token();
                self.block_sequence_entry()
            }
            State::BlockSequenceEntry => self.block_sequence_entry(),
            State::IndentlessSequenceEntry => self.indentless_sequence_entry(),
            State::BlockMappingFirstKey => {
                self.scanner.skip_token();
                self.block_mapping_key()
            }
            State::BlockMappingKey => self.block_mapping_key(),
            State::BlockMappingValue => self.block_mapping_value(),
            State::FlowSequenceFirstEntry => {
                self.scanner.skip_token();
                self.flow_sequence_entry(true)
            }
            State::FlowSequenceEntry => self.flow_sequence_entry(false),
            State::FlowSequenceEntryMappingKey => self.flow_sequence_entry_mapping_key(),
            State::FlowSequenceEntryMappingValue => self.flow_sequence_entry_mapping_value(),
            State::FlowSequenceEntryMappingEnd => {
                let t = self.peek()?;
                self.state = State::FlowSequenceEntry;
                self.leave();
                Ok(Parser::ev(EventKind::MappingEnd, t.start, t.start))
            }
            State::FlowMappingFirstKey => {
                self.scanner.skip_token();
                self.flow_mapping_key(true)
            }
            State::FlowMappingKey => self.flow_mapping_key(false),
            State::FlowMappingValue => self.flow_mapping_value(),
            State::End => Err(self.err(self.scanner.mark(), "parser called after the end of the stream")),
        }
    }

    fn document_start(&mut self) -> Result<Event> {
        // Skip extra `...` markers (l-document-suffix+).
        loop {
            let t = self.peek()?;
            if t.kind == TokenKind::DocumentEnd {
                self.scanner.skip_token();
                self.explicit_end = true;
            } else {
                break;
            }
        }
        let t = self.peek()?;
        match t.kind {
            TokenKind::StreamEnd => {
                self.scanner.skip_token();
                self.state = State::End;
                Ok(Parser::ev(EventKind::StreamEnd, t.start, t.end))
            }
            TokenKind::VersionDirective(..) | TokenKind::TagDirective(..) | TokenKind::ReservedDirective | TokenKind::DocumentStart => {
                let is_directive = t.kind != TokenKind::DocumentStart;
                if is_directive && !(self.first_document || self.explicit_end) {
                    return Err(Error::new(
                        ErrorKind::Directive,
                        t.start,
                        "a directive must follow the document end marker '...' of the previous document",
                    ));
                }
                let start = t.start;
                let (version, tags) = self.directives()?;
                let t = self.peek()?;
                if t.kind != TokenKind::DocumentStart {
                    return Err(self.err(t.start, "did not find expected '---' after directives"));
                }
                self.scanner.skip_token();
                self.first_document = false;
                self.explicit_end = false;
                self.states.push(State::DocumentEnd);
                self.state = State::DocumentContent;
                Ok(Parser::ev(EventKind::DocumentStart { explicit: true, version, tags }, start, t.end))
            }
            _ => {
                if !(self.first_document || self.explicit_end) {
                    return Err(self.err(t.start, "did not find expected '---' (only one node may be at the top of a document)"));
                }
                self.first_document = false;
                self.explicit_end = false;
                self.tags.clear();
                self.states.push(State::DocumentEnd);
                self.state = State::BlockNode;
                Ok(Parser::ev(EventKind::DocumentStart { explicit: false, version: None, tags: Vec::new() }, t.start, t.start))
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn directives(&mut self) -> Result<(Option<(u32, u32)>, Vec<(String, String)>)> {
        let mut version = None;
        let mut tags: Vec<(String, String)> = Vec::new();
        loop {
            let t = self.peek()?;
            match t.kind {
                TokenKind::VersionDirective(major, minor) => {
                    if version.is_some() {
                        return Err(Error::new(ErrorKind::Directive, t.start, "found a second %YAML directive in one document"));
                    }
                    if major != 1 {
                        return Err(Error::new(ErrorKind::Directive, t.start, format!("unsupported YAML version {major}.{minor} (major version must be 1)")));
                    }
                    version = Some((major, minor));
                }
                TokenKind::TagDirective(ref h, ref p) => {
                    if tags.iter().any(|(th, _)| th == h) {
                        return Err(Error::new(ErrorKind::Directive, t.start, format!("found a second %TAG directive for handle {h}")));
                    }
                    tags.push((h.clone(), p.clone()));
                }
                TokenKind::ReservedDirective => {}
                _ => break,
            }
            self.scanner.skip_token();
        }
        self.tags = tags.clone();
        Ok((version, tags))
    }

    fn resolve_tag(&self, handle: &str, suffix: &str, mark: Mark) -> Result<String> {
        if handle.is_empty() {
            return Ok(String::from(suffix));
        }
        if handle == "!" && suffix.is_empty() {
            return Ok(String::from("!"));
        }
        for (h, p) in &self.tags {
            if h == handle {
                let mut s = p.clone();
                s.push_str(suffix);
                return Ok(s);
            }
        }
        match handle {
            "!" => Ok(format!("!{suffix}")),
            "!!" => Ok(format!("tag:yaml.org,2002:{suffix}")),
            _ => Err(Error::new(ErrorKind::Directive, mark, format!("tag handle {handle} is not declared by a %TAG directive"))),
        }
    }

    fn node(&mut self, block: bool, indentless_sequence: bool) -> Result<Event> {
        let t = self.peek()?;
        if let TokenKind::Alias(name) = t.kind {
            self.state = self.pop_state();
            self.scanner.skip_token();
            return Ok(Parser::ev(EventKind::Alias { anchor: name }, t.start, t.end));
        }
        let start = t.start;
        let mut end = t.start;
        let mut anchor: Option<String> = None;
        let mut tag: Option<String> = None;
        loop {
            let t = self.peek()?;
            match t.kind {
                TokenKind::Anchor(ref a) if anchor.is_none() => {
                    anchor = Some(a.clone());
                    end = t.end;
                    self.scanner.skip_token();
                }
                TokenKind::Tag(ref h, ref s) if tag.is_none() => {
                    tag = Some(self.resolve_tag(h, s, t.start)?);
                    end = t.end;
                    self.scanner.skip_token();
                }
                _ => break,
            }
        }
        let t = self.peek()?;
        let has_props = anchor.is_some() || tag.is_some();
        if indentless_sequence && t.kind == TokenKind::BlockEntry {
            self.enter(t.start)?;
            self.state = State::IndentlessSequenceEntry;
            return Ok(Parser::ev(EventKind::SequenceStart { anchor, tag, flow: false }, start, t.end));
        }
        match t.kind {
            TokenKind::Scalar(style, value) => {
                self.state = self.pop_state();
                self.scanner.skip_token();
                Ok(Parser::ev(EventKind::Scalar { anchor, tag, value, style }, start, t.end))
            }
            TokenKind::FlowSequenceStart => {
                self.enter(t.start)?;
                self.state = State::FlowSequenceFirstEntry;
                Ok(Parser::ev(EventKind::SequenceStart { anchor, tag, flow: true }, start, t.end))
            }
            TokenKind::FlowMappingStart => {
                self.enter(t.start)?;
                self.state = State::FlowMappingFirstKey;
                Ok(Parser::ev(EventKind::MappingStart { anchor, tag, flow: true }, start, t.end))
            }
            TokenKind::BlockSequenceStart if block => {
                self.enter(t.start)?;
                self.state = State::BlockSequenceFirstEntry;
                Ok(Parser::ev(EventKind::SequenceStart { anchor, tag, flow: false }, start, t.end))
            }
            TokenKind::BlockMappingStart if block => {
                self.enter(t.start)?;
                self.state = State::BlockMappingFirstKey;
                Ok(Parser::ev(EventKind::MappingStart { anchor, tag, flow: false }, start, t.end))
            }
            TokenKind::Alias(_) if has_props => Err(self.err(t.start, "an alias cannot have an anchor or a tag")),
            _ if has_props => {
                self.state = self.pop_state();
                Ok(Parser::ev(EventKind::Scalar { anchor, tag, value: String::new(), style: ScalarStyle::Plain }, start, end))
            }
            _ => {
                let what = describe(&t.kind);
                Err(self.err(t.start, format!("did not find expected node content (found {what})")))
            }
        }
    }

    fn block_sequence_entry(&mut self) -> Result<Event> {
        let t = self.peek()?;
        match t.kind {
            TokenKind::BlockEntry => {
                let m = t.end;
                self.scanner.skip_token();
                let t = self.peek()?;
                if is(&t, &TokenKind::BlockEntry) || is(&t, &TokenKind::BlockEnd) {
                    self.state = State::BlockSequenceEntry;
                    Ok(Parser::empty_scalar(m))
                } else {
                    self.states.push(State::BlockSequenceEntry);
                    self.node(true, false)
                }
            }
            TokenKind::BlockEnd => {
                self.state = self.pop_state();
                self.scanner.skip_token();
                self.leave();
                Ok(Parser::ev(EventKind::SequenceEnd, t.start, t.end))
            }
            _ => Err(self.err(t.start, format!("did not find expected '-' in a block sequence (found {})", describe(&t.kind)))),
        }
    }

    fn indentless_sequence_entry(&mut self) -> Result<Event> {
        let t = self.peek()?;
        if t.kind == TokenKind::BlockEntry {
            let m = t.end;
            self.scanner.skip_token();
            let t = self.peek()?;
            if matches!(t.kind, TokenKind::BlockEntry | TokenKind::Key | TokenKind::Value | TokenKind::BlockEnd) {
                self.state = State::IndentlessSequenceEntry;
                Ok(Parser::empty_scalar(m))
            } else {
                self.states.push(State::IndentlessSequenceEntry);
                self.node(true, false)
            }
        } else {
            self.state = self.pop_state();
            self.leave();
            Ok(Parser::ev(EventKind::SequenceEnd, t.start, t.start))
        }
    }

    fn block_mapping_key(&mut self) -> Result<Event> {
        let t = self.peek()?;
        match t.kind {
            TokenKind::Key => {
                let m = t.end;
                self.scanner.skip_token();
                let t = self.peek()?;
                if matches!(t.kind, TokenKind::Key | TokenKind::Value | TokenKind::BlockEnd) {
                    self.state = State::BlockMappingValue;
                    Ok(Parser::empty_scalar(m))
                } else {
                    self.states.push(State::BlockMappingValue);
                    self.node(true, true)
                }
            }
            TokenKind::Value => {
                // implicit entry with an empty key (`: value`)
                self.state = State::BlockMappingValue;
                Ok(Parser::empty_scalar(t.start))
            }
            TokenKind::BlockEnd => {
                self.state = self.pop_state();
                self.scanner.skip_token();
                self.leave();
                Ok(Parser::ev(EventKind::MappingEnd, t.start, t.end))
            }
            _ => Err(self.err(t.start, format!("did not find expected key in a block mapping (found {})", describe(&t.kind)))),
        }
    }

    fn block_mapping_value(&mut self) -> Result<Event> {
        let t = self.peek()?;
        if t.kind == TokenKind::Value {
            let m = t.end;
            self.scanner.skip_token();
            let t = self.peek()?;
            if matches!(t.kind, TokenKind::Key | TokenKind::Value | TokenKind::BlockEnd) {
                self.state = State::BlockMappingKey;
                Ok(Parser::empty_scalar(m))
            } else {
                self.states.push(State::BlockMappingKey);
                self.node(true, true)
            }
        } else {
            self.state = State::BlockMappingKey;
            Ok(Parser::empty_scalar(t.start))
        }
    }

    fn flow_sequence_entry(&mut self, first: bool) -> Result<Event> {
        let mut t = self.peek()?;
        if t.kind != TokenKind::FlowSequenceEnd {
            if !first {
                if t.kind == TokenKind::FlowEntry {
                    self.scanner.skip_token();
                    t = self.peek()?;
                } else {
                    return Err(self.err(t.start, format!("did not find expected ',' or ']' in a flow sequence (found {})", describe(&t.kind))));
                }
            }
            if matches!(t.kind, TokenKind::Key | TokenKind::Value) {
                self.enter(t.start)?;
                self.state = State::FlowSequenceEntryMappingKey;
                return Ok(Parser::ev(EventKind::MappingStart { anchor: None, tag: None, flow: true }, t.start, t.start));
            }
            if t.kind != TokenKind::FlowSequenceEnd {
                self.states.push(State::FlowSequenceEntry);
                return self.node(false, false);
            }
        }
        self.state = self.pop_state();
        self.scanner.skip_token();
        self.leave();
        Ok(Parser::ev(EventKind::SequenceEnd, t.start, t.end))
    }

    fn flow_sequence_entry_mapping_key(&mut self) -> Result<Event> {
        let mut t = self.peek()?;
        if t.kind == TokenKind::Key {
            self.scanner.skip_token();
            t = self.peek()?;
        }
        if matches!(t.kind, TokenKind::Value | TokenKind::FlowEntry | TokenKind::FlowSequenceEnd) {
            self.state = State::FlowSequenceEntryMappingValue;
            Ok(Parser::empty_scalar(t.start))
        } else {
            self.states.push(State::FlowSequenceEntryMappingValue);
            self.node(false, false)
        }
    }

    fn flow_sequence_entry_mapping_value(&mut self) -> Result<Event> {
        let t = self.peek()?;
        if t.kind == TokenKind::Value {
            self.scanner.skip_token();
            let t = self.peek()?;
            if matches!(t.kind, TokenKind::FlowEntry | TokenKind::FlowSequenceEnd) {
                self.state = State::FlowSequenceEntryMappingEnd;
                Ok(Parser::empty_scalar(t.start))
            } else {
                self.states.push(State::FlowSequenceEntryMappingEnd);
                self.node(false, false)
            }
        } else {
            self.state = State::FlowSequenceEntryMappingEnd;
            Ok(Parser::empty_scalar(t.start))
        }
    }

    fn flow_mapping_key(&mut self, first: bool) -> Result<Event> {
        let mut t = self.peek()?;
        if t.kind != TokenKind::FlowMappingEnd {
            if !first {
                if t.kind == TokenKind::FlowEntry {
                    self.scanner.skip_token();
                    t = self.peek()?;
                } else {
                    return Err(self.err(t.start, format!("did not find expected ',' or '}}' in a flow mapping (found {})", describe(&t.kind))));
                }
            }
            match t.kind {
                TokenKind::Key => {
                    self.scanner.skip_token();
                    let t = self.peek()?;
                    if matches!(t.kind, TokenKind::Value | TokenKind::FlowEntry | TokenKind::FlowMappingEnd) {
                        self.state = State::FlowMappingValue;
                        return Ok(Parser::empty_scalar(t.start));
                    }
                    self.states.push(State::FlowMappingValue);
                    return self.node(false, false);
                }
                TokenKind::Value => {
                    self.state = State::FlowMappingValue;
                    return Ok(Parser::empty_scalar(t.start));
                }
                TokenKind::FlowMappingEnd => {}
                _ => {
                    self.states.push(State::FlowMappingValue);
                    return self.node(false, false);
                }
            }
        }
        self.state = self.pop_state();
        self.scanner.skip_token();
        self.leave();
        Ok(Parser::ev(EventKind::MappingEnd, t.start, t.end))
    }

    fn flow_mapping_value(&mut self) -> Result<Event> {
        let t = self.peek()?;
        if t.kind == TokenKind::Value {
            self.scanner.skip_token();
            let t = self.peek()?;
            if !matches!(t.kind, TokenKind::FlowEntry | TokenKind::FlowMappingEnd) {
                self.states.push(State::FlowMappingKey);
                return self.node(false, false);
            }
            self.state = State::FlowMappingKey;
            return Ok(Parser::empty_scalar(t.start));
        }
        self.state = State::FlowMappingKey;
        Ok(Parser::empty_scalar(t.start))
    }
}

fn describe(k: &TokenKind) -> &'static str {
    match k {
        TokenKind::StreamStart => "the start of the stream",
        TokenKind::StreamEnd => "the end of the stream",
        TokenKind::VersionDirective(..) => "a %YAML directive",
        TokenKind::TagDirective(..) => "a %TAG directive",
        TokenKind::ReservedDirective => "a directive",
        TokenKind::DocumentStart => "'---'",
        TokenKind::DocumentEnd => "'...'",
        TokenKind::BlockSequenceStart => "the start of a block sequence",
        TokenKind::BlockMappingStart => "the start of a block mapping",
        TokenKind::BlockEnd => "the end of a block collection (less indentation)",
        TokenKind::FlowSequenceStart => "'['",
        TokenKind::FlowSequenceEnd => "']'",
        TokenKind::FlowMappingStart => "'{'",
        TokenKind::FlowMappingEnd => "'}'",
        TokenKind::BlockEntry => "'-'",
        TokenKind::FlowEntry => "','",
        TokenKind::Key => "'?' or an implicit key",
        TokenKind::Value => "':'",
        TokenKind::Alias(_) => "an alias",
        TokenKind::Anchor(_) => "an anchor",
        TokenKind::Tag(..) => "a tag",
        TokenKind::Scalar(..) => "a scalar",
    }
}

impl Iterator for Parser {
    type Item = Result<Event>;
    fn next(&mut self) -> Option<Result<Event>> {
        self.next_event()
    }
}
