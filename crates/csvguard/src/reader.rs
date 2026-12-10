//! An RFC 4180 reader that keeps the input verbatim.
//!
//! [`parse`] never fails and never rewrites a byte: every byte of the input belongs to exactly
//! one place in the returned [`Document`] (the BOM, a field, a `,` between two fields, or a
//! record's line break), so [`Document::to_bytes`] gives the input back unchanged. A field's
//! value is computed from its bytes on demand, and borrows them unless the field holds an
//! escaped quote (`""`). In particular a line break inside a quoted field (`\r\n`, `\n` or a
//! lone `\r`) is part of the value exactly as written.
//!
//! Where the input breaks RFC 4180 the document records an [`Issue`] and reads on the way
//! Python's `csv` module does; [`parse_strict`] turns the first issue into an error.
//!
//! The grammar is RFC 4180 section 2 with three common relaxations, all of them recorded so
//! a caller can insist on the original: a record may end in `\n` as well as `\r\n` (see
//! [`Record::line_break`]); a field may contain any byte other than `,` `"` CR LF (not only
//! printable ASCII); and a UTF-8 byte order mark before the first record is set apart
//! ([`Document::bom`]) instead of being read as part of the first field.

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

/// How a record ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineBreak {
    /// `\r\n`, the RFC 4180 line break.
    CrLf,
    /// `\n`.
    Lf,
    /// A `\r` not followed by `\n` (an [`Problem::BareCr`] issue).
    Cr,
    /// The input ends without a line break after this record.
    Eof,
}

impl LineBreak {
    /// The bytes of the line break.
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            LineBreak::CrLf => b"\r\n",
            LineBreak::Lf => b"\n",
            LineBreak::Cr => b"\r",
            LineBreak::Eof => b"",
        }
    }

    /// A short name: `CRLF`, `LF`, `CR` or `EOF`.
    pub fn name(self) -> &'static str {
        match self {
            LineBreak::CrLf => "CRLF",
            LineBreak::Lf => "LF",
            LineBreak::Cr => "CR",
            LineBreak::Eof => "EOF",
        }
    }
}

/// One field: where its bytes are, and whether it is quoted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The field's bytes in the input, quotes included.
    pub span: Range<usize>,
    /// The field starts with `"`.
    pub quoted: bool,
}

impl Field {
    /// The field's value. An unquoted field is its bytes. A quoted field is the bytes
    /// between its quotes with every `""` read as one `"`; anything between the closing
    /// quote and the next `,` or line break (a [`Problem::TextAfterQuote`]) follows as it is,
    /// and an unterminated field runs to the end of the input.
    pub fn value<'a>(&self, src: &'a [u8]) -> Cow<'a, [u8]> {
        let raw = &src[self.span.clone()];
        if !self.quoted {
            return Cow::Borrowed(raw);
        }
        let body = &raw[1..];
        // Fast path: no quote inside, or the only quote is the last byte.
        match body.iter().position(|&b| b == b'"') {
            None => return Cow::Borrowed(body),
            Some(i) if i + 1 == body.len() => return Cow::Borrowed(&body[..i]),
            _ => {}
        }
        let mut out = Vec::with_capacity(body.len());
        let mut i = 0;
        while i < body.len() {
            let b = body[i];
            if b == b'"' {
                if body.get(i + 1) == Some(&b'"') {
                    out.push(b'"');
                    i += 2;
                    continue;
                }
                // Closing quote: the rest (if any) is literal.
                out.extend_from_slice(&body[i + 1..]);
                return Cow::Owned(out);
            }
            out.push(b);
            i += 1;
        }
        Cow::Owned(out)
    }
}

/// One record: its fields and how it ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The fields, at least one. A blank line is a record with one empty field.
    pub fields: Vec<Field>,
    /// The record's bytes without its line break.
    pub span: Range<usize>,
    /// The line break that ends it.
    pub line_break: LineBreak,
    /// The 1-based line the record starts on (every `\r\n`, `\n` and lone `\r` in the input
    /// starts a line, inside quotes too).
    pub line: u32,
}

