//! Key column suggestions: which column (or pair of columns) identifies a row.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::Table;
use crate::diff::{DiffOptions, map_columns};
use crate::hash::Interner;
use crate::norm::{Encoder, Normalize, header_key, is_blank};

/// A column or pair of columns that could identify rows.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyCandidate {
    /// Columns of the table (of `a` for [`suggest_diff_keys`]).
    pub cols: Vec<usize>,
    pub names: Vec<String>,
    /// Distinct keys / rows with a key (1.0: every key is unique). For
    /// [`suggest_diff_keys`], the lower of the two tables.
    pub unique_ratio: f64,
    /// Rows whose key cells are all blank / all rows. For [`suggest_diff_keys`], the higher.
    pub blank_ratio: f64,
    /// The column counts 1, 2, 3, … down the rows (`순번`, `No.`): unique, but a deleted row
    /// renumbers everything below it, so it makes a poor key between versions.
    pub row_number: bool,
    /// The header looks like an identifier (`사번`, `학번`, `주문번호`, `ID`, `코드`).
    pub name_hint: bool,
    /// [`suggest_diff_keys`] only: distinct keys present in both tables / distinct keys in
    /// either. A real identifier stays high between versions; a column that is unique by
    /// chance (amounts, timestamps) does not.
    pub overlap: Option<f64>,
}

impl KeyCandidate {
    /// Every row has a key and no key repeats.
    pub fn is_perfect(&self) -> bool {
        self.unique_ratio >= 1.0 && self.blank_ratio <= 0.0
    }
}

/// Options for [`suggest_keys`] and [`suggest_diff_keys`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyOptions {
    /// How key cells compare. Default: spaces only (`" E001"` is `"E001"`).
    pub normalize: Normalize,
    /// Also try pairs of columns when no single column is a perfect key (`반` + `번호`).
    /// Default on.
    pub pairs: bool,
}

impl Default for KeyOptions {
    fn default() -> Self {
        KeyOptions { normalize: Normalize { spaces: true, ..Normalize::EXACT }, pairs: true }
    }
}

const PAIR_POOL: usize = 6;
const HINT_SUFFIX: &[&str] = &["id", "번호", "코드", "code", "no", "key", "번"];
const HINT_EXACT: &[&str] = &["사번", "학번", "아이디", "고유번호", "ssn"];

fn name_hint(name: &str) -> bool {
    let k = header_key(name);
    !k.is_empty() && (HINT_EXACT.contains(&k.as_str()) || HINT_SUFFIX.iter().any(|s| k.ends_with(s)))
}

fn is_row_number(t: &Table, c: usize) -> bool {
    if t.rows.len() < 3 {
        return false;
    }
    let mut prev: Option<u64> = None;
    for r in 0..t.rows.len() {
        let s = t.cell(r, c).trim();
        if s.is_empty() || s.len() > 18 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let v: u64 = s.bytes().fold(0, |acc, d| acc * 10 + u64::from(d - b'0'));
        if prev.is_some_and(|p| v != p + 1) {
            return false;
        }
        prev = Some(v);
    }
    true
}

/// Key ids of one table for `cols`; `None` for a blank key.
fn key_ids(t: &Table, cols: &[usize], enc: &mut Encoder, inter: &mut Interner) -> Vec<Option<u32>> {
    let mut buf = Vec::new();
    (0..t.rows.len())
        .map(|r| {
            if cols.iter().all(|&c| is_blank(t.cell(r, c))) {
                return None;
            }
            buf.clear();
            for &c in cols {
                enc.push(&mut buf, t.cell(r, c));
            }
            Some(inter.intern(&buf))
        })
        .collect()
}

struct Stats {
    distinct: usize,
    keyed: usize,
    rows: usize,
}

impl Stats {
    fn of(ids: &[Option<u32>], n_ids: usize) -> Stats {
        let mut seen = vec![false; n_ids];
        let mut distinct = 0;
        let mut keyed = 0;
        for id in ids.iter().flatten() {
            keyed += 1;
            if !seen[*id as usize] {
                seen[*id as usize] = true;
                distinct += 1;
            }
        }
        Stats { distinct, keyed, rows: ids.len() }
    }

    fn unique(&self) -> f64 {
        if self.keyed == 0 { 0.0 } else { self.distinct as f64 / self.keyed as f64 }
    }

    fn blank(&self) -> f64 {
        if self.rows == 0 { 0.0 } else { (self.rows - self.keyed) as f64 / self.rows as f64 }
    }
}

fn score(k: &KeyCandidate) -> f64 {
    k.unique_ratio * (1.0 - k.blank_ratio)
}

fn bucket(k: &KeyCandidate) -> i64 {
    k.overlap.map_or(0, |o| (o * 20.0) as i64)
}

