//! Row and cell differences between an old table `a` and a new table `b`.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::align::{AlignOptions, Match, align_headers};
use crate::hash::{Groups, Interner};
use crate::norm::{Encoder, Normalize, is_blank};
use crate::seq;
use crate::{Error, Table};

/// How the columns of `a` and `b` are paired.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Columns {
    /// By header name, with [`DiffOptions::align`] ([`align_headers`] on the two headers).
    #[default]
    ByHeader,
    /// Column `i` of `a` is column `i` of `b`.
    ByPosition,
}

/// Options for [`diff_keyed`] and [`diff_unkeyed`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// When two cells (and two keys) are equal. Default exact.
    pub normalize: Normalize,
    /// Row order does not matter: no moved rows, and [`diff_unkeyed`] matches equal rows
    /// wherever they are (and reports no changed cells, since without a key or an order there
    /// is nothing to say which old row a new row replaces).
    pub ignore_order: bool,
    pub columns: Columns,
    /// Header matching for [`Columns::ByHeader`].
    pub align: AlignOptions,
}

/// How the columns of `a` and `b` correspond.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnMap {
    /// The headers, padded to each table's width.
    pub header_a: Vec<String>,
    pub header_b: Vec<String>,
    /// For each column of `b`, the column of `a` it compares with.
    pub b_to_a: Vec<Option<usize>>,
    /// For each column of `a`, the column of `b` it compares with.
    pub a_to_b: Vec<Option<usize>>,
    /// Columns of `b` with no column in `a`, and of `a` with none in `b`.
    pub added: Vec<usize>,
    pub removed: Vec<usize>,
    /// Columns paired other than by exact header text (`table` is 1, `col` a column of `b`,
    /// `union` the column of `a`).
    pub fuzzy: Vec<Match>,
}

impl ColumnMap {
    /// `(column of a, column of b)` for every column the tables share, in `a` order.
    pub fn shared(&self) -> Vec<(usize, usize)> {
        self.a_to_b.iter().enumerate().filter_map(|(ca, cb)| cb.map(|cb| (ca, cb))).collect()
    }
}

/// One cell whose value changed in a row present in both tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellChange {
    /// The row's key cells as written in `a` (empty for [`diff_unkeyed`]).
    pub key: Vec<String>,
    pub row_a: usize,
    pub row_b: usize,
    /// The column in `a` and in `b` (different when the columns were reordered).
    pub col: usize,
    pub col_b: usize,
    pub old: String,
    pub new: String,
}

/// A non-empty cell of a matched row in a column that only `b` has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCell {
    pub row_b: usize,
    pub col_b: usize,
    pub value: String,
}

/// A key that more than one row of one table has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupKey {
    /// The key cells as written in the first of the rows.
    pub key: Vec<String>,
    /// The rows, in order. The k-th of them pairs with the k-th row of the other table that
    /// has the same key.
    pub rows: Vec<usize>,
}

/// The differences between `a` and `b`. Row numbers count data rows from 0.
///
/// Every row of `b` is in exactly one of `matched` (as `.1`) and `added_rows`, and every row
/// of `a` in exactly one of `matched` (as `.0`) and `removed_rows`; [`apply`] rebuilds `b`
/// from `a` and this.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub columns: ColumnMap,
    /// The key columns of `a` ([`diff_keyed`]); empty for [`diff_unkeyed`].
    pub key_cols: Vec<usize>,
    pub rows_a: usize,
    pub rows_b: usize,
    /// `(row of a, row of b)` for each row present in both, sorted by the row of `b`.
    pub matched: Vec<(usize, usize)>,
    /// Rows of `b` that are not in `a`, ascending.
    pub added_rows: Vec<usize>,
    /// The cells of each added row (padded to the width of `b`), in the order of
    /// `added_rows`.
    pub added_cells: Vec<Vec<String>>,
    /// Rows of `a` that are not in `b`, ascending.
    pub removed_rows: Vec<usize>,
    /// Changed cells of matched rows, sorted by `(row_b, col_b)`.
    pub changed: Vec<CellChange>,
    /// Cells of matched rows in columns only `b` has, sorted by `(row_b, col_b)`.
    pub new_cells: Vec<NewCell>,
    pub dup_keys_a: Vec<DupKey>,
    pub dup_keys_b: Vec<DupKey>,
    /// Rows whose key cells are all blank. They pair only with a row of the other table
    /// whose key is blank too and whose shared cells are all equal.
    pub blank_keys_a: Vec<usize>,
    pub blank_keys_b: Vec<usize>,
    /// Matched rows that changed place, `(row of a, row of b)` sorted by the row of `b`.
    /// [`diff_keyed`]: the fewest matched rows whose removal leaves the rest in the same
    /// order in both tables. [`diff_unkeyed`]: a removed and an added row with equal cells.
    pub moved: Vec<(usize, usize)>,
}

