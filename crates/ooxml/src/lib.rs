//! A SpreadsheetML (`.xlsx`) writer that keeps every cell exactly as given.
//!
//! Opening a CSV in Excel turns `010-1234` and `00123` into numbers, `1-2` into a date and a
//! 16-digit card number into `4123456789012340`. Writing the table as an `.xlsx` with each
//! cell's type decided up front avoids all of that: a [`Value::Text`] cell is a string in
//! Excel no matter what it looks like, and a [`Value::Number`] cell (a canonical decimal of
//! at most 15 digits) gets a number format that shows every digit, so `123456789012` is not
//! displayed as `1.23457E+11`.
//!
//! - [`WorkbookWriter`]: sheets and rows in, a [`Package`] (part name → bytes) out. Zipping
//!   the parts is left to the caller (`zipkit` in this workspace), so this crate has no
//!   compression code and no dependencies.
//! - Text is written with the `ST_Xstring` escapes ([`xml`]): control characters, a literal
//!   `_x000D_`, leading and trailing spaces, carriage returns all survive.
//! - Excel's limits are enforced and reported, never silently: cells over 32,767 UTF-16
//!   units, rows over 16,384 cells, sheets over 1,048,576 rows (split with the header
//!   repeated), sheet names Excel refuses ([`Report`]).
//! - Header rows bold and frozen, optional filter buttons, column widths estimated (Hangul
//!   counted double), columns marked as text stay text when edited later.
//! - [`reader`]: reads such packages back (used by the gate; also reads other writers' shared
//!   and inline strings).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod reader;
mod writer;
pub mod xml;

pub use writer::{CellPos, Fill, Look, Report, SheetOptions, WorkbookWriter, sheet_name};

use alloc::string::String;
use alloc::vec::Vec;

/// Rows per sheet.
pub const MAX_ROWS: usize = 1_048_576;
/// Columns per sheet.
pub const MAX_COLS: usize = 16_384;
/// Characters per cell (counted in UTF-16 code units, as Excel stores them).
pub const MAX_CELL_UNITS: usize = 32_767;
/// Digits a number may have and still be shown and stored exactly.
pub const MAX_DIGITS: usize = 15;

/// A cell to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// No cell.
    Empty,
    /// A string, kept exactly.
    Text(&'a str),
    /// A canonical decimal (see [`number_shape`]). Anything else is written as text and
    /// reported.
    Number(&'a str),
}

/// One part of the package: a ZIP entry name (no leading `/`) and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Entry name, e.g. `xl/worksheets/sheet1.xml`.
    pub name: String,
    /// Contents (UTF-8 XML).
    pub data: Vec<u8>,
}

/// A finished workbook: the parts in the order they should be zipped, and what changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// The parts; `[Content_Types].xml` first.
    pub parts: Vec<Part>,
    /// What had to change to fit Excel's limits.
    pub report: Report,
}

impl Package {
    /// The bytes of the part called `name`.
    pub fn part(&self, name: &str) -> Option<&[u8]> {
        self.parts.iter().find(|p| p.name == name).map(|p| p.data.as_slice())
    }
}

/// If `s` is a canonical decimal Excel stores and shows exactly, the number of digits after
/// the decimal point.
///
/// Canonical: an optional `-`, then `0` or a digit string not starting with `0`, then
/// optionally `.` and digits not ending in `0`; not `-0`; at most 15 digits in all (a single
/// `0` before the point does not count). So `0`, `-12`, `3.14`, `0.05`, `123456789012345`
/// qualify; `007`, `1.50`, `+1`, `1e5`, `1,000`, `.5`, `1234567890123456` do not.
pub fn number_shape(s: &str) -> Option<usize> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) || (int.len() > 1 && int.starts_with('0')) {
        return None;
    }
    let frac_len = match frac {
        None => 0,
        Some(f) => {
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) || f.ends_with('0') {
                return None;
            }
            f.len()
        }
    };
    if s.starts_with('-') && int == "0" && frac.is_none() {
        return None;
    }
    let int_digits = if int == "0" { 0 } else { int.len() };
    if int_digits + frac_len > MAX_DIGITS || (int_digits + frac_len == 0 && int != "0") {
        return None;
    }
    Some(frac_len)
}

/// Column letters of a 0-based column index: 0 → `A`, 25 → `Z`, 26 → `AA`.
pub fn col_name(mut col: usize) -> String {
    let mut buf = [0u8; 4];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'A' + (col % 26) as u8;
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    String::from(core::str::from_utf8(&buf[i..]).unwrap_or("A"))
}

/// 0-based column index of column letters (`A` → 0). `None` if not letters or beyond `XFD`.
pub fn col_index(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut n = 0usize;
    for b in letters.bytes() {
        if !b.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + (b - b'A' + 1) as usize;
    }
    (n <= MAX_COLS).then(|| n - 1)
}
