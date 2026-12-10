//! What each reader makes of a document, next to what RFC 4180 says it holds.
//!
//! [`lint`] runs the portable check and all eight reader models, and for every reader
//! names the first place its rows differ from the RFC 4180 table ([`Difference`]), so a
//! report can say "Go fails with `quote` on line 2" and "pandas drops row 3" next to the
//! rule that explains it.
//!
//! [`lint`] keeps every reading and the table as strings: about nine copies of the
//! document's fields, each field a separate allocation. [`lint_summary`] gives the same
//! differences while holding only the parsed document and one reading at a time, for
//! large inputs (the command-line `lint` uses it).

use crate::dialect::{Dialect, RUNAWAY, Reading};
use crate::portable::{Profile, Violation, check};
use crate::reader;
use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// How a reader's rows first differ from the RFC 4180 table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// The reader reported an error (after returning `rows` rows), or, with the error
    /// [`RUNAWAY`], the model stopped following the reader: see [`Reading::beyond_model`].
    Error { error: String, rows: usize },
    /// The reader returned another number of rows (and agrees on the rows both have).
    Rows { got: usize, want: usize },
    /// Row `row` has another number of fields.
    Fields { row: usize, got: usize, want: usize },
    /// A value differs; `got` is `None` where the reader returns null/nil.
    Value { row: usize, field: usize, got: Option<String>, want: String },
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Error { error, .. } if error == RUNAWAY => {
                f.write_str("is not followed to its end: it reads the same lines again and again (runaway)")
            }
            Difference::Error { error, rows: 0 } => write!(f, "fails: {error}"),
            Difference::Error { error, rows } => write!(f, "fails after {rows} rows: {error}"),
            Difference::Rows { got, want } => write!(f, "{got} rows instead of {want}"),
            Difference::Fields { row, got, want } => write!(f, "row {}: {got} fields instead of {want}", row + 1),
            Difference::Value { row, field, got, want } => {
                write!(f, "row {} field {}: ", row + 1, field + 1)?;
                match got {
                    Some(g) => write!(f, "{g:?}")?,
                    None => f.write_str("null")?,
                }
                write!(f, " instead of {want:?}")
            }
        }
    }
}

/// One reader's result.
#[derive(Clone, Debug)]
pub struct ReaderResult {
    /// The reader.
    pub dialect: Dialect,
    /// What it returned.
    pub reading: Reading,
    /// How that differs from the RFC 4180 table, if it does (under the profile's
    /// allowances).
    pub difference: Option<Difference>,
}

/// The result of [`lint`].
#[derive(Clone, Debug)]
pub struct Report {
    /// Where the document leaves the profile.
    pub violations: Vec<Violation>,
    /// The RFC 4180 table (empty when the document is not UTF-8).
    pub table: Vec<Vec<String>>,
    /// Every reader's result, in [`Dialect::ALL`] order (empty when the document is not
    /// UTF-8: the models read text).
    pub readers: Vec<ReaderResult>,
}

impl Report {
    /// Readers grouped by identical readings, largest group first: who agrees with whom.
    pub fn groups(&self) -> Vec<Vec<&ReaderResult>> {
        let mut groups: Vec<Vec<&ReaderResult>> = Vec::new();
        for r in &self.readers {
            match groups.iter_mut().find(|g| g[0].reading == r.reading) {
                Some(g) => g.push(r),
                None => groups.push(Vec::from([r])),
            }
        }
        groups.sort_by_key(|g| core::cmp::Reverse(g.len()));
        groups
    }

    /// The readers that read the document differently from RFC 4180.
    pub fn disagreeing(&self) -> impl Iterator<Item = &ReaderResult> {
        self.readers.iter().filter(|r| r.difference.is_some())
    }
}

/// The differences of [`lint`] without the readings and the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Where the document leaves the profile.
    pub violations: Vec<Violation>,
    /// The document is UTF-8, so the readers were compared (otherwise `readers` is empty).
    pub utf8: bool,
    /// Rows of the RFC 4180 table.
    pub rows: usize,
    /// The most fields in one of its rows.
    pub width: usize,
    /// Every reader and how it differs from the table, in [`Dialect::ALL`] order.
    pub readers: Vec<(Dialect, Option<Difference>)>,
}

impl Summary {
    /// The readers that read the document differently from RFC 4180.
    pub fn disagreeing(&self) -> impl Iterator<Item = &(Dialect, Option<Difference>)> {
        self.readers.iter().filter(|r| r.1.is_some())
    }
}

