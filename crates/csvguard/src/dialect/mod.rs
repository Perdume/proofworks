//! Executable models of eight popular CSV readers, each checked against the real one (see
//! `tests/corpus.rs` and `research/csvguard/`).
//!
//! A model answers one question: given a CSV document, which rows does the reader return
//! when it is called the way most programs call it (default options, the whole document)?
//! Models take `&str`: decoding is not modelled, and every reader here is given UTF-8.
//!
//! A [`Reading`] is the rows the reader returned before it stopped, and the error it
//! reported, if any. Readers that return nothing at all on an error (pandas, csv-parse)
//! have no rows when there is an error. Fields are `None` where the reader returns
//! `nil`/`null` instead of a string (Ruby for an empty unquoted field, PHP for a blank
//! line).

use alloc::string::String;
use alloc::vec::Vec;

mod csv_parse;
mod go;
mod pandas;
mod papaparse;
mod php;
mod python;
mod ruby;
mod rust_csv;

/// A CSV reader, at the version this crate models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dialect {
    /// CPython 3.13 `csv.reader` (default `excel` dialect) over a file opened with
    /// `newline=''`.
    Python,
    /// pandas 3.0 `read_csv(header=None, dtype=str, keep_default_na=False,
    /// na_filter=False)` (C engine).
    Pandas,
    /// Go 1.24 `encoding/csv`, a default `csv.NewReader`, records read with `Read`.
    Go,
    /// Rust `csv` 1.3 (csv-core 0.1), a default `ReaderBuilder` with
    /// `has_headers(false)` (the header row is reported as a row), `records()`.
    Rust,
    /// papaparse 5.7 `Papa.parse(text)` with no configuration.
    Papaparse,
    /// Node.js `csv-parse` 6.1, the synchronous `parse(text)` with no options.
    CsvParse,
    /// Ruby 3.3 `csv` 3.2 (`CSV.new(text).each`), default options.
    Ruby,
    /// PHP 8.3 `fgetcsv($stream)` with its default arguments (escape `\`).
    Php,
}

/// What a reader made of a document.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Reading {
    /// The rows returned (for a failed read: those returned before the error, or none for
    /// readers that return nothing on an error).
    pub rows: Vec<Vec<Option<String>>>,
    /// `Some(kind)` if the reader reported an error (or, for papaparse, any problem in its
    /// `errors` list: codes sorted and joined by `+`). [`RUNAWAY`] is not the reader's
    /// error but the model's limit: see [`Reading::beyond_model`].
    pub error: Option<String>,
}

/// The `error` of a [`Reading`] that the model did not follow to its end.
///
/// pandas reads a line that starts with blanks, after a line ended by a lone carriage
/// return, by going back in its input, and can read the same lines again (the 262,145
/// rows of FINDINGS 2). The model follows that exactly while reading again stays within an
/// allowance of 128 MiB (64 bytes for a row, 24 for a field, one for a byte of a value or
/// a step of the tokenizer), which every document of the oracle corpus does. Past it the
/// model stops with this error and no rows: it says nothing about what pandas returns.
pub const RUNAWAY: &str = "runaway";

impl Reading {
    /// The rows as strings, with `None` read as an empty string.
    pub fn table(&self) -> Vec<Vec<&str>> {
        self.rows.iter().map(|r| r.iter().map(|f| f.as_deref().unwrap_or("")).collect()).collect()
    }

    /// The model stopped at a limit of its own ([`RUNAWAY`]): this is neither what the
    /// reader returns nor an error it reports.
    pub fn beyond_model(&self) -> bool {
        self.error.as_deref() == Some(RUNAWAY)
    }
}

impl Dialect {
    /// All eight, in a fixed order (the column order of the oracle record).
    pub const ALL: [Dialect; 8] = [
        Dialect::Python,
        Dialect::Pandas,
        Dialect::Go,
        Dialect::Rust,
        Dialect::Papaparse,
        Dialect::CsvParse,
        Dialect::Ruby,
        Dialect::Php,
    ];

    /// Short identifier used on the command line and in reports.
    pub fn id(self) -> &'static str {
        match self {
            Dialect::Python => "python",
            Dialect::Pandas => "pandas",
            Dialect::Go => "go",
            Dialect::Rust => "rust",
            Dialect::Papaparse => "papaparse",
            Dialect::CsvParse => "csv-parse",
            Dialect::Ruby => "ruby",
            Dialect::Php => "php",
        }
    }

    /// The reader and the call that is modelled.
    pub fn describe(self) -> &'static str {
        match self {
            Dialect::Python => "Python 3.13 csv.reader(open(path, newline=''))",
            Dialect::Pandas => "pandas 3.0 read_csv(path, header=None, dtype=str, na_filter=False)",
            Dialect::Go => "Go 1.24 encoding/csv NewReader(f).Read()",
            Dialect::Rust => "Rust csv 1.3 ReaderBuilder::new().has_headers(false) .records()",
            Dialect::Papaparse => "papaparse 5.7 Papa.parse(text)",
            Dialect::CsvParse => "csv-parse 6.1 parse(text) (csv-parse/sync)",
            Dialect::Ruby => "Ruby 3.3 csv 3.2 CSV.new(text).each",
            Dialect::Php => "PHP 8.3 fgetcsv($stream)",
        }
    }

    /// The dialect with this [`Dialect::id`].
    pub fn from_id(id: &str) -> Option<Dialect> {
        Dialect::ALL.into_iter().find(|d| d.id() == id)
    }

    /// Read `text` the way this reader does.
    pub fn read(self, text: &str) -> Reading {
        match self {
            Dialect::Python => python::read(text),
            Dialect::Pandas => pandas::read(text),
            Dialect::Go => go::read(text),
            Dialect::Rust => rust_csv::read(text),
            Dialect::Papaparse => papaparse::read(text),
            Dialect::CsvParse => csv_parse::read(text),
            Dialect::Ruby => ruby::read(text),
            Dialect::Php => php::read(text),
        }
    }
}

/// The line ending and delimiter papaparse guesses for `text` (`None`: it finds no
/// delimiter, reports `UndetectableDelimiter` and splits on commas).
pub fn papaparse_guesses(text: &str) -> (&'static str, Option<&'static str>) {
    papaparse::guesses(text)
}

/// The row separator Ruby's `CSV` picks for `text` with `row_sep: :auto`.
pub fn ruby_row_sep(text: &str) -> &'static str {
    ruby::row_sep(text)
}

/// Bytes to `String`. Every model splits only at ASCII bytes, so the pieces of a `&str` are
/// valid UTF-8; the lossy conversion never actually replaces anything.
pub(crate) fn string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
