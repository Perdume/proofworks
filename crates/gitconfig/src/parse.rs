//! Byte-exact port of git's config tokenizer.
//!
//! The functions here mirror, one for one, `get_next_char`, `parse_value`,
//! `get_value`, `get_extended_base_var`, `get_base_var`, `do_event` and
//! `git_parse_source` from git's `config.c` (v2.43.7 and v2.52.0; the only
//! difference between them is whitespace inside values, see [`Dialect`]).
//! Keeping the control flow identical is what makes the line numbers in
//! errors, the event offsets used by the editor and every corner of the
//! value grammar come out the same as git's.
//!
//! The parser does not call back into user code. It records what git's two
//! callbacks would have seen (the event stream and the `key, value` pairs)
//! into a [`Doc`], and the public types are built from that record.

use alloc::vec::Vec;

/// Which git release's value grammar to follow.
///
/// git 2.45 changed one thing in the parser: unquoted whitespace *inside* a
/// value. Before, each whitespace byte (space, tab, CR) became one space;
/// since, it is kept as it was. Leading and trailing unquoted whitespace is
/// dropped in both, and everything else (quotes, escapes, comments, line
/// continuation, section headers, line numbers) is identical.
///
/// ```text
/// key = a<TAB>b     Git244: "a b"     Git245: "a<TAB>b"
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dialect {
    /// git 2.45 and later (the current behaviour).
    #[default]
    Git245,
    /// git 2.44 and earlier (Ubuntu 24.04 ships 2.43, Debian 12 ships 2.39).
    Git244,
}

/// Kind of a span in git's parser event stream (`enum config_event_t`).
///
/// The spans tile the input: each one ends where the next one begins. git's
/// own `git config` editor finds the bytes to replace with these spans, and
/// so does [`crate::edit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// Blank space and line ends between other events (consecutive
    /// whitespace is one event).
    Whitespace,
    /// From `#` or `;` up to, not including, the line end.
    Comment,
    /// A section header, from `[` to `]`.
    Section,
    /// A variable, from the first byte of its name up to the start of the
    /// next event (so it includes the value, continuation lines and the line
    /// end).
    Entry,
}

/// Why git rejected the input. git itself only says "bad config line N";
/// the reason is extra information for diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The file starts with part of a UTF-8 byte order mark.
    PartialBom,
    /// A `[...]` header is malformed (bad character, missing `]`, missing or
    /// unterminated `"subsection"`, or a line end inside it).
    BadSectionHeader,
    /// `[]`: the section name is empty.
    EmptySectionName,
    /// A line starts with a byte that cannot start a variable name
    /// (variable names start with an ASCII letter).
    BadLineStart,
    /// A variable name contains a byte other than ASCII letters, digits and
    /// `-`, or is followed by something other than `=` or the line end.
    BadVariable,
    /// A double quote in a value is not closed before the line end.
    UnterminatedQuote,
    /// A backslash in a value is followed by something other than
    /// `n`, `t`, `b`, `\`, `"` or a line end.
    BadEscape,
}

/// A parse failure, as git would report it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fail {
    /// The number in git's `bad config line N` message.
    pub line: usize,
    /// Byte offset just past the byte where git gave up.
    pub offset: usize,
    /// What went wrong.
    pub reason: Reason,
}

/// One flushed event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub kind: EventKind,
    pub begin: usize,
    pub end: usize,
    /// For `Section` events: git's `cs->var` when the event was flushed
    /// (section name, lower-cased base, then `.subsection`, then `.`), and
    /// `cs->subsection_case_sensitive`.
    pub var: Vec<u8>,
    pub plain_header: bool,
}

/// One call of git's config callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RawEntry {
    /// `cs->var` (may contain NUL bytes; git sees it as a C string).
    pub var: Vec<u8>,
    /// `cs->value`, or `None` for a variable without `=`.
    pub value: Option<Vec<u8>>,
    /// `kvi->linenr`: the line on which the entry ends.
    pub line: usize,
    /// Index this entry's `Entry` event gets in the event list.
    pub event: usize,
    /// What the value used (`FLAG_*`), for the linter.
    pub flags: u8,
}

pub(crate) const FLAG_QUOTED: u8 = 1;
pub(crate) const FLAG_ESCAPED: u8 = 2;
pub(crate) const FLAG_CONTINUED: u8 = 4;
pub(crate) const FLAG_COMMENT: u8 = 8;

/// Everything git's callbacks would have seen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Doc {
    pub events: Vec<Event>,
    pub entries: Vec<RawEntry>,
    /// A `Section` event was flushed while `cs->var` was not a complete
    /// `name.` (only happens when the header itself failed). git's editor
    /// refuses such a file with "invalid section name" before the parser
    /// gets to report the bad line.
    pub bad_section_flush: bool,
}

const EOF: i32 = -1;
const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// git's `isspace` (sane_ctype): only TAB, LF, CR and SP. Not VT or FF.
#[inline]
pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | b'\r' | b' ')
}