/// Counts for a summary line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub rows_a: usize,
    pub rows_b: usize,
    pub added_rows: usize,
    pub removed_rows: usize,
    pub changed_rows: usize,
    pub changed_cells: usize,
    pub moved_rows: usize,
    pub added_cols: usize,
    pub removed_cols: usize,
    pub dup_keys_a: usize,
    pub dup_keys_b: usize,
    pub blank_keys_a: usize,
    pub blank_keys_b: usize,
}

impl Diff {
    /// No added, removed, changed or moved rows and the same columns.
    pub fn is_empty(&self) -> bool {
        self.added_rows.is_empty()
            && self.removed_rows.is_empty()
            && self.changed.is_empty()
            && self.moved.is_empty()
            && self.columns.added.is_empty()
            && self.columns.removed.is_empty()
    }

    pub fn summary(&self) -> Summary {
        let mut changed_rows = 0;
        let mut last = usize::MAX;
        for c in &self.changed {
            if c.row_b != last {
                changed_rows += 1;
                last = c.row_b;
            }
        }
        Summary {
            rows_a: self.rows_a,
            rows_b: self.rows_b,
            added_rows: self.added_rows.len(),
            removed_rows: self.removed_rows.len(),
            changed_rows,
            changed_cells: self.changed.len(),
            moved_rows: self.moved.len(),
            added_cols: self.columns.added.len(),
            removed_cols: self.columns.removed.len(),
            dup_keys_a: self.dup_keys_a.len(),
            dup_keys_b: self.dup_keys_b.len(),
            blank_keys_a: self.blank_keys_a.len(),
            blank_keys_b: self.blank_keys_b.len(),
        }
    }
}

/// Pairs the columns of `a` and `b` as [`DiffOptions::columns`] says.
pub fn map_columns(a: &Table, b: &Table, opts: &DiffOptions) -> ColumnMap {
    let (wa, wb) = (a.width(), b.width());
    let header_a = a.padded_header(wa);
    let header_b = b.padded_header(wb);
    let mut b_to_a = vec![None; wb];
    let mut fuzzy = Vec::new();
    match opts.columns {
        Columns::ByPosition => {
            for (cb, slot) in b_to_a.iter_mut().enumerate().take(wa) {
                *slot = Some(cb);
            }
        }
        Columns::ByHeader => {
            let al = align_headers(&[header_a.clone(), header_b.clone()], &opts.align);
            for u in 0..al.union.len() {
                if let (Some(ca), Some(cb)) = (al.map[0][u], al.map[1][u]) {
                    b_to_a[cb] = Some(ca);
                }
            }
            fuzzy = al.fuzzy;
        }
    }
    let mut a_to_b = vec![None; wa];
    for (cb, ca) in b_to_a.iter().enumerate() {
        if let Some(ca) = *ca {
            a_to_b[ca] = Some(cb);
        }
    }
    let added = (0..wb).filter(|&c| b_to_a[c].is_none()).collect();
    let removed = (0..wa).filter(|&c| a_to_b[c].is_none()).collect();
    ColumnMap { header_a, header_b, b_to_a, a_to_b, added, removed, fuzzy }
}

/// The raw shared cells of every row, back to back (0xFF after each), for a quick "row
/// unchanged" test: equal bytes mean equal cells, so normalization is only needed for rows
/// whose raw cells differ.
struct Arena {
    bytes: Vec<u8>,
    ends: Vec<usize>,
}

