//! Table comparison and merging without dependencies: `no_std` + `alloc`, `forbid(unsafe_code)`,
//! builds for wasm32.
//!
//! A table is a header and rows of strings ([`Table`]). The crate answers the questions an
//! office worker asks of two versions of a staff list, an order sheet or an inventory, and of
//! twenty branch files that should be one:
//!
//! - which column identifies a row ([`suggest_keys`], [`suggest_diff_keys`]),
//! - which rows were added, removed, moved, and which cells changed, with or without a key
//!   column ([`diff_keyed`], [`diff_unkeyed`]); [`apply`] replays a [`Diff`] on the old table
//!   and gives back the new one,
//! - which columns of several tables are the same column although the headers are written
//!   differently ([`align_headers`]),
//! - one table out of many, with an optional source column and duplicate rows removed
//!   ([`merge`]).
//!
//! Every row and column number is 0-based and counts data rows only: row `r` of a
//! [`Table`] built with [`Table::from_grid`]`(grid, h)` is grid row `h + 1 + r`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod align;
pub mod diff;
mod hash;
pub mod json;
pub mod keys;
pub mod merge;
pub mod norm;
mod seq;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use align::{AlignOptions, Alignment, JoinSuggestion, KOREAN_SYNONYMS, Match, Why, align_headers};
pub use diff::{
    CellChange, ColumnMap, Columns, Diff, DiffOptions, DupKey, NewCell, Summary, apply, diff_keyed, diff_unkeyed,
};
pub use keys::{KeyCandidate, KeyOptions, suggest_diff_keys, suggest_keys};
pub use merge::{Dedupe, Duplicate, MergeOptions, Merged, SkipReason, Skipped, TOTAL_WORDS, merge};
pub use norm::{Normalize, header_key, is_blank};

/// A header row and data rows. Rows may be ragged: a missing cell reads as `""`, and a
/// column beyond the header has the name `""`. [`Table::new`] pads everything to one width.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// A table padded to one width: the widest of the header and every row.
    pub fn new(header: Vec<String>, rows: Vec<Vec<String>>) -> Table {
        let mut t = Table { header, rows };
        t.pad();
        t
    }

    /// The rows of a sheet or CSV file with the header at `header_row` (0-based). Rows above
    /// the header are dropped; a `header_row` past the end gives an empty table.
    pub fn from_grid(mut grid: Vec<Vec<String>>, header_row: usize) -> Table {
        if header_row >= grid.len() {
            return Table::default();
        }
        let rows = grid.split_off(header_row + 1);
        let header = grid.pop().unwrap_or_default();
        Table::new(header, rows)
    }

    /// Pads the header and every row to [`Table::width`] with empty strings.
    pub fn pad(&mut self) {
        let w = self.width();
        self.header.resize(w, String::new());
        for r in &mut self.rows {
            r.resize(w, String::new());
        }
    }

    /// The number of columns: the widest of the header and every row.
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0).max(self.header.len())
    }

    /// The number of data rows.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The cell at data row `r`, column `c`; `""` when the row is short or out of range.
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.rows.get(r).and_then(|row| row.get(c)).map_or("", String::as_str)
    }

    /// The header name of column `c`; `""` past the header.
    pub fn name(&self, c: usize) -> &str {
        self.header.get(c).map_or("", String::as_str)
    }

    /// The first column whose header is exactly `name`.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|h| h == name)
    }

    /// Row `r` padded to `w` cells.
    pub fn padded_row(&self, r: usize, w: usize) -> Vec<String> {
        (0..w).map(|c| String::from(self.cell(r, c))).collect()
    }

    /// The header padded to `w` names.
    pub fn padded_header(&self, w: usize) -> Vec<String> {
        (0..w).map(|c| String::from(self.name(c))).collect()
    }
}

/// What went wrong. Every error is a caller mistake (a column that does not exist, a diff or
/// alignment that belongs to other tables); the algorithms themselves cannot fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// [`diff_keyed`] was given no key column.
    NoKeyColumns,
    /// A key column number is not a column of the old table.
    KeyColumnOutOfRange { col: usize, width: usize },
    /// A key column of the old table has no matching column in the new one.
    KeyColumnNotInB { col: usize, name: String },
    /// [`Alignment::join`] of two columns that both exist in one table.
    JoinConflict { table: usize, keep: usize, other: usize },
    /// A union column number past the end.
    UnionColumnOutOfRange { col: usize, len: usize },
    /// An alignment that does not fit the tables given to [`merge`].
    BadAlignment(&'static str),
    /// A diff that does not fit the table given to [`apply`].
    BadDiff(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoKeyColumns => f.write_str("no key column given"),
            Error::KeyColumnOutOfRange { col, width } => {
                write!(f, "key column {col} is out of range: the old table has {width} columns")
            }
            Error::KeyColumnNotInB { col, name } => {
                write!(f, "key column {col} ({name:?}) has no matching column in the new table")
            }
            Error::JoinConflict { table, keep, other } => {
                write!(f, "cannot join union columns {keep} and {other}: table {table} has both")
            }
            Error::UnionColumnOutOfRange { col, len } => {
                write!(f, "union column {col} is out of range: the alignment has {len} columns")
            }
            Error::BadAlignment(why) => write!(f, "alignment does not fit the tables: {why}"),
            Error::BadDiff(why) => write!(f, "diff does not fit the table: {why}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}
