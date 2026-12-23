//! The portable profile: CSV that all eight modelled readers read as the RFC 4180 table.
//!
//! [`check`] lists every place a document leaves the profile, each with a [`Rule`] that
//! names what is wrong and which readers it trips. A document with no violations is
//! read by Python `csv`, pandas, Go `encoding/csv`, Rust `csv`, papaparse, csv-parse, Ruby
//! `CSV` and PHP `fgetcsv` as exactly the table [`crate::parse`] returns, with no error,
//! with three allowances that [`Profile::strict`] removes:
//!
//! * Ruby reads an empty unquoted field as `nil` rather than `""` ([`Rule::Z01`]);
//! * papaparse, given a document that ends with a line break, returns one more row,
//!   `[""]` ([`Rule::T01`]);
//! * papaparse, given a document with one field per row, reports `UndetectableDelimiter`
//!   in its error list, though it reads the rows right ([`Rule::P02`]).
//!
//! The rules are a sufficient condition, checked against the models exhaustively on small
//! documents (`tests/portable.rs`) and against the real readers in `make verify-full`.

use crate::dialect::{Dialect, papaparse_guesses};
use crate::reader::{self, Document, LineBreak, Problem};
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt;

/// A way a document leaves the portable profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// The document is not UTF-8.
    U01,
    /// The document starts with a byte order mark.
    B01,
    /// The document is empty (no records).
    E01,
    /// A quote inside an unquoted field (RFC 4180 2.5).
    R01,
    /// Text after the closing quote of a field (RFC 4180 2.7).
    R02,
    /// A quoted field is not closed.
    R03,
    /// A carriage return that is not part of a CRLF line break between records.
    C01,
    /// Records end in both LF and CRLF.
    L01,
    /// A CRLF document whose first LF is inside a quoted field.
    L02,
    /// A blank line.
    K01,
    /// A line of only spaces and tabs.
    K02,
    /// A record with another number of fields than the first.
    F01,
    /// A backslash right before a quote inside a quoted field.
    X01,
    /// papaparse would split the document on another delimiter.
    P01,
    /// papaparse finds no delimiter (strict profile only).
    P02,
    /// A field longer than 131,072 characters.
    S01,
    /// Blanks that start a record, or a U+FEFF in the first record, at a multiple of 262,144
    /// bytes, where pandas starts its next data chunk.
    S02,
    /// An empty unquoted field (strict profile only).
    Z01,
    /// The document ends with a line break (strict profile only).
    T01,
}

impl Rule {
    /// Every rule, in report order.
    pub const ALL: [Rule; 19] = [
        Rule::U01,
        Rule::B01,
        Rule::E01,
        Rule::R01,
        Rule::R02,
        Rule::R03,
        Rule::C01,
        Rule::L01,
        Rule::L02,
        Rule::K01,
        Rule::K02,
        Rule::F01,
        Rule::X01,
        Rule::P01,
        Rule::P02,
        Rule::S01,
        Rule::S02,
        Rule::Z01,
        Rule::T01,
    ];