impl Arena {
    fn get(&self, r: usize) -> &[u8] {
        let start = if r == 0 { 0 } else { self.ends[r - 1] };
        &self.bytes[start..self.ends[r]]
    }
}

/// Interns each row's key: the normalized key cells, or for a blank key 0xFE and the
/// normalized shared cells (0xFE never starts a non-blank key: UTF-8 has no 0xFE byte).
/// Without a key, the key is the normalized shared cells. With a key, also returns every
/// row's raw shared cells in an [`Arena`].
fn row_ids(
    t: &Table,
    key: Option<&[usize]>,
    shared: &[usize],
    enc: &mut Encoder,
    inter: &mut Interner,
) -> (Vec<u32>, Vec<bool>, Arena) {
    let n = t.rows.len();
    let mut ids = Vec::with_capacity(n);
    let mut blanks = Vec::with_capacity(if key.is_some() { n } else { 0 });
    let mut arena = Arena { bytes: Vec::new(), ends: Vec::with_capacity(if key.is_some() { n } else { 0 }) };
    let mut buf = Vec::new();
    for r in 0..n {
        buf.clear();
        match key {
            Some(k) => {
                if r == 1 {
                    // Room for the rest, judged by the first row.
                    arena.bytes.reserve(arena.bytes.len() * (n - 1));
                }
                let row = &t.rows[r];
                for &c in shared {
                    arena.bytes.extend_from_slice(row.get(c).map_or("", String::as_str).as_bytes());
                    arena.bytes.push(0xFF);
                }
                arena.ends.push(arena.bytes.len());
                let blank = k.iter().all(|&c| is_blank(t.cell(r, c)));
                let cols = if blank {
                    buf.push(0xFE);
                    shared
                } else {
                    k
                };
                for &c in cols {
                    enc.push(&mut buf, t.cell(r, c));
                }
                blanks.push(blank);
            }
            None => {
                for &c in shared {
                    enc.push(&mut buf, t.cell(r, c));
                }
            }
        }
        ids.push(inter.intern(&buf));
    }
    (ids, blanks, arena)
}

/// Pairs rows with equal ids in occurrence order: the k-th row of `a` with id x and the k-th
/// row of `b` with id x. Returns (matched, removed, added).
fn pair_by_id(ids_a: &[u32], ids_b: &[u32], n_ids: usize) -> (Vec<(usize, usize)>, Vec<usize>, Vec<usize>) {
    let ga = Groups::new(ids_a, n_ids);
    let gb = Groups::new(ids_b, n_ids);
    let mut matched = Vec::with_capacity(ids_a.len().min(ids_b.len()));
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for id in 0..n_ids {
        let (ra, rb) = (ga.get(id), gb.get(id));
        let k = ra.len().min(rb.len());
        matched.extend(ra[..k].iter().zip(&rb[..k]).map(|(&x, &y)| (x as usize, y as usize)));
        removed.extend(ra[k..].iter().map(|&x| x as usize));
        added.extend(rb[k..].iter().map(|&x| x as usize));
    }
    (matched, removed, added)
}

fn dup_keys(t: &Table, ids: &[u32], blanks: &[bool], n_ids: usize, key: &[usize]) -> Vec<DupKey> {
    let g = Groups::new(ids, n_ids);
    let mut out: Vec<DupKey> = (0..n_ids)
        .map(|id| g.get(id))
        .filter(|rows| rows.len() > 1 && !blanks[rows[0] as usize])
        .map(|rows| DupKey {
            key: key.iter().map(|&c| String::from(t.cell(rows[0] as usize, c))).collect(),
            rows: rows.iter().map(|&r| r as usize).collect(),
        })
        .collect();
    out.sort_by_key(|d| d.rows[0]);
    out
}