/// [`lint`]'s violations and differences, in a fraction of its memory: the table is read
/// from the parsed document as needed, and each reading is dropped once compared.
pub fn lint_summary(src: &[u8], profile: Profile) -> Summary {
    let violations = check(src, profile);
    let Ok(text) = core::str::from_utf8(src) else {
        return Summary { violations, utf8: false, rows: 0, width: 0, readers: Vec::new() };
    };
    let doc = reader::parse(src);
    let ends_with_break = doc.records.last().is_some_and(|r| r.line_break != reader::LineBreak::Eof);
    let readers = Dialect::ALL
        .into_iter()
        .map(|d| (d, first_difference(d, &d.read(text), &doc, ends_with_break, profile)))
        .collect();
    let width = doc.records.iter().map(|r| r.fields.len()).max().unwrap_or(0);
    Summary { violations, utf8: true, rows: doc.records.len(), width, readers }
}

/// The RFC 4180 rows a reading is compared with.
trait Table {
    fn rows(&self) -> usize;
    fn fields(&self, row: usize) -> usize;
    fn value(&self, row: usize, field: usize) -> Cow<'_, str>;
}

impl Table for [Vec<String>] {
    fn rows(&self) -> usize {
        self.len()
    }
    fn fields(&self, row: usize) -> usize {
        self[row].len()
    }
    fn value(&self, row: usize, field: usize) -> Cow<'_, str> {
        Cow::Borrowed(&self[row][field])
    }
}

impl Table for reader::Document<'_> {
    fn rows(&self) -> usize {
        self.records.len()
    }
    fn fields(&self, row: usize) -> usize {
        self.records[row].fields.len()
    }
    fn value(&self, row: usize, field: usize) -> Cow<'_, str> {
        // the same conversion as the table of `lint` (a no-op on UTF-8 input)
        match self.records[row].fields[field].value(self.src) {
            Cow::Borrowed(b) => String::from_utf8_lossy(b),
            Cow::Owned(v) => Cow::Owned(crate::dialect::string(&v)),
        }
    }
}

/// Check `src` against `profile` and read it with every reader model.
pub fn lint(src: &[u8], profile: Profile) -> Report {
    let violations = check(src, profile);
    let Ok(text) = core::str::from_utf8(src) else {
        return Report { violations, table: Vec::new(), readers: Vec::new() };
    };
    let doc = reader::parse(src);
    let table: Vec<Vec<String>> =
        doc.rows().into_iter().map(|r| r.into_iter().map(|v| crate::dialect::string(&v)).collect()).collect();
    let ends_with_break = doc.records.last().is_some_and(|r| r.line_break != reader::LineBreak::Eof);
    let readers = Dialect::ALL
        .into_iter()
        .map(|d| {
            let reading = d.read(text);
            let difference = difference(d, &reading, &table, ends_with_break, profile);
            ReaderResult { dialect: d, reading, difference }
        })
        .collect();
    Report { violations, table, readers }
}

/// How `reading` first differs from `table` under `profile`. The default profile lets
/// Ruby read an empty field as nil, papaparse add a final `[""]` row after a final line
/// break, and papaparse report `UndetectableDelimiter`.
pub fn difference(
    d: Dialect,
    reading: &Reading,
    table: &[Vec<String>],
    ends_with_break: bool,
    profile: Profile,
) -> Option<Difference> {
    first_difference(d, reading, table, ends_with_break, profile)
}

fn first_difference<T: Table + ?Sized>(
    d: Dialect,
    reading: &Reading,
    table: &T,
    ends_with_break: bool,
    profile: Profile,
) -> Option<Difference> {
    let lenient = !profile.strict;
    if let Some(e) = &reading.error {
        if !(lenient && d == Dialect::Papaparse && e == "UndetectableDelimiter") {
            return Some(Difference::Error { error: e.clone(), rows: reading.rows.len() });
        }
    }
    let mut rows: &[Vec<Option<String>>] = &reading.rows;
    if lenient
        && d == Dialect::Papaparse
        && ends_with_break
        && rows.len() == table.rows() + 1
        && rows.last().is_some_and(|r| r.len() == 1 && r[0].as_deref() == Some(""))
    {
        rows = &rows[..table.rows()];
    }
    for (i, got) in rows.iter().take(table.rows()).enumerate() {
        let want = table.fields(i);
        for (j, g) in got.iter().take(want).enumerate() {
            let w = table.value(i, j);
            let same = match g {
                Some(g) => *g == w,
                None => lenient && d == Dialect::Ruby && w.is_empty(),
            };
            if !same {
                return Some(Difference::Value { row: i, field: j, got: g.clone(), want: w.into_owned() });
            }
        }
        if got.len() != want {
            return Some(Difference::Fields { row: i, got: got.len(), want });
        }
    }
    if rows.len() != table.rows() {
        return Some(Difference::Rows { got: rows.len(), want: table.rows() });
    }
    None
}