    /// The rule's code, e.g. `C01`.
    pub fn code(self) -> &'static str {
        match self {
            Rule::U01 => "U01",
            Rule::B01 => "B01",
            Rule::E01 => "E01",
            Rule::R01 => "R01",
            Rule::R02 => "R02",
            Rule::R03 => "R03",
            Rule::C01 => "C01",
            Rule::L01 => "L01",
            Rule::L02 => "L02",
            Rule::K01 => "K01",
            Rule::K02 => "K02",
            Rule::F01 => "F01",
            Rule::X01 => "X01",
            Rule::P01 => "P01",
            Rule::P02 => "P02",
            Rule::S01 => "S01",
            Rule::S02 => "S02",
            Rule::Z01 => "Z01",
            Rule::T01 => "T01",
        }
    }

    /// The rule with this code.
    pub fn from_code(code: &str) -> Option<Rule> {
        Rule::ALL.into_iter().find(|r| r.code().eq_ignore_ascii_case(code))
    }

    /// What is wrong, in a few words.
    pub fn summary(self) -> &'static str {
        match self {
            Rule::U01 => "not UTF-8",
            Rule::B01 => "byte order mark",
            Rule::E01 => "empty document",
            Rule::R01 => "quote inside an unquoted field",
            Rule::R02 => "text after a closing quote",
            Rule::R03 => "quoted field is not closed",
            Rule::C01 => "carriage return outside a CRLF line break",
            Rule::L01 => "mixed LF and CRLF line breaks",
            Rule::L02 => "line break inside quotes before the first CRLF",
            Rule::K01 => "blank line",
            Rule::K02 => "line of only spaces or tabs",
            Rule::F01 => "number of fields differs from the first record",
            Rule::X01 => "backslash before a quote inside a quoted field",
            Rule::P01 => "papaparse guesses another delimiter",
            Rule::P02 => "papaparse finds no delimiter",
            Rule::S01 => "field longer than 131,072 characters",
            Rule::S02 => "leading blanks or U+FEFF at a 256 KiB boundary",
            Rule::Z01 => "empty unquoted field",
            Rule::T01 => "line break at the end of the document",
        }
    }

    /// Why it matters: what the readers do.
    pub fn explain(self) -> &'static str {
        match self {
            Rule::U01 => {
                "Python, pandas, Rust csv (string records) and Ruby fail on bytes that are not UTF-8; papaparse and csv-parse replace them with U+FFFD; Go and PHP pass them through."
            }
            Rule::B01 => {
                "pandas, Rust csv and papaparse drop the BOM; Python, Go, csv-parse, Ruby and PHP keep it as part of the first field name."
            }
            Rule::E01 => "pandas raises EmptyDataError on a document with no records; the others return no rows.",
            Rule::R01 => {
                "Go, csv-parse and Ruby reject the document; Python, pandas, Rust csv, papaparse and PHP keep the quote as data."
            }
            Rule::R02 => {
                "Go, csv-parse and Ruby reject it; Python, pandas, Rust csv and PHP append the text to the field; papaparse runs the field on to the next quote. (csv-parse also closes a quoted field at a quote followed by NUL.)"
            }
            Rule::R03 => {
                "pandas, Go, csv-parse and Ruby fail; Python, Rust csv, papaparse and PHP read to the end of the input (papaparse reports MissingQuotes)."
            }
            Rule::C01 => {
                "A lone CR ends a record for Python, pandas, Rust csv, csv-parse and Ruby, but not for Go and PHP; Go also deletes the CR of a CRLF inside quotes, and Ruby may pick CR as its row separator."
            }
            Rule::L01 => {
                "Ruby and papaparse pick one line break for the whole document and read the other as data (Ruby rejects it); csv-parse keeps the first it sees."
            }
            Rule::L02 => {
                "Ruby takes the first LF as the row separator even inside quotes, then rejects or misreads every CRLF."
            }
            Rule::K01 => {
                "Python and Ruby return an empty row [], PHP [null], papaparse and csv-parse [\"\"] (and csv-parse fails if the other rows have more fields), pandas, Go and Rust csv skip the line."
            }
            Rule::K02 => "pandas skips a line of only spaces and tabs; the others read it as a value.",
            Rule::F01 => {
                "Go, Rust csv and csv-parse stop with an error; pandas pads short rows and fails on long ones; the others return ragged rows."
            }
            Rule::X01 => {
                "PHP fgetcsv's default escape character is a backslash: it does not end the field at that quote."
            }
            Rule::P01 => {
                "papaparse guesses the delimiter from the first 10 rows and would split this document on another character."
            }
            Rule::P02 => {
                "papaparse needs at least two fields per row to settle on a comma; otherwise it reads with commas anyway but reports UndetectableDelimiter in its errors."
            }
            Rule::S01 => "Python's csv module stops with 'field larger than field limit (131072)'.",
            Rule::S02 => {
                "pandas reads 262,144 bytes at a time: of the spaces and tabs that start a record it loses those before such a boundary (in quotes it keeps them), and in the first record it drops a U+FEFF right after one, as a byte order mark."
            }
            Rule::Z01 => "Ruby reads an empty unquoted field as nil, not \"\" (write it as \"\").",
            Rule::T01 => "papaparse (without skipEmptyLines) returns one more row [\"\"] after the last line break.",
        }
    }

    /// The readers that read a document with this problem differently from RFC 4180 (or
    /// fail on it).
    pub fn readers(self) -> &'static [Dialect] {
        use Dialect::*;
        match self {
            Rule::U01 => &[Python, Pandas, Rust, Papaparse, CsvParse, Ruby],
            Rule::B01 => &[Python, Go, CsvParse, Ruby, Php],
            Rule::E01 => &[Pandas],
            Rule::R01 => &[Go, CsvParse, Ruby],
            Rule::R02 => &[Go, Papaparse, CsvParse, Ruby],
            Rule::R03 => &[Pandas, Go, Papaparse, CsvParse, Ruby],
            Rule::C01 => &[Go, Ruby, Php],
            Rule::L01 => &[Papaparse, CsvParse, Ruby],
            Rule::L02 => &[Ruby],
            Rule::K01 => &[Python, Pandas, Go, Rust, Ruby, Php],
            Rule::K02 => &[Pandas],
            Rule::F01 => &[Pandas, Go, Rust, CsvParse],
            Rule::X01 => &[Php],
            Rule::P01 => &[Papaparse],
            Rule::P02 => &[Papaparse],
            Rule::S01 => &[Python],
            Rule::S02 => &[Pandas],
            Rule::Z01 => &[Ruby],
            Rule::T01 => &[Papaparse],
        }
    }

    /// Only checked by the strict profile.
    pub fn strict_only(self) -> bool {
        matches!(self, Rule::Z01 | Rule::T01 | Rule::P02)
    }

    /// Small documents that break this rule and no other (under the strict profile for
    /// the strict-only rules, the default profile otherwise); between them, every reader
    /// in [`Rule::readers`] reads one of them differently. None for [`Rule::S01`] and
    /// [`Rule::S02`], whose smallest examples are 128 and 256 KiB.
    pub fn examples(self) -> &'static [&'static [u8]] {
        match self {
            Rule::U01 => &[b"a,\xff\n"],
            Rule::B01 => &[b"\xef\xbb\xbfid,name\n1,x\n"],
            Rule::E01 => &[b""],
            Rule::R01 => &[b"a,b\"c\n"],
            Rule::R02 => &[b"\"a\"b,c\n"],
            Rule::R03 => &[b"a,\"b\n"],
            Rule::C01 => &[b"a,\"x\r\ny\"\r\n", b"a,b\rc,d", b"a,\"x\ry\"\nb,c\n"],
            Rule::L01 => &[b"a,b\r\nc,d\ne,f\n"],
            Rule::L02 => &[b"\"x\ny\",b\r\nc,d\r\n"],
            Rule::K01 => &[b"a\n\nc\n"],
            Rule::K02 => &[b"a\n \nc\n"],
            Rule::F01 => &[b"a,b\nc\n"],
            Rule::X01 => &[b"\"a\\\"\"\",b\n"],
            Rule::P01 => &[b"a;b;c,d\ne;f;g,h\n"],
            Rule::P02 => &[b"a\nb"],
            Rule::S01 | Rule::S02 => &[],
            Rule::Z01 => &[b"a,,c"],
            Rule::T01 => &[b"a,b,c\n"],
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Which profile to check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// Also require what [`Rule::Z01`], [`Rule::T01`] and [`Rule::P02`] require: then every
    /// reader returns exactly the RFC 4180 table, strings everywhere, no extra row and no
    /// error.
    pub strict: bool,
}

/// One place a document leaves the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The rule.
    pub rule: Rule,
    /// Byte offset.
    pub offset: usize,
    /// 1-based line.
    pub line: u32,
    /// 1-based column, in characters.
    pub column: u32,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {} {}", self.line, self.column, self.rule.code(), self.rule.summary())
    }
}