/// Compares two versions of a table by key columns.
///
/// `key_cols` are columns of `a`; the matching columns of `b` come from
/// [`DiffOptions::columns`]. Rows pair by key after [`DiffOptions::normalize`]. A key that
/// several rows share pairs its rows in order (the first with the first) and is listed in
/// `dup_keys_a` / `dup_keys_b`. A row whose key cells are all blank pairs only with a row of
/// the other table that has a blank key and equal shared cells. Matched rows are compared
/// cell by cell over the shared columns.
///
/// ```
/// use tablediff::{diff_keyed, DiffOptions, Table};
/// let t = |rows: &[&[&str]]| Table::from_grid(rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect(), 0);
/// let a = t(&[&["사번", "이름", "부서"], &["1", "김", "인사"], &["2", "이", "재무"]]);
/// let b = t(&[&["부서", "사번", "이름"], &["영업", "1", "김"], &["개발", "3", "박"]]);
/// let d = diff_keyed(&a, &b, &[0], &DiffOptions::default()).unwrap();
/// assert_eq!((d.added_rows, d.removed_rows), (vec![1], vec![1]));
/// assert_eq!((d.changed[0].old.as_str(), d.changed[0].new.as_str()), ("인사", "영업"));
/// ```
pub fn diff_keyed(a: &Table, b: &Table, key_cols: &[usize], opts: &DiffOptions) -> Result<Diff, Error> {
    let cm = map_columns(a, b, opts);
    if key_cols.is_empty() {
        return Err(Error::NoKeyColumns);
    }
    let wa = cm.header_a.len();
    let mut key_b = Vec::with_capacity(key_cols.len());
    for &c in key_cols {
        if c >= wa {
            return Err(Error::KeyColumnOutOfRange { col: c, width: wa });
        }
        match cm.a_to_b[c] {
            Some(cb) => key_b.push(cb),
            None => return Err(Error::KeyColumnNotInB { col: c, name: cm.header_a[c].clone() }),
        }
    }
    let shared = cm.shared();
    let sa: Vec<usize> = shared.iter().map(|p| p.0).collect();
    let sb: Vec<usize> = shared.iter().map(|p| p.1).collect();
    let mut inter = Interner::with_capacity(a.rows.len() + b.rows.len());
    let mut enc = Encoder::new(opts.normalize);
    let (ids_a, blank_a, rows_a) = row_ids(a, Some(key_cols), &sa, &mut enc, &mut inter);
    let (ids_b, blank_b, rows_b) = row_ids(b, Some(&key_b), &sb, &mut enc, &mut inter);
    let n_ids = inter.len();
    drop(inter);
    let (matched, removed, added) = pair_by_id(&ids_a, &ids_b, n_ids);
    let moved = if opts.ignore_order { Vec::new() } else { out_of_order(&matched) };
    let same = |ra: usize, rb: usize| rows_a.get(ra) == rows_b.get(rb);
    let mut d = finish(a, b, cm, key_cols.to_vec(), matched, removed, added, moved, opts.normalize, &same);
    d.dup_keys_a = dup_keys(a, &ids_a, &blank_a, n_ids, key_cols);
    d.dup_keys_b = dup_keys(b, &ids_b, &blank_b, n_ids, &key_b);
    d.blank_keys_a = (0..blank_a.len()).filter(|&r| blank_a[r]).collect();
    d.blank_keys_b = (0..blank_b.len()).filter(|&r| blank_b[r]).collect();
    Ok(d)
}

/// The fewest matched pairs whose removal leaves the rest increasing in both tables (of
/// several such sets, the one that leaves the rows closest to their old place).
fn out_of_order(matched: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut by_a: Vec<(u32, u32)> = matched.iter().map(|&(x, y)| (x as u32, y as u32)).collect();
    by_a.sort_unstable();
    let mut keep = vec![false; by_a.len()];
    for k in seq::lis_pairs(&by_a) {
        keep[k] = true;
    }
    let mut moved: Vec<(usize, usize)> =
        by_a.iter().zip(&keep).filter(|(_, k)| !**k).map(|(p, _)| (p.0 as usize, p.1 as usize)).collect();
    moved.sort_unstable_by_key(|p| p.1);
    moved
}

