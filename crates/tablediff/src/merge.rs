//! Many tables into one through an [`Alignment`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::align::Alignment;
use crate::hash::Interner;
use crate::norm::{Encoder, Normalize, header_key, is_blank};
use crate::{Error, Table};

/// Duplicate rows to drop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dedupe {
    /// Keep every row.
    #[default]
    None,
    /// Drop a row whose output cells (the source column aside) equal an earlier row's.
    Exact,
    /// The same after [`MergeOptions::normalize`].
    Normalized,
}

/// Options for [`merge`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeOptions {
    /// Add a first column with this header naming each row's source table.
    pub source_col: Option<String>,
    /// The source names, one per table (file and sheet name); table `t` without one is
    /// called `t + 1`.
    pub source_labels: Vec<String>,
    pub dedupe: Dedupe,
    /// How cells compare for [`Dedupe::Normalized`].
    pub normalize: Normalize,
    /// Drop rows whose cells are all blank.
    pub skip_blank_rows: bool,
    /// Drop total rows: rows whose first non-blank cell is one of [`TOTAL_WORDS`] (compared by
    /// [`header_key`](crate::header_key), so `합 계` and `[합계]` count).
    pub skip_total_rows: bool,
}

/// Labels of total and subtotal rows, compared by [`header_key`](crate::header_key).
pub const TOTAL_WORDS: &[&str] =
    &["합계", "소계", "총계", "누계", "총합계", "계", "합", "total", "subtotal", "grandtotal"];

/// Why a row was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Blank,
    Total,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub table: usize,
    pub row: usize,
    pub reason: SkipReason,
}

/// A row dropped as a duplicate of an earlier one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    pub table: usize,
    pub row: usize,
    pub first_table: usize,
    pub first_row: usize,
}

/// The result of [`merge`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub table: Table,
    /// `(table, row)` each output row came from.
    pub origin: Vec<(usize, usize)>,
    pub duplicates: Vec<Duplicate>,
    pub skipped: Vec<Skipped>,
}

fn is_total_row(row: &[String]) -> bool {
    row.iter().find(|c| !is_blank(c)).is_some_and(|c| {
        let k = header_key(c);
        TOTAL_WORDS.iter().any(|w| *w == k)
    })
}

/// Stacks the rows of `tables` under the union header of `alignment` (from
/// [`align_headers`](crate::align_headers) on their headers, possibly edited with
/// [`Alignment::join`] and [`Alignment::drop_column`]).
///
/// Rows keep their order: all of table 0, then table 1, and so on. A union column a table
/// does not have is blank in its rows. Every input row is in the output, in `duplicates`
/// or in `skipped`, so output rows = input rows − duplicates − skipped.
pub fn merge(tables: &[Table], alignment: &Alignment, opts: &MergeOptions) -> Result<Merged, Error> {
    if alignment.map.len() != tables.len() {
        return Err(Error::BadAlignment("one map row per table"));
    }
    for (t, m) in alignment.map.iter().enumerate() {
        if m.len() != alignment.union.len() {
            return Err(Error::BadAlignment("map row length differs from the union"));
        }
        let w = tables[t].width();
        if m.iter().flatten().any(|&c| c >= w) {
            return Err(Error::BadAlignment("column out of range"));
        }
    }
    let mut header = Vec::with_capacity(alignment.union.len() + 1);
    if let Some(name) = &opts.source_col {
        header.push(name.clone());
    }
    header.extend(alignment.union.iter().cloned());
    let total: usize = tables.iter().map(|t| t.rows.len()).sum();
    let norm = if opts.dedupe == Dedupe::Normalized { opts.normalize } else { Normalize::EXACT };
    let mut enc = Encoder::new(norm);
    let mut inter = Interner::with_capacity(if opts.dedupe == Dedupe::None { 0 } else { total });
    let mut first: Vec<(usize, usize)> = Vec::new();
    let mut out = Merged { origin: Vec::with_capacity(total), ..Merged::default() };
    let mut rows = Vec::with_capacity(total);
    let mut buf = Vec::new();
    for (t, table) in tables.iter().enumerate() {
        let label = opts.source_labels.get(t).cloned().unwrap_or_else(|| format!("{}", t + 1));
        let m = &alignment.map[t];
        for (r, row) in table.rows.iter().enumerate() {
            if opts.skip_blank_rows && row.iter().all(|c| is_blank(c)) {
                out.skipped.push(Skipped { table: t, row: r, reason: SkipReason::Blank });
                continue;
            }
            if opts.skip_total_rows && is_total_row(row) {
                out.skipped.push(Skipped { table: t, row: r, reason: SkipReason::Total });
                continue;
            }
            let cells = m.iter().map(|c| c.map_or_else(String::new, |c| String::from(table.cell(r, c))));
            if opts.dedupe != Dedupe::None {
                buf.clear();
                for c in m {
                    enc.push(&mut buf, c.map_or("", |c| table.cell(r, c)));
                }
                let id = inter.intern(&buf) as usize;
                if id < first.len() {
                    let (first_table, first_row) = first[id];
                    out.duplicates.push(Duplicate { table: t, row: r, first_table, first_row });
                    continue;
                }
                first.push((t, r));
            }
            let mut v = Vec::with_capacity(header.len());
            if opts.source_col.is_some() {
                v.push(label.clone());
            }
            v.extend(cells);
            rows.push(v);
            out.origin.push((t, r));
        }
    }
    out.table = Table::new(header, rows);
    Ok(out)
}