/// The ranking: row-number columns after the rest, then perfect keys first; among perfect keys
/// fewer columns, then higher overlap (in steps of 0.05), then an identifier-like name;
/// among the others a higher unique × non-blank score, then fewer columns, overlap, name.
/// Ties go to the leftmost columns.
fn rank(x: &KeyCandidate, y: &KeyCandidate) -> Ordering {
    let head = x.row_number.cmp(&y.row_number).then(y.is_perfect().cmp(&x.is_perfect()));
    let body = if x.is_perfect() && y.is_perfect() {
        x.cols.len().cmp(&y.cols.len()).then(bucket(y).cmp(&bucket(x))).then(y.name_hint.cmp(&x.name_hint))
    } else {
        score(y)
            .total_cmp(&score(x))
            .then(x.cols.len().cmp(&y.cols.len()))
            .then(bucket(y).cmp(&bucket(x)))
            .then(y.name_hint.cmp(&x.name_hint))
    };
    head.then(body).then_with(|| x.cols.cmp(&y.cols))
}

fn candidate(t: &Table, cols: Vec<usize>, sa: &Stats, sb: Option<&Stats>, row_number: bool) -> KeyCandidate {
    let names: Vec<String> = cols.iter().map(|&c| String::from(t.name(c))).collect();
    let (mut unique_ratio, mut blank_ratio) = (sa.unique(), sa.blank());
    if let Some(sb) = sb {
        unique_ratio = unique_ratio.min(sb.unique());
        blank_ratio = blank_ratio.max(sb.blank());
    }
    KeyCandidate {
        name_hint: names.iter().any(|n| name_hint(n)),
        cols,
        names,
        unique_ratio,
        blank_ratio,
        row_number,
        overlap: None,
    }
}

/// Distinct keys in both / distinct keys in either.
fn overlap(ia: &[Option<u32>], ib: &[Option<u32>], n_ids: usize) -> f64 {
    let mut mark = vec![0u8; n_ids];
    for id in ia.iter().flatten() {
        mark[*id as usize] |= 1;
    }
    for id in ib.iter().flatten() {
        mark[*id as usize] |= 2;
    }
    let either = mark.iter().filter(|&&m| m != 0).count();
    let both = mark.iter().filter(|&&m| m == 3).count();
    if either == 0 { 0.0 } else { both as f64 / either as f64 }
}

/// Ranks the columns of `table` as key candidates, best first. Every column with at least
/// one non-blank cell is listed; pairs of columns are added (from the six best single
/// columns) when no single column is a perfect key and the pair is more unique than either.
pub fn suggest_keys(table: &Table, opts: &KeyOptions) -> Vec<KeyCandidate> {
    suggest(table, None, opts)
}

/// Like [`suggest_keys`], for comparing `a` with `b`: columns of `a` that have a matching
/// column in `b` (by header, as [`diff_keyed`](crate::diff_keyed) pairs them with default
/// options), judged on both tables (the lower uniqueness, the higher blank ratio), with the
/// `overlap` of their values between the two.
pub fn suggest_diff_keys(a: &Table, b: &Table, opts: &KeyOptions) -> Vec<KeyCandidate> {
    suggest(a, Some(b), opts)
}

fn suggest(a: &Table, b: Option<&Table>, opts: &KeyOptions) -> Vec<KeyCandidate> {
    let w = a.width();
    let a_to_b: Vec<Option<usize>> = match b {
        Some(b) => map_columns(a, b, &DiffOptions::default()).a_to_b,
        None => (0..w).map(Some).collect(),
    };
    let mut enc = Encoder::new(opts.normalize);
    let mut eval = |cols: &[usize], row_number: bool| -> Option<KeyCandidate> {
        let mut inter = Interner::with_capacity(a.rows.len() + b.map_or(0, |b| b.rows.len()));
        let ia = key_ids(a, cols, &mut enc, &mut inter);
        let sa = Stats::of(&ia, inter.len());
        if sa.keyed == 0 {
            return None;
        }
        let Some(b) = b else {
            return Some(candidate(a, cols.to_vec(), &sa, None, row_number));
        };
        let cols_b: Vec<usize> = cols.iter().map(|&c| a_to_b[c].unwrap_or(usize::MAX)).collect();
        let ib = key_ids(b, &cols_b, &mut enc, &mut inter);
        let sb = Stats::of(&ib, inter.len());
        let mut k =
            candidate(a, cols.to_vec(), &sa, Some(&sb), row_number || (cols.len() == 1 && is_row_number(b, cols_b[0])));
        k.overlap = Some(overlap(&ia, &ib, inter.len()));
        Some(k)
    };
    let mut singles: Vec<KeyCandidate> =
        (0..w).filter(|&c| a_to_b[c].is_some()).filter_map(|c| eval(&[c], is_row_number(a, c))).collect();
    singles.sort_by(rank);
    let mut out = singles.clone();
    if opts.pairs && !singles.iter().any(|k| k.is_perfect() && !k.row_number) {
        let pool: Vec<&KeyCandidate> = singles.iter().filter(|k| !k.row_number).take(PAIR_POOL).collect();
        for i in 0..pool.len() {
            for j in i + 1..pool.len() {
                let (x, y) = (pool[i], pool[j]);
                let mut cols = vec![x.cols[0], y.cols[0]];
                cols.sort_unstable();
                if let Some(k) = eval(&cols, false) {
                    if k.unique_ratio > x.unique_ratio.max(y.unique_ratio) {
                        out.push(k);
                    }
                }
            }
        }
        out.sort_by(rank);
    }
    out
}