/// Compares two versions of a table that have no key column, by row order.
///
/// Rows are equal when their shared cells are equal after [`DiffOptions::normalize`]. The
/// row sequences are aligned (common prefix and suffix, patience anchors on rows that occur
/// once in each table, recursion into the gaps, an exact LCS for small gaps without such
/// rows). In each run of removed and added rows between aligned rows, a removed and an added
/// row become one changed row when at least half of the shared cells (and at least one) are
/// equal, choosing the pairs in order that keep the most equal cells. A removed row equal to
/// an added row elsewhere is a moved row. With [`DiffOptions::ignore_order`], equal rows
/// pair wherever they are and nothing counts as changed.
pub fn diff_unkeyed(a: &Table, b: &Table, opts: &DiffOptions) -> Diff {
    let cm = map_columns(a, b, opts);
    let shared = cm.shared();
    let sa: Vec<usize> = shared.iter().map(|p| p.0).collect();
    let sb: Vec<usize> = shared.iter().map(|p| p.1).collect();
    let mut inter = Interner::with_capacity(a.rows.len() + b.rows.len());
    let mut enc = Encoder::new(opts.normalize);
    let (ids_a, _, _) = row_ids(a, None, &sa, &mut enc, &mut inter);
    let (ids_b, _, _) = row_ids(b, None, &sb, &mut enc, &mut inter);
    let n_ids = inter.len();
    drop(inter);
    let same = |ra: usize, rb: usize| ids_a[ra] == ids_b[rb];
    if opts.ignore_order {
        let (matched, removed, added) = pair_by_id(&ids_a, &ids_b, n_ids);
        return finish(a, b, cm, Vec::new(), matched, removed, added, Vec::new(), opts.normalize, &same);
    }
    let anchors: Vec<(usize, usize)> =
        seq::align(&ids_a, &ids_b, n_ids).into_iter().map(|(i, j)| (i as usize, j as usize)).collect();
    // Rows outside the alignment, and among them the moved ones: a removed row and an added
    // row with the same id, in order of occurrence.
    let mut free_a = vec![true; a.rows.len()];
    let mut free_b = vec![true; b.rows.len()];
    for &(i, j) in &anchors {
        free_a[i] = false;
        free_b[j] = false;
    }
    let mut head = vec![u32::MAX; n_ids];
    let mut next = vec![u32::MAX; a.rows.len()];
    for r in (0..a.rows.len()).rev().filter(|&r| free_a[r]) {
        let id = ids_a[r] as usize;
        next[r] = head[id];
        head[id] = r as u32;
    }
    let mut moved = Vec::new();
    for rb in 0..b.rows.len() {
        if !free_b[rb] {
            continue;
        }
        let id = ids_b[rb] as usize;
        let ra = head[id];
        if ra != u32::MAX {
            head[id] = next[ra as usize];
            free_a[ra as usize] = false;
            free_b[rb] = false;
            moved.push((ra as usize, rb));
        }
    }
    let mut matched = anchors.clone();
    matched.extend_from_slice(&moved);
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut pa, mut pb) = (0usize, 0usize);
    let ends = anchors.iter().copied().chain(core::iter::once((a.rows.len(), b.rows.len())));
    let mut del = Vec::new();
    let mut ins = Vec::new();
    for (i, j) in ends {
        del.clear();
        ins.clear();
        del.extend((pa..i).filter(|&r| free_a[r]));
        ins.extend((pb..j).filter(|&r| free_b[r]));
        pair_hunk(a, b, &del, &ins, &shared, opts.normalize, &mut matched, &mut removed, &mut added);
        pa = i + 1;
        pb = j + 1;
    }
    finish(a, b, cm, Vec::new(), matched, removed, added, moved, opts.normalize, &same)
}