/// A way in which the input breaks RFC 4180.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Problem {
    /// A `"` in a field that does not start with one (RFC 4180 2.5 and 2.7).
    QuoteInUnquoted,
    /// Something other than `,`, a line break or the end of the input after a closing quote.
    TextAfterQuote,
    /// A quoted field is still open at the end of the input.
    UnterminatedQuote,
    /// A `\r` outside quotes that is not followed by `\n`. It is read as a line break.
    BareCr,
}

impl Problem {
    /// What went wrong, in a few words.
    pub fn message(self) -> &'static str {
        match self {
            Problem::QuoteInUnquoted => "quote inside an unquoted field",
            Problem::TextAfterQuote => "text after the closing quote of a field",
            Problem::UnterminatedQuote => "quoted field is not closed before the end of the input",
            Problem::BareCr => "carriage return that is not part of CRLF outside quotes",
        }
    }
}

/// Where the input breaks RFC 4180.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issue {
    /// What is wrong.
    pub problem: Problem,
    /// Byte offset of the offending byte.
    pub offset: usize,
    /// 1-based line of that byte.
    pub line: u32,
    /// 1-based column of that byte, counted in characters (UTF-8 scalar values).
    pub column: u32,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.problem.message())
    }
}

/// A parsed CSV document that holds on to every byte of its input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document<'a> {
    /// The input.
    pub src: &'a [u8],
    /// The input starts with a UTF-8 byte order mark (EF BB BF), which is not part of the
    /// first field.
    pub bom: bool,
    /// The records. Empty input (or a lone BOM) has none.
    pub records: Vec<Record>,
    /// Every place the input breaks RFC 4180, in input order.
    pub issues: Vec<Issue>,
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Read `src` as CSV. Never fails; see the module documentation.
pub fn parse(src: &[u8]) -> Document<'_> {
    let mut p = Parser { src, pos: 0, line: 1, line_start: 0, counted: (0, 0), issues: Vec::new() };
    let bom = src.starts_with(BOM);
    if bom {
        p.pos = 3;
        p.line_start = 3;
        p.counted = (3, 0);
    }
    let mut records = Vec::new();
    while p.pos < src.len() {
        let rec = p.record();
        let end = rec.line_break == LineBreak::Eof;
        records.push(rec);
        if end {
            break;
        }
    }
    Document { src, bom, records, issues: p.issues }
}

/// Read `src` as CSV, failing on the first place it breaks RFC 4180.
pub fn parse_strict(src: &[u8]) -> Result<Document<'_>, Issue> {
    let doc = parse(src);
    match doc.issues.first() {
        Some(&i) => Err(i),
        None => Ok(doc),
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    line_start: usize,
    /// An offset on the current line and the characters from the line's start to it: a
    /// line with many issues is counted once, not once per issue.
    counted: (usize, usize),
    issues: Vec<Issue>,
}