/// The Python csv module's default field size limit.
pub const FIELD_LIMIT: usize = 131_072;

/// How many bytes pandas reads at a time: its data chunks start at the multiples of this.
pub const PANDAS_CHUNK: usize = 262_144;

/// Where a data chunk of pandas starts inside or right after the blanks that `text` starts
/// with. `text` is a record, or its first value, at offset `at`. pandas goes back to the start
/// of such a line to read it as a field, but not past the start of the chunk: the blanks
/// before the chunk are lost.
pub(crate) fn chunk_in_blanks(text: &[u8], at: usize) -> Option<usize> {
    let blanks = text.iter().take_while(|&&b| b == b' ' || b == b'\t').count();
    let chunk = (at + blanks) / PANDAS_CHUNK * PANDAS_CHUNK;
    (chunk > at).then_some(chunk)
}

/// Where a data chunk of pandas starts with a U+FEFF of `text`, which is at offset `at`. As
/// long as the first record goes on, pandas drops it as a byte order mark.
pub(crate) fn chunk_at_bom(text: &[u8], at: usize) -> Option<usize> {
    let mut chunks = (at.next_multiple_of(PANDAS_CHUNK)..at + text.len()).step_by(PANDAS_CHUNK);
    chunks.find(|&chunk| text[chunk - at..].starts_with("\u{feff}".as_bytes()))
}