#[inline]
pub(crate) fn is_alpha(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

/// git's `iskeychar`: ASCII alphanumeric or `-`.
#[inline]
pub(crate) fn is_keychar(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-'
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ev {
    Whitespace,
    Comment,
    Section,
    Entry,
    Error,
    Eof,
}

struct Parser<'a> {
    buf: &'a [u8],
    pos: usize,
    eof: bool,
    linenr: i64,
    total_len: u64,
    dialect: Dialect,
    var: Vec<u8>,
    value: Vec<u8>,
    flags: u8,
    subsection_case_sensitive: bool,
    /// `previous_type`, with `None` standing for `CONFIG_EVENT_EOF`.
    prev: Option<Ev>,
    prev_offset: usize,
    doc: Doc,
}

/// Parse `buf` the way git does and record what its callbacks see.
///
/// On failure the returned `Doc` still holds the events flushed and the
/// entries delivered before git stopped (git prints those entries before it
/// dies).
pub(crate) fn parse_doc(buf: &[u8], dialect: Dialect) -> (Doc, Result<(), Fail>) {
    let mut p = Parser {
        buf,
        pos: 0,
        eof: false,
        linenr: 1,
        total_len: 0,
        dialect,
        var: Vec::new(),
        value: Vec::new(),
        flags: 0,
        subsection_case_sensitive: false,
        prev: None,
        prev_offset: 0,
        doc: Doc::default(),
    };
    let r = p.parse_source();
    (p.doc, r)
}

impl<'a> Parser<'a> {
    #[inline]
    fn fgetc(&mut self) -> i32 {
        match self.buf.get(self.pos) {
            Some(&b) => {
                self.pos += 1;
                b as i32
            }
            None => EOF,
        }
    }

    /// `get_next_char`: folds CR LF to LF, returns LF at end of input and
    /// sets `eof`, counts lines.
    fn next(&mut self) -> u8 {
        let mut c = self.fgetc();
        if c == b'\r' as i32 {
            c = self.fgetc();
            if c != b'\n' as i32 {
                if c != EOF {
                    self.pos -= 1; // ungetc
                }
                c = b'\r' as i32;
            }
        }
        if c != EOF {
            self.total_len += 1;
            if self.total_len > i32::MAX as u64 {
                // git refuses absurdly long files this way.
                self.eof = true;
                return 0;
            }
        }
        if c == b'\n' as i32 {
            self.linenr += 1;
        }
        if c == EOF {
            self.eof = true;
            self.linenr += 1;
            c = b'\n' as i32;
        }
        c as u8
    }

    /// `do_event`. Returns false only if the event callback failed, which
    /// never happens here (the store checks run after the parse).
    fn do_event(&mut self, ty: Ev) {
        if ty == Ev::Whitespace && self.prev == Some(Ev::Whitespace) {
            return;
        }
        let mut offset = self.pos;
        if ty != Ev::Eof {
            offset = offset.saturating_sub(1);
        }
        if let Some(prev) = self.prev {
            let kind = match prev {
                Ev::Whitespace => EventKind::Whitespace,
                Ev::Comment => EventKind::Comment,
                Ev::Section => EventKind::Section,
                Ev::Entry => EventKind::Entry,
                // ERROR and EOF end the parse, so they are never flushed.
                Ev::Error | Ev::Eof => unreachable!("terminal event flushed"),
            };
            let (var, plain_header) = if kind == EventKind::Section {
                if self.var.len() < 2 || self.var.last() != Some(&b'.') {
                    self.doc.bad_section_flush = true;
                }
                (self.var.clone(), self.subsection_case_sensitive)
            } else {
                (Vec::new(), false)
            };
            self.doc.events.push(Event {
                kind,
                begin: self.prev_offset,
                end: offset,
                var,
                plain_header,
            });
        }
        self.prev = if ty == Ev::Eof { None } else { Some(ty) };
        self.prev_offset = offset;
    }

    fn fail(&mut self, reason: Reason) -> Result<(), Fail> {
        self.do_event(Ev::Error);
        Err(Fail {
            line: self.linenr.max(0) as usize,
            offset: self.pos,
            reason,
        })
    }

    /// `git_parse_source`.
    fn parse_source(&mut self) -> Result<(), Fail> {
        let mut comment = false;
        let mut baselen = 0usize;
        // bomptr: Some(i) while still at the start of the file.
        let mut bom: Option<usize> = Some(0);
        loop {
            let c = self.next();
            if let Some(i) = bom {
                if i < UTF8_BOM.len() {
                    if c == UTF8_BOM[i] {
                        bom = Some(i + 1);
                        continue;
                    }
                    if i != 0 {
                        return self.fail(Reason::PartialBom);
                    }
                    bom = None;
                }
            }
            if c == b'\n' {
                if self.eof {
                    self.do_event(Ev::Eof);
                    return Ok(());
                }
                self.do_event(Ev::Whitespace);
                comment = false;
                continue;
            }
            if comment {
                continue;
            }
            if is_space(c) {
                self.do_event(Ev::Whitespace);
                continue;
            }
            if c == b'#' || c == b';' {
                self.do_event(Ev::Comment);
                comment = true;
                continue;
            }
            if c == b'[' {
                self.do_event(Ev::Section);
                self.var.clear();
                if self.get_base_var().is_err() {
                    return self.fail(Reason::BadSectionHeader);
                }
                if self.var.is_empty() {
                    return self.fail(Reason::EmptySectionName);
                }
                self.var.push(b'.');
                baselen = self.var.len();
                continue;
            }
            if !is_alpha(c) {
                return self.fail(Reason::BadLineStart);
            }
            self.do_event(Ev::Entry);
            self.var.truncate(baselen);
            self.var.push(c.to_ascii_lowercase());
            if let Err(reason) = self.get_value() {
                return self.fail(reason);
            }
        }
    }

    /// `get_value`: the rest of the variable name, then `= value` or the
    /// line end.
    fn get_value(&mut self) -> Result<(), Reason> {
        let mut c;
        loop {
            c = self.next();
            if self.eof {
                break;
            }
            if !is_keychar(c) {
                break;
            }
            self.var.push(c.to_ascii_lowercase());
        }
        while c == b' ' || c == b'\t' {
            c = self.next();
        }
        self.flags = 0;
        let has_value = if c != b'\n' {
            if c != b'=' {
                return Err(Reason::BadVariable);
            }
            self.parse_value()?;
            true
        } else {
            false
        };
        self.linenr -= 1;
        let line = self.linenr.max(0) as usize;
        let event = self.doc.events.len();
        self.doc.entries.push(RawEntry {
            var: self.var.clone(),
            value: if has_value {
                Some(self.value.clone())
            } else {
                None
            },
            line,
            event,
            flags: self.flags,
        });
        self.linenr += 1;
        Ok(())
    }

    /// `parse_value`.
    fn parse_value(&mut self) -> Result<(), Reason> {
        let mut quote = false;
        let mut comment = false;
        let mut space = 0usize; // Git244
        let mut trim_len = 0usize; // Git245
        let legacy = self.dialect == Dialect::Git244;
        self.value.clear();
        loop {
            let mut c = self.next();
            if c == b'\n' {
                if quote {
                    self.linenr -= 1;
                    return Err(Reason::UnterminatedQuote);
                }
                if !legacy && trim_len != 0 {
                    self.value.truncate(trim_len);
                }
                return Ok(());
            }
            if comment {
                continue;
            }
            if is_space(c) && !quote {
                if legacy {
                    if !self.value.is_empty() {
                        space += 1;
                    }
                } else {
                    if trim_len == 0 {
                        trim_len = self.value.len();
                    }
                    if !self.value.is_empty() {
                        self.value.push(c);
                    }
                }
                continue;
            }
            if !quote && (c == b';' || c == b'#') {
                comment = true;
                self.flags |= FLAG_COMMENT;
                continue;
            }
            if legacy {
                for _ in 0..space {
                    self.value.push(b' ');
                }
                space = 0;
            } else {
                trim_len = 0;
            }
            if c == b'\\' {
                c = self.next();
                c = match c {
                    b'\n' => {
                        self.flags |= FLAG_CONTINUED;
                        continue;
                    }
                    b't' => b'\t',
                    b'b' => 0x08,
                    b'n' => b'\n',
                    b'\\' | b'"' => c,
                    _ => return Err(Reason::BadEscape),
                };
                self.flags |= FLAG_ESCAPED;
                self.value.push(c);
                continue;
            }
            if c == b'"' {
                quote = !quote;
                self.flags |= FLAG_QUOTED;
                continue;
            }
            self.value.push(c);
        }
    }

    /// `get_extended_base_var`: `[section "subsection"]`, entered at the
    /// first whitespace byte after the section name.
    fn get_extended_base_var(&mut self, mut c: u8) -> Result<(), ()> {
        self.subsection_case_sensitive = false;
        loop {
            if c == b'\n' {
                self.linenr -= 1;
                return Err(());
            }
            c = self.next();
            if !is_space(c) {
                break;
            }
        }
        if c != b'"' {
            return Err(());
        }
        self.var.push(b'.');
        loop {
            let mut c = self.next();
            if c == b'\n' {
                self.linenr -= 1;
                return Err(());
            }
            if c == b'"' {
                break;
            }
            if c == b'\\' {
                c = self.next();
                if c == b'\n' {
                    self.linenr -= 1;
                    return Err(());
                }
            }
            self.var.push(c);
        }
        if self.next() != b']' {
            return Err(());
        }
        Ok(())
    }

    /// `get_base_var`: the section name after `[`.
    fn get_base_var(&mut self) -> Result<(), ()> {
        self.subsection_case_sensitive = true;
        loop {
            let c = self.next();
            if self.eof {
                return Err(());
            }
            if c == b']' {
                return Ok(());
            }
            if is_space(c) {
                return self.get_extended_base_var(c);
            }
            if !is_keychar(c) && c != b'.' {
                return Err(());
            }
            self.var.push(c.to_ascii_lowercase());
        }
    }
}

/// The C-string view git's callbacks have of a byte buffer: everything
/// before the first NUL.
#[inline]
pub(crate) fn cstr(b: &[u8]) -> &[u8] {
    match b.iter().position(|&c| c == 0) {
        Some(i) => &b[..i],
        None => b,
    }
}