impl Parser<'_> {
    fn column(&mut self, offset: usize) -> u32 {
        let (mut from, mut chars) = self.counted;
        if offset < from {
            (from, chars) = (self.line_start, 0);
        }
        chars += self.src[from..offset].iter().filter(|&&b| b & 0xC0 != 0x80).count();
        self.counted = (offset, chars);
        chars as u32 + 1
    }

    fn issue(&mut self, problem: Problem, offset: usize) {
        let column = self.column(offset);
        self.issues.push(Issue { problem, offset, line: self.line, column });
    }

    /// A line break at `at` (inside quotes or not) moves the line counter.
    fn newline(&mut self, after: usize) {
        self.line += 1;
        self.line_start = after;
        self.counted = (after, 0);
    }

    fn record(&mut self) -> Record {
        let start = self.pos;
        let line = self.line;
        let mut fields = Vec::new();
        loop {
            fields.push(self.field());
            match self.src.get(self.pos) {
                Some(b',') => self.pos += 1,
                _ => break,
            }
        }
        let end = self.pos;
        let line_break = match self.src.get(self.pos) {
            None => LineBreak::Eof,
            Some(b'\n') => {
                self.pos += 1;
                self.newline(self.pos);
                LineBreak::Lf
            }
            Some(b'\r') if self.src.get(self.pos + 1) == Some(&b'\n') => {
                self.pos += 2;
                self.newline(self.pos);
                LineBreak::CrLf
            }
            Some(b'\r') => {
                self.issue(Problem::BareCr, self.pos);
                self.pos += 1;
                self.newline(self.pos);
                LineBreak::Cr
            }
            Some(_) => unreachable!("a field ends at ',', a line break or the end"),
        };
        Record { fields, span: start..end, line_break, line }
    }

    fn field(&mut self) -> Field {
        let start = self.pos;
        if self.src.get(start) != Some(&b'"') {
            self.unquoted_rest(true);
            return Field { span: start..self.pos, quoted: false };
        }
        let (open_line, open_line_start) = (self.line, self.line_start);
        self.pos += 1;
        loop {
            match self.src.get(self.pos) {
                None => {
                    // Reported at the opening quote.
                    let chars = self.src[open_line_start..start].iter().filter(|&&b| b & 0xC0 != 0x80).count();
                    let column = chars as u32 + 1;
                    self.issues.push(Issue {
                        problem: Problem::UnterminatedQuote,
                        offset: start,
                        line: open_line,
                        column,
                    });
                    return Field { span: start..self.pos, quoted: true };
                }
                Some(b'"') => {
                    if self.src.get(self.pos + 1) == Some(&b'"') {
                        self.pos += 2;
                        continue;
                    }
                    self.pos += 1;
                    match self.src.get(self.pos) {
                        None | Some(b',' | b'\r' | b'\n') => {}
                        Some(_) => {
                            self.issue(Problem::TextAfterQuote, self.pos);
                            self.unquoted_rest(false);
                        }
                    }
                    return Field { span: start..self.pos, quoted: true };
                }
                Some(b'\n') => {
                    self.pos += 1;
                    self.newline(self.pos);
                }
                Some(b'\r') => {
                    self.pos += 1;
                    if self.src.get(self.pos) == Some(&b'\n') {
                        self.pos += 1;
                    }
                    self.newline(self.pos);
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    /// Advance over unquoted bytes up to `,`, CR, LF or the end; report the first `"`.
    fn unquoted_rest(&mut self, report_quotes: bool) {
        let mut reported = !report_quotes;
        while let Some(&b) = self.src.get(self.pos) {
            match b {
                b',' | b'\r' | b'\n' => break,
                b'"' if !reported => {
                    self.issue(Problem::QuoteInUnquoted, self.pos);
                    reported = true;
                }
                _ => {}
            }
            self.pos += 1;
        }
    }
}

impl<'a> Document<'a> {
    /// The input, rebuilt from the parsed structure: the BOM, then every record's fields
    /// joined by `,` and followed by its line break. Always equal to [`Document::src`].
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.src.len());
        if self.bom {
            out.extend_from_slice(BOM);
        }
        for rec in &self.records {
            for (i, f) in rec.fields.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                out.extend_from_slice(&self.src[f.span.clone()]);
            }
            out.extend_from_slice(rec.line_break.as_bytes());
        }
        out
    }

    /// Every record's field values.
    pub fn rows(&self) -> Vec<Vec<Cow<'a, [u8]>>> {
        self.records.iter().map(|r| r.fields.iter().map(|f| f.value(self.src)).collect()).collect()
    }

    /// The value of field `field` of record `record`.
    pub fn value(&self, record: usize, field: usize) -> Option<Cow<'a, [u8]>> {
        self.records.get(record)?.fields.get(field).map(|f| f.value(self.src))
    }

    /// The line breaks the records use, each once, in order of first use (the final
    /// [`LineBreak::Eof`] is not counted).
    pub fn line_breaks(&self) -> Vec<LineBreak> {
        let mut seen = Vec::new();
        for r in &self.records {
            if r.line_break != LineBreak::Eof && !seen.contains(&r.line_break) {
                seen.push(r.line_break);
            }
        }
        seen
    }
}