struct Lines<'a> {
    src: &'a [u8],
    /// Byte offsets where lines start (every CRLF, LF and lone CR ends a line).
    starts: Vec<usize>,
    /// The last place asked for: its line, its offset and the characters before it on that
    /// line. The next place on the same line is counted from there, so a line with many
    /// violations is counted once and not once per violation.
    last: Cell<(usize, usize, usize)>,
}

impl<'a> Lines<'a> {
    fn new(src: &'a [u8]) -> Lines<'a> {
        let mut starts = Vec::from([0]);
        let mut i = 0;
        while i < src.len() {
            match src[i] {
                b'\n' => starts.push(i + 1),
                b'\r' if src.get(i + 1) == Some(&b'\n') => {
                    starts.push(i + 2);
                    i += 1;
                }
                b'\r' => starts.push(i + 1),
                _ => {}
            }
            i += 1;
        }
        Lines { src, starts, last: Cell::new((0, 0, 0)) }
    }

    fn at(&self, rule: Rule, offset: usize) -> Violation {
        let li = match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let (from, before) = match self.last.get() {
            (line, at, chars) if line == li && at <= offset => (at, chars),
            _ => (self.starts[li], 0),
        };
        let chars = before + self.src[from..offset].iter().filter(|&&b| b & 0xC0 != 0x80).count();
        self.last.set((li, offset, chars));
        Violation { rule, offset, line: li as u32 + 1, column: chars as u32 + 1 }
    }
}

/// Every place `src` leaves the portable `profile`, in rule order and then input order
/// (at most one violation of a rule per record).
pub fn check(src: &[u8], profile: Profile) -> Vec<Violation> {
    let lines = Lines::new(src);
    let mut out: Vec<Violation> = Vec::new();
    let text = core::str::from_utf8(src);
    if let Err(e) = text {
        out.push(lines.at(Rule::U01, e.valid_up_to()));
    }
    let doc = reader::parse(src);
    check_doc(&doc, text.ok(), &lines, profile, &mut out);
    out.sort_by_key(|v| (v.rule, v.offset));
    out
}

/// Whether `src` is in the portable profile.
pub fn is_portable(src: &[u8], profile: Profile) -> bool {
    check(src, profile).is_empty()
}

fn check_doc(doc: &Document, text: Option<&str>, lines: &Lines, profile: Profile, out: &mut Vec<Violation>) {
    let src = doc.src;
    if doc.bom {
        out.push(lines.at(Rule::B01, 0));
    }
    if doc.records.is_empty() {
        out.push(lines.at(Rule::E01, src.len()));
        return;
    }
    for issue in &doc.issues {
        let rule = match issue.problem {
            Problem::QuoteInUnquoted => Rule::R01,
            Problem::TextAfterQuote => Rule::R02,
            Problem::UnterminatedQuote => Rule::R03,
            Problem::BareCr => continue, // reported as C01 below
        };
        out.push(lines.at(rule, issue.offset));
    }
    let mut style: Option<LineBreak> = None;
    let width = doc.records[0].fields.len();
    for (i, rec) in doc.records.iter().enumerate() {
        // C01: any CR but the one of this record's CRLF.
        let end = rec.span.end;
        let crlf_at = if rec.line_break == LineBreak::CrLf { Some(end) } else { None };
        if let Some(i) =
            (rec.span.start..end + rec.line_break.as_bytes().len()).find(|&i| src[i] == b'\r' && Some(i) != crlf_at)
        {
            out.push(lines.at(Rule::C01, i));
        }
        // L01: LF and CRLF both used.
        if matches!(rec.line_break, LineBreak::Lf | LineBreak::CrLf) {
            match style {
                None => style = Some(rec.line_break),
                Some(s) if s != rec.line_break => out.push(lines.at(Rule::L01, end)),
                _ => {}
            }
        }
        let fields = &rec.fields;
        let raw = &src[rec.span.clone()];
        // K01 / K02: a record that is one unquoted field of nothing or only blanks.
        let blank = raw.iter().all(|&b| b == b' ' || b == b'\t');
        if blank {
            out.push(lines.at(if raw.is_empty() { Rule::K01 } else { Rule::K02 }, rec.span.start));
        }
        // S02: pandas loses the blanks before a chunk, or a U+FEFF at its start.
        let in_blanks = if blank { None } else { chunk_in_blanks(raw, rec.span.start) };
        let at_bom = if i == 0 { chunk_at_bom(raw, rec.span.start) } else { None };
        if let Some(chunk) = in_blanks.or(at_bom) {
            out.push(lines.at(Rule::S02, chunk));
        }
        if fields.len() != width {
            out.push(lines.at(Rule::F01, rec.span.start));
        }
        let mut x01 = false;
        let mut s01 = false;
        let mut z01 = false;
        for f in fields {
            let raw = &src[f.span.clone()];
            if f.quoted && !x01 {
                if let Some(i) = raw[1..].windows(2).position(|w| w == b"\\\"") {
                    out.push(lines.at(Rule::X01, f.span.start + 1 + i));
                    x01 = true;
                }
            }
            if !s01 && raw.len() > FIELD_LIMIT {
                let v = f.value(src);
                if v.iter().filter(|&&b| b & 0xC0 != 0x80).count() > FIELD_LIMIT {
                    out.push(lines.at(Rule::S01, f.span.start));
                    s01 = true;
                }
            }
            if profile.strict && !z01 && !f.quoted && raw.is_empty() && fields.len() > 1 {
                out.push(lines.at(Rule::Z01, f.span.start));
                z01 = true;
            }
        }
    }
    // L02: Ruby's row separator is decided by the first LF of the whole document.
    if doc.records.iter().any(|r| r.line_break == LineBreak::CrLf) {
        if let Some(i) = src.iter().position(|&b| b == b'\n') {
            if i == 0 || src[i - 1] != b'\r' {
                out.push(lines.at(Rule::L02, i));
            }
        }
    }
    if let Some(text) = text {
        match papaparse_guesses(text) {
            (_, Some(",")) => {}
            (_, Some(d)) => out.push(lines.at(Rule::P01, text.find(d).unwrap_or(0))),
            (_, None) if profile.strict => out.push(lines.at(Rule::P02, 0)),
            (_, None) => {}
        }
    }
    if profile.strict {
        let last = doc.records.last().unwrap();
        if last.line_break != LineBreak::Eof {
            out.push(lines.at(Rule::T01, last.span.end));
        }
    }
}