/// Splits one run of removed rows `del` of `a` and added rows `ins` of `b` (each ascending)
/// into changed pairs (pushed to `matched`), removed and added rows.
#[allow(clippy::too_many_arguments)]
fn pair_hunk(
    a: &Table,
    b: &Table,
    del: &[usize],
    ins: &[usize],
    shared: &[(usize, usize)],
    norm: Normalize,
    matched: &mut Vec<(usize, usize)>,
    removed: &mut Vec<usize>,
    added: &mut Vec<usize>,
) {
    let s = shared.len();
    if del.is_empty() || ins.is_empty() || s == 0 {
        removed.extend_from_slice(del);
        added.extend_from_slice(ins);
        return;
    }
    let ok = |sim: usize| sim > 0 && 2 * sim >= s;
    let (n, m) = (del.len(), ins.len());
    if n * m <= 40_000 {
        let na: Vec<Vec<Cow<'_, str>>> = del.iter().map(|&r| norm_cells(a, r, shared, false, norm)).collect();
        let nb: Vec<Vec<Cow<'_, str>>> = ins.iter().map(|&r| norm_cells(b, r, shared, true, norm)).collect();
        let w = m + 1;
        let mut sim = vec![0u32; n * m];
        for x in 0..n {
            for y in 0..m {
                sim[x * m + y] = na[x].iter().zip(&nb[y]).filter(|(p, q)| p == q).count() as u32;
            }
        }
        let mut dp = vec![0u32; (n + 1) * w];
        for x in 1..=n {
            for y in 1..=m {
                let mut best = dp[(x - 1) * w + y].max(dp[x * w + y - 1]);
                let sm = sim[(x - 1) * m + y - 1];
                if ok(sm as usize) {
                    best = best.max(dp[(x - 1) * w + y - 1] + sm);
                }
                dp[x * w + y] = best;
            }
        }
        let mut used_a = vec![false; n];
        let mut used_b = vec![false; m];
        let (mut x, mut y) = (n, m);
        while x > 0 && y > 0 {
            let sm = sim[(x - 1) * m + y - 1];
            if ok(sm as usize) && dp[x * w + y] == dp[(x - 1) * w + y - 1] + sm {
                matched.push((del[x - 1], ins[y - 1]));
                used_a[x - 1] = true;
                used_b[y - 1] = true;
                x -= 1;
                y -= 1;
            } else if dp[x * w + y] == dp[(x - 1) * w + y] {
                x -= 1;
            } else {
                y -= 1;
            }
        }
        removed.extend(del.iter().zip(&used_a).filter(|p| !*p.1).map(|p| *p.0));
        added.extend(ins.iter().zip(&used_b).filter(|p| !*p.1).map(|p| *p.0));
        return;
    }
    // Large runs: pair by position, keeping only similar rows.
    let (mut bx, mut by) = (String::new(), String::new());
    let k = n.min(m);
    for o in 0..k {
        let (ra, rb) = (del[o], ins[o]);
        let sim = shared.iter().filter(|p| norm.eq(a.cell(ra, p.0), b.cell(rb, p.1), &mut bx, &mut by)).count();
        if ok(sim) {
            matched.push((ra, rb));
        } else {
            removed.push(ra);
            added.push(rb);
        }
    }
    removed.extend_from_slice(&del[k..]);
    added.extend_from_slice(&ins[k..]);
}

/// The normalized shared cells of row `r` (of `b` when `side_b`), borrowed when exact.
fn norm_cells<'t>(
    t: &'t Table,
    r: usize,
    shared: &[(usize, usize)],
    side_b: bool,
    norm: Normalize,
) -> Vec<Cow<'t, str>> {
    shared
        .iter()
        .map(|p| {
            let c = t.cell(r, if side_b { p.1 } else { p.0 });
            if norm.is_exact() { Cow::Borrowed(c) } else { Cow::Owned(norm.apply(c)) }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn finish(
    a: &Table,
    b: &Table,
    columns: ColumnMap,
    key_cols: Vec<usize>,
    mut matched: Vec<(usize, usize)>,
    mut removed: Vec<usize>,
    mut added: Vec<usize>,
    moved: Vec<(usize, usize)>,
    norm: Normalize,
    same: &dyn Fn(usize, usize) -> bool,
) -> Diff {
    matched.sort_unstable_by_key(|p| p.1);
    removed.sort_unstable();
    added.sort_unstable();
    let mut by_b: Vec<(usize, usize)> = columns.shared().into_iter().map(|(ca, cb)| (cb, ca)).collect();
    by_b.sort_unstable();
    let (mut bx, mut by) = (String::new(), String::new());
    let mut changed = Vec::new();
    let mut new_cells = Vec::new();
    for &(ra, rb) in &matched {
        if same(ra, rb) {
            for &nc in &columns.added {
                push_new(b, rb, nc, &mut new_cells);
            }
            continue;
        }
        let mut c_new = columns.added.iter().peekable();
        for &(cb, ca) in &by_b {
            while let Some(&&nc) = c_new.peek() {
                if nc > cb {
                    break;
                }
                push_new(b, rb, nc, &mut new_cells);
                c_new.next();
            }
            let (x, y) = (a.cell(ra, ca), b.cell(rb, cb));
            if !norm.eq(x, y, &mut bx, &mut by) {
                changed.push(CellChange {
                    key: key_cols.iter().map(|&c| String::from(a.cell(ra, c))).collect(),
                    row_a: ra,
                    row_b: rb,
                    col: ca,
                    col_b: cb,
                    old: String::from(x),
                    new: String::from(y),
                });
            }
        }
        for &nc in c_new {
            push_new(b, rb, nc, &mut new_cells);
        }
    }
    let wb = columns.header_b.len();
    let added_cells = added.iter().map(|&r| b.padded_row(r, wb)).collect();
    Diff {
        columns,
        key_cols,
        rows_a: a.rows.len(),
        rows_b: b.rows.len(),
        matched,
        added_rows: added,
        added_cells,
        removed_rows: removed,
        changed,
        new_cells,
        dup_keys_a: Vec::new(),
        dup_keys_b: Vec::new(),
        blank_keys_a: Vec::new(),
        blank_keys_b: Vec::new(),
        moved,
    }
}

fn push_new(b: &Table, rb: usize, cb: usize, out: &mut Vec<NewCell>) {
    let v = b.cell(rb, cb);
    if !v.is_empty() {
        out.push(NewCell { row_b: rb, col_b: cb, value: String::from(v) });
    }
}

/// Rebuilds `b` from `a` and `diff(a, b)`: matched rows take their cells from `a` through
/// the column map, then the changed and new cells; added rows come from `added_cells`.
///
/// The result equals `b` padded to its width when the diff compared exactly. With
/// [`DiffOptions::normalize`] it equals `b` up to that normalization (cells that differ only
/// in spacing, case and so on keep the old spelling).
pub fn apply(diff: &Diff, a: &Table) -> Result<Table, Error> {
    if a.rows.len() != diff.rows_a {
        return Err(Error::BadDiff("row count of a"));
    }
    let cm = &diff.columns;
    let wb = cm.header_b.len();
    if cm.b_to_a.len() != wb || cm.b_to_a.iter().flatten().any(|&c| c >= cm.header_a.len()) {
        return Err(Error::BadDiff("column map"));
    }
    if diff.added_cells.len() != diff.added_rows.len() {
        return Err(Error::BadDiff("added cells"));
    }
    let mut rows: Vec<Option<Vec<String>>> = vec![None; diff.rows_b];
    for &(ra, rb) in &diff.matched {
        if ra >= a.rows.len() || rb >= rows.len() || rows[rb].is_some() {
            return Err(Error::BadDiff("matched rows"));
        }
        rows[rb] =
            Some(cm.b_to_a.iter().map(|ca| ca.map_or_else(String::new, |ca| String::from(a.cell(ra, ca)))).collect());
    }
    for (&rb, cells) in diff.added_rows.iter().zip(&diff.added_cells) {
        if rb >= rows.len() || rows[rb].is_some() {
            return Err(Error::BadDiff("added rows"));
        }
        let mut cells = cells.clone();
        cells.resize(wb, String::new());
        rows[rb] = Some(cells);
    }
    for (rb, col, v) in diff
        .changed
        .iter()
        .map(|c| (c.row_b, c.col_b, &c.new))
        .chain(diff.new_cells.iter().map(|c| (c.row_b, c.col_b, &c.value)))
    {
        match rows.get_mut(rb).and_then(|r| r.as_mut()).and_then(|r| r.get_mut(col)) {
            Some(cell) => cell.clone_from(v),
            None => return Err(Error::BadDiff("changed cell")),
        }
    }
    let rows: Option<Vec<Vec<String>>> = rows.into_iter().collect();
    match rows {
        Some(rows) => Ok(Table::new(cm.header_b.clone(), rows)),
        None => Err(Error::BadDiff("a row of b is neither matched nor added")),
    }
}
