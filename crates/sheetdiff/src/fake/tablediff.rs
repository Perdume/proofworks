//! Stand-in for the `tablediff` engine (brief R2-02) until it is merged.
//!
//! The shape follows what the tablediff thread announced before merging:
//! [`Table::from_grid`], [`diff_keyed`] / [`diff_unkeyed`] returning one
//! [`Diff`] (row numbers count from 0 in `table.rows`, header excluded),
//! [`CellChange`] with both row numbers and both column numbers,
//! [`ColumnMap`] for headers in a different order, and
//! [`suggest_diff_keys`] looking at both versions.
//!
//! The algorithms are plain: keys match in order of appearance (duplicates
//! pair up first with first), rows without a key are aligned by a
//! patience/Myers diff of row contents and rows in the same place are compared
//! cell by cell.
use std::collections::HashMap;

/// A table of strings with its header row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Column names.
    pub header: Vec<String>,
    /// Data rows (any length; missing cells are empty).
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Split a grid at its header row; rows above the header are dropped.
    pub fn from_grid(mut grid: Vec<Vec<String>>, header_row: usize) -> Table {
        if header_row >= grid.len() {
            return Table { header: Vec::new(), rows: Vec::new() };
        }
        let rows = grid.split_off(header_row + 1);
        let header = grid.pop().unwrap_or_default();
        Table { header, rows }
    }

    /// Cell text (empty past the end of a short row).
    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map_or("", |s| s.as_str())
    }

    /// Width: the header or the longest row.
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0).max(self.header.len())
    }
}

/// How cells are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffOptions {
    /// Ignore leading and trailing spaces and treat runs of spaces as one.
    pub trim: bool,
    /// Ignore upper/lower case.
    pub ignore_case: bool,
    /// `1,000` equals `1000`.
    pub number_commas: bool,
    /// Without a key: match identical rows wherever they are.
    pub ignore_row_order: bool,
}

/// Key suggestion options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyOptions {
    /// Normalisation used to decide uniqueness.
    pub diff: DiffOptions,
    /// Also try pairs of columns when no single column is unique.
    pub pairs: bool,
}

/// A key column (or columns) candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyCandidate {
    /// Column numbers (of the first table).
    pub cols: Vec<usize>,
    /// Distinct non-blank keys / rows.
    pub unique_ratio: f64,
    /// Blank keys / rows.
    pub blank_ratio: f64,
}

/// A changed cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellChange {
    /// The row's key values (empty without a key).
    pub key: Vec<String>,
    /// Row in the first table.
    pub row_a: usize,
    /// Row in the second table.
    pub row_b: usize,
    /// Column in the first table.
    pub col: usize,
    /// Column in the second table.
    pub col_b: usize,
    /// Value before.
    pub old: String,
    /// Value after.
    pub new: String,
}

/// A key that appears more than once in one table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupKey {
    /// Key values.
    pub key: Vec<String>,
    /// Rows having it.
    pub rows: Vec<usize>,
}

/// A header matched after normalisation rather than exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// Column of the first table.
    pub a: usize,
    /// Column of the second table.
    pub b: usize,
    /// Why they were matched.
    pub why: &'static str,
}

/// How the two headers line up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnMap {
    /// First table's header.
    pub header_a: Vec<String>,
    /// Second table's header.
    pub header_b: Vec<String>,
    /// For each column of the second table, its column in the first.
    pub b_to_a: Vec<Option<usize>>,
    /// For each column of the first table, its column in the second.
    pub a_to_b: Vec<Option<usize>>,
    /// Columns of the second table not in the first.
    pub added: Vec<usize>,
    /// Columns of the first table not in the second.
    pub removed: Vec<usize>,
    /// Columns matched after normalising the names.
    pub fuzzy: Vec<Match>,
}

/// The difference between two tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// Rows of the second table with no partner.
    pub added_rows: Vec<usize>,
    /// Rows of the first table with no partner.
    pub removed_rows: Vec<usize>,
    /// Changed cells of matched rows, ordered by (row_b, col_b).
    pub changed: Vec<CellChange>,
    /// Matched rows whose order changed.
    pub moved: Vec<(usize, usize)>,
    /// All matched (row_a, row_b) pairs, in second-table order.
    pub matched: Vec<(usize, usize)>,
    /// Keys appearing more than once in the first table.
    pub dup_keys_a: Vec<DupKey>,
    /// Keys appearing more than once in the second table.
    pub dup_keys_b: Vec<DupKey>,
    /// Rows of the first table with a blank key.
    pub blank_keys_a: Vec<usize>,
    /// Rows of the second table with a blank key.
    pub blank_keys_b: Vec<usize>,
    /// Header alignment.
    pub columns: ColumnMap,
}

/// Why a keyed comparison cannot run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No key column was given.
    NoKey,
    /// A key column is past the first table's width.
    KeyOutOfRange(usize),
    /// A key column of the first table has no partner in the second.
    KeyMissing(usize),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoKey => write!(f, "no key column"),
            Error::KeyOutOfRange(c) => write!(f, "key column {c} out of range"),
            Error::KeyMissing(c) => write!(f, "key column {c} is not in the second table"),
        }
    }
}

// ------------------------------------------------------------ normalising

fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{00A0}' || c == '\u{3000}'
}

/// The value as compared under `o`.
pub fn normalize(s: &str, o: &DiffOptions) -> String {
    let mut v: String = if o.trim {
        let mut out = String::with_capacity(s.len());
        let mut space = false;
        for c in s.chars() {
            if is_space(c) {
                space = true;
            } else {
                if space && !out.is_empty() {
                    out.push(' ');
                }
                space = false;
                out.push(c);
            }
        }
        out
    } else {
        s.to_string()
    };
    if o.number_commas && is_grouped_number(&v) {
        v.retain(|c| c != ',');
    }
    if o.ignore_case {
        v = v.to_lowercase();
    }
    v
}

/// `1,234`, `-12,345.67`: digits grouped by three with commas.
fn is_grouped_number(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    if !frac.bytes().all(|b| b.is_ascii_digit()) || (body.contains('.') && frac.is_empty()) {
        return false;
    }
    let groups: Vec<&str> = int.split(',').collect();
    groups.len() > 1
        && (1..=3).contains(&groups[0].len())
        && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        && groups[1..].iter().all(|g| g.len() == 3)
}

/// A header name for matching: no spaces, half-width, lower case, without a
/// trailing unit in brackets (`단가(원)` → `단가`).
pub fn header_key(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        };
        if !is_space(c) {
            out.extend(c.to_lowercase());
        }
    }
    if out.ends_with(')') {
        if let Some(i) = out.rfind('(') {
            if i > 0 {
                out.truncate(i);
            }
        }
    }
    out
}

/// Line up two headers: exact names first, then normalised names.
pub fn align_columns(header_a: &[String], header_b: &[String]) -> ColumnMap {
    let mut b_to_a = vec![None; header_b.len()];
    let mut a_to_b = vec![None; header_a.len()];
    let mut fuzzy = Vec::new();
    for (j, hb) in header_b.iter().enumerate() {
        if hb.trim().is_empty() {
            continue;
        }
        if let Some(i) = (0..header_a.len()).find(|&i| a_to_b[i].is_none() && header_a[i] == *hb) {
            a_to_b[i] = Some(j);
            b_to_a[j] = Some(i);
        }
    }
    for (j, hb) in header_b.iter().enumerate() {
        if b_to_a[j].is_some() || hb.trim().is_empty() {
            continue;
        }
        let kb = header_key(hb);
        if let Some(i) = (0..header_a.len()).find(|&i| a_to_b[i].is_none() && header_key(&header_a[i]) == kb) {
            a_to_b[i] = Some(j);
            b_to_a[j] = Some(i);
            fuzzy.push(Match { a: i, b: j, why: "normalized" });
        }
    }
    // unnamed columns pair up by position when both sides have one there
    for j in 0..header_b.len() {
        if b_to_a[j].is_none()
            && header_b[j].trim().is_empty()
            && j < header_a.len()
            && a_to_b[j].is_none()
            && header_a[j].trim().is_empty()
        {
            a_to_b[j] = Some(j);
            b_to_a[j] = Some(j);
        }
    }
    let added = (0..header_b.len()).filter(|&j| b_to_a[j].is_none()).collect();
    let removed = (0..header_a.len()).filter(|&i| a_to_b[i].is_none()).collect();
    ColumnMap { header_a: header_a.to_vec(), header_b: header_b.to_vec(), b_to_a, a_to_b, added, removed, fuzzy }
}

fn compare_rows(a: &Table, b: &Table, ra: usize, rb: usize, cols: &ColumnMap, key: &[String], o: &DiffOptions, out: &mut Vec<CellChange>) {
    let width = cols.a_to_b.len().max(a.rows[ra].len());
    for c in 0..width {
        let cb = match cols.a_to_b.get(c) {
            Some(Some(cb)) => *cb,
            Some(None) => continue,
            // a cell past the header: compare with the same position
            None => c,
        };
        let va = a.cell(ra, c);
        let vb = b.cell(rb, cb);
        if va != vb && normalize(va, o) != normalize(vb, o) {
            out.push(CellChange { key: key.to_vec(), row_a: ra, row_b: rb, col: c, col_b: cb, old: va.to_string(), new: vb.to_string() });
        }
    }
    // cells of b past its header and past what a has
    let wb = b.rows[rb].len();
    for cb in cols.b_to_a.len().max(width)..wb {
        let vb = b.cell(rb, cb);
        if !vb.is_empty() && !normalize(vb, o).is_empty() {
            out.push(CellChange { key: key.to_vec(), row_a: ra, row_b: rb, col: cb, col_b: cb, old: String::new(), new: vb.to_string() });
        }
    }
}

/// Positions in `seq` (values) that are not on one longest increasing
/// subsequence: the rows that moved.
fn not_on_lis(seq: &[usize]) -> Vec<bool> {
    let n = seq.len();
    let mut tails: Vec<usize> = Vec::new(); // index into seq
    let mut prev = vec![usize::MAX; n];
    for i in 0..n {
        let pos = tails.partition_point(|&t| seq[t] < seq[i]);
        if pos > 0 {
            prev[i] = tails[pos - 1];
        }
        if pos == tails.len() {
            tails.push(i);
        } else {
            tails[pos] = i;
        }
    }
    let mut off = vec![true; n];
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        off[k] = false;
        k = prev[k];
    }
    off
}

/// Compare two tables matching rows by the values of `key_cols` (columns of
/// the first table).
pub fn diff_keyed(a: &Table, b: &Table, key_cols: &[usize], o: &DiffOptions) -> Result<Diff, Error> {
    if key_cols.is_empty() {
        return Err(Error::NoKey);
    }
    let cols = align_columns(&a.header, &b.header);
    let mut key_b = Vec::new();
    for &k in key_cols {
        if k >= a.width() {
            return Err(Error::KeyOutOfRange(k));
        }
        key_b.push(cols.a_to_b.get(k).copied().flatten().ok_or(Error::KeyMissing(k))?);
    }
    let kn = |t: &Table, r: usize, ks: &[usize]| -> Vec<String> { ks.iter().map(|&c| normalize(t.cell(r, c), o)).collect() };
    let blank = |k: &[String]| k.iter().all(|s| s.trim().is_empty());
    let mut d = Diff { columns: cols, ..Diff::default() };
    let mut index: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    let mut order_a: Vec<Vec<String>> = Vec::new();
    for r in 0..a.rows.len() {
        let k = kn(a, r, key_cols);
        if blank(&k) {
            d.blank_keys_a.push(r);
            continue;
        }
        let e = index.entry(k.clone()).or_default();
        if e.is_empty() {
            order_a.push(k);
        }
        e.push(r);
    }
    for k in &order_a {
        let rows = &index[k];
        if rows.len() > 1 {
            let raw = key_cols.iter().map(|&c| a.cell(rows[0], c).to_string()).collect();
            d.dup_keys_a.push(DupKey { key: raw, rows: rows.clone() });
        }
    }
    let mut seen_b: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    let mut order_b: Vec<Vec<String>> = Vec::new();
    let mut taken: HashMap<Vec<String>, usize> = HashMap::new();
    for r in 0..b.rows.len() {
        let k = kn(b, r, &key_b);
        if blank(&k) {
            d.blank_keys_b.push(r);
            d.added_rows.push(r);
            continue;
        }
        let e = seen_b.entry(k.clone()).or_default();
        if e.is_empty() {
            order_b.push(k.clone());
        }
        e.push(r);
        let t = taken.entry(k.clone()).or_insert(0);
        match index.get(&k).and_then(|v| v.get(*t)) {
            Some(&ra) => {
                *t += 1;
                d.matched.push((ra, r));
            }
            None => d.added_rows.push(r),
        }
    }
    for k in &order_b {
        let rows = &seen_b[k];
        if rows.len() > 1 {
            let raw = key_b.iter().map(|&c| b.cell(rows[0], c).to_string()).collect();
            d.dup_keys_b.push(DupKey { key: raw, rows: rows.clone() });
        }
    }
    let mut used = vec![false; a.rows.len()];
    for &(ra, _) in &d.matched {
        used[ra] = true;
    }
    d.removed_rows = (0..a.rows.len()).filter(|&r| !used[r]).collect();
    let seq: Vec<usize> = d.matched.iter().map(|p| p.0).collect();
    let off = not_on_lis(&seq);
    d.moved = d.matched.iter().zip(off).filter(|(_, o)| *o).map(|(p, _)| *p).collect();
    let mut changed = Vec::new();
    for &(ra, rb) in &d.matched {
        let key: Vec<String> = key_b.iter().map(|&c| b.cell(rb, c).to_string()).collect();
        compare_rows(a, b, ra, rb, &d.columns, &key, o, &mut changed);
    }
    changed.sort_by_key(|c| (c.row_b, c.col_b));
    d.changed = changed;
    Ok(d)
}

/// Compare two tables without a key: align rows by content, then compare rows
/// that end up in the same place.
pub fn diff_unkeyed(a: &Table, b: &Table, o: &DiffOptions) -> Diff {
    let cols = align_columns(&a.header, &b.header);
    // row signatures over the shared columns, in the first table's order
    let shared: Vec<(usize, usize)> = cols.a_to_b.iter().enumerate().filter_map(|(i, j)| j.map(|j| (i, j))).collect();
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut sig = |t: &Table, r: usize, pick: &dyn Fn(&(usize, usize)) -> usize| -> u32 {
        let mut s = String::new();
        for p in &shared {
            s.push_str(&normalize(t.cell(r, pick(p)), o));
            s.push('\u{1f}');
        }
        let n = ids.len() as u32;
        *ids.entry(s).or_insert(n)
    };
    let sa: Vec<u32> = (0..a.rows.len()).map(|r| sig(a, r, &|p| p.0)).collect();
    let sb: Vec<u32> = (0..b.rows.len()).map(|r| sig(b, r, &|p| p.1)).collect();
    let mut d = Diff { columns: cols, ..Diff::default() };
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    if o.ignore_row_order {
        let mut pool: HashMap<u32, Vec<usize>> = HashMap::new();
        for (r, &s) in sa.iter().enumerate().rev() {
            pool.entry(s).or_default().push(r);
        }
        let mut used = vec![false; a.rows.len()];
        for (rb, s) in sb.iter().enumerate() {
            match pool.get_mut(s).and_then(Vec::pop) {
                Some(ra) => {
                    used[ra] = true;
                    pairs.push((ra, rb));
                }
                None => d.added_rows.push(rb),
            }
        }
        d.removed_rows = (0..a.rows.len()).filter(|&r| !used[r]).collect();
        let seq: Vec<usize> = pairs.iter().map(|p| p.0).collect();
        let off = not_on_lis(&seq);
        d.moved = pairs.iter().zip(off).filter(|(_, o)| *o).map(|(p, _)| *p).collect();
        d.matched = pairs;
        return d;
    }
    let script = align(&sa, &sb);
    // walk the alignment; a run of deletions and insertions is compared row by
    // row in place, what is left over is removed or added
    let mut dels: Vec<usize> = Vec::new();
    let mut ins: Vec<usize> = Vec::new();
    let mut changed = Vec::new();
    let flush = |dels: &mut Vec<usize>, ins: &mut Vec<usize>, d: &mut Diff, changed: &mut Vec<CellChange>| {
        let n = dels.len().min(ins.len());
        for k in 0..n {
            d.matched.push((dels[k], ins[k]));
            compare_rows(a, b, dels[k], ins[k], &d.columns, &[], o, changed);
        }
        d.removed_rows.extend_from_slice(&dels[n..]);
        d.added_rows.extend_from_slice(&ins[n..]);
        dels.clear();
        ins.clear();
    };
    for op in script {
        match op {
            Op::Same(ra, rb) => {
                flush(&mut dels, &mut ins, &mut d, &mut changed);
                d.matched.push((ra, rb));
                // equal signatures can still differ in raw text or in columns
                // only one side has; compare anyway
                compare_rows(a, b, ra, rb, &d.columns, &[], o, &mut changed);
            }
            Op::Del(ra) => dels.push(ra),
            Op::Ins(rb) => ins.push(rb),
        }
    }
    flush(&mut dels, &mut ins, &mut d, &mut changed);
    d.removed_rows.sort_unstable();
    d.added_rows.sort_unstable();
    changed.sort_by_key(|c| (c.row_b, c.col_b));
    d.changed = changed;
    d
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Same(usize, usize),
    Del(usize),
    Ins(usize),
}

/// Edit script between two id sequences: common prefix and suffix, then
/// patience anchors (ids unique on both sides, longest increasing run),
/// Myers on small gaps, and a plain replace for gaps too different to align.
fn align(a: &[u32], b: &[u32]) -> Vec<Op> {
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    gap(a, b, 0, a.len(), 0, b.len(), &mut out, 0);
    out
}

#[allow(clippy::too_many_arguments)]
fn gap(a: &[u32], b: &[u32], mut a0: usize, mut a1: usize, mut b0: usize, mut b1: usize, out: &mut Vec<Op>, depth: u32) {
    while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
        out.push(Op::Same(a0, b0));
        a0 += 1;
        b0 += 1;
    }
    let mut tail = Vec::new();
    while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
        a1 -= 1;
        b1 -= 1;
        tail.push(Op::Same(a1, b1));
    }
    if a0 == a1 || b0 == b1 {
        out.extend((a0..a1).map(Op::Del));
        out.extend((b0..b1).map(Op::Ins));
    } else if (a1 - a0) + (b1 - b0) <= 1000 || depth > 8 {
        myers_capped(a, b, a0, a1, b0, b1, out);
    } else {
        // anchors: ids occurring exactly once in each range
        let mut count: HashMap<u32, (u32, u32, usize, usize)> = HashMap::new();
        for i in a0..a1 {
            let e = count.entry(a[i]).or_insert((0, 0, 0, 0));
            e.0 += 1;
            e.2 = i;
        }
        for j in b0..b1 {
            if let Some(e) = count.get_mut(&b[j]) {
                e.1 += 1;
                e.3 = j;
            }
        }
        let mut anchors: Vec<(usize, usize)> = count.values().filter(|e| e.0 == 1 && e.1 == 1).map(|e| (e.2, e.3)).collect();
        anchors.sort_unstable();
        let seq: Vec<usize> = anchors.iter().map(|p| p.1).collect();
        let off = not_on_lis(&seq);
        let keep: Vec<(usize, usize)> = anchors.iter().zip(off).filter(|(_, o)| !*o).map(|(p, _)| *p).collect();
        if keep.is_empty() {
            myers_capped(a, b, a0, a1, b0, b1, out);
        } else {
            let (mut pa, mut pb) = (a0, b0);
            for (ia, ib) in keep {
                gap(a, b, pa, ia, pb, ib, out, depth + 1);
                out.push(Op::Same(ia, ib));
                pa = ia + 1;
                pb = ib + 1;
            }
            gap(a, b, pa, a1, pb, b1, out, depth + 1);
        }
    }
    out.extend(tail.into_iter().rev());
}

/// Myers' O((N+M)D) diff, for small ranges. The trace keeps, for each step
/// d, only the diagonals -d-1..=d+1 (O(D²) memory).
fn myers(a: &[u32], b: &[u32], a0: usize, a1: usize, b0: usize, b1: usize, out: &mut Vec<Op>) {
    let n = (a1 - a0) as isize;
    let m = (b1 - b0) as isize;
    let max = (n + m) as usize;
    let off = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for dd in 0..=max as isize {
        trace.push(v[(off - dd - 1) as usize..=(off + dd + 1) as usize].to_vec());
        let mut k = -dd;
        while k <= dd {
            let mut x = if k == -dd || (k != dd && v[(off + k - 1) as usize] < v[(off + k + 1) as usize]) {
                v[(off + k + 1) as usize]
            } else {
                v[(off + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[a0 + x as usize] == b[b0 + y as usize] {
                x += 1;
                y += 1;
            }
            v[(off + k) as usize] = x;
            if x >= n && y >= m {
                found = Some(dd);
                break 'outer;
            }
            k += 2;
        }
    }
    let dmax = found.unwrap_or(max as isize);
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for dd in (1..=dmax).rev() {
        let t = &trace[dd as usize];
        let at = |k: isize| t[(k + dd + 1) as usize];
        let k = x - y;
        let prev_k = if k == -dd || (k != dd && at(k - 1) < at(k + 1)) { k + 1 } else { k - 1 };
        let px = at(prev_k);
        let py = px - prev_k;
        while x > px && y > py {
            x -= 1;
            y -= 1;
            ops.push(Op::Same(a0 + x as usize, b0 + y as usize));
        }
        if x == px {
            y -= 1;
            ops.push(Op::Ins(b0 + y as usize));
        } else {
            x -= 1;
            ops.push(Op::Del(a0 + x as usize));
        }
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        ops.push(Op::Same(a0 + x as usize, b0 + y as usize));
    }
    // group deletions before insertions inside each changed run
    ops.reverse();
    let mut i = 0;
    while i < ops.len() {
        if matches!(ops[i], Op::Same(..)) {
            out.push(ops[i]);
            i += 1;
            continue;
        }
        let j = (i..ops.len()).find(|&j| matches!(ops[j], Op::Same(..))).unwrap_or(ops.len());
        out.extend(ops[i..j].iter().filter(|o| matches!(o, Op::Del(_))));
        out.extend(ops[i..j].iter().filter(|o| matches!(o, Op::Ins(_))));
        i = j;
    }
}

/// A range without anchors: Myers when it is small enough, else replace.
fn myers_capped(a: &[u32], b: &[u32], a0: usize, a1: usize, b0: usize, b1: usize, out: &mut Vec<Op>) {
    if (a1 - a0) + (b1 - b0) <= 1000 {
        myers(a, b, a0, a1, b0, b1, out);
    } else {
        out.extend((a0..a1).map(Op::Del));
        out.extend((b0..b1).map(Op::Ins));
    }
}

/// Key candidates of one table: single columns, most unique first.
pub fn suggest_keys(t: &Table, o: &KeyOptions) -> Vec<KeyCandidate> {
    suggest_diff_keys(t, t, o)
}

/// Key candidates good for both versions (column numbers of `a`): a column
/// counts by its worse side.
pub fn suggest_diff_keys(a: &Table, b: &Table, o: &KeyOptions) -> Vec<KeyCandidate> {
    let cols = align_columns(&a.header, &b.header);
    let stats = |t: &Table, ks: &[usize]| -> (f64, f64) {
        let n = t.rows.len();
        if n == 0 {
            return (0.0, 1.0);
        }
        let mut seen: HashMap<Vec<String>, ()> = HashMap::new();
        let mut blank = 0usize;
        let mut dup = 0usize;
        for r in 0..n {
            let k: Vec<String> = ks.iter().map(|&c| normalize(t.cell(r, c), &o.diff)).collect();
            if k.iter().all(|s| s.trim().is_empty()) {
                blank += 1;
            } else if seen.insert(k, ()).is_some() {
                dup += 1;
            }
        }
        ((n - blank - dup) as f64 / n as f64, blank as f64 / n as f64)
    };
    let mut out = Vec::new();
    for c in 0..a.header.len() {
        let Some(cb) = cols.a_to_b[c] else { continue };
        let (ua, ba) = stats(a, &[c]);
        let (ub, bb) = stats(b, &[cb]);
        out.push(KeyCandidate { cols: vec![c], unique_ratio: ua.min(ub), blank_ratio: ba.max(bb) });
    }
    if o.pairs && !out.iter().any(|k| k.unique_ratio >= 1.0) {
        let singles: Vec<usize> = out.iter().take(8).map(|k| k.cols[0]).collect();
        for (i, &c1) in singles.iter().enumerate() {
            for &c2 in &singles[i + 1..] {
                let (Some(b1), Some(b2)) = (cols.a_to_b[c1], cols.a_to_b[c2]) else { continue };
                let (ua, ba) = stats(a, &[c1, c2]);
                let (ub, bb) = stats(b, &[b1, b2]);
                out.push(KeyCandidate { cols: vec![c1, c2], unique_ratio: ua.min(ub), blank_ratio: ba.max(bb) });
            }
        }
    }
    out.sort_by(|x, y| {
        y.unique_ratio
            .partial_cmp(&x.unique_ratio)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(x.blank_ratio.partial_cmp(&y.blank_ratio).unwrap_or(std::cmp::Ordering::Equal))
            .then(x.cols.len().cmp(&y.cols.len()))
            .then(x.cols.cmp(&y.cols))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rows: &[&[&str]]) -> Table {
        let grid = rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
        Table::from_grid(grid, 0)
    }

    /// Rebuild `b` from `a` and the diff (the R2-02 property, for the fake).
    fn apply(a: &Table, b: &Table, d: &Diff) -> Vec<Vec<String>> {
        let mut out: Vec<Option<Vec<String>>> = vec![None; b.rows.len()];
        for &(ra, rb) in &d.matched {
            let mut row = vec![String::new(); b.width()];
            for (cb, v) in row.iter_mut().enumerate() {
                if let Some(Some(ca)) = d.columns.b_to_a.get(cb) {
                    *v = a.cell(ra, *ca).to_string();
                } else {
                    *v = b.cell(rb, cb).to_string(); // new column: taken from b
                }
            }
            out[rb] = Some(row);
        }
        for c in &d.changed {
            out[c.row_b].as_mut().unwrap()[c.col_b] = c.new.clone();
        }
        for &rb in &d.added_rows {
            out[rb] = Some((0..b.width()).map(|c| b.cell(rb, c).to_string()).collect());
        }
        out.into_iter().map(|r| r.expect("every row of b accounted for")).collect()
    }

    fn dense(t: &Table) -> Vec<Vec<String>> {
        (0..t.rows.len()).map(|r| (0..t.width()).map(|c| t.cell(r, c).to_string()).collect()).collect()
    }

    #[test]
    fn keyed() {
        let a = t(&[&["id", "name", "qty"], &["1", "a", "3"], &["2", "b", "4"], &["3", "c", "5"], &["3", "c2", "6"]]);
        let b = t(&[&["qty", "id", "name"], &["3", "1", "a"], &["40", "2", "b"], &["7", "4", "d"], &["5", "3", "c"]]);
        let d = diff_keyed(&a, &b, &[0], &DiffOptions::default()).unwrap();
        assert_eq!(d.added_rows, vec![2]);
        assert_eq!(d.removed_rows, vec![3]);
        assert_eq!(d.changed.len(), 1);
        assert_eq!((d.changed[0].row_a, d.changed[0].row_b, d.changed[0].col, d.changed[0].col_b), (1, 1, 2, 0));
        assert_eq!(d.dup_keys_a.len(), 1);
        assert_eq!(apply(&a, &b, &d), dense(&b));
    }

    #[test]
    fn unkeyed_and_options() {
        let a = t(&[&["x", "y"], &["1", "a"], &["2", "b"], &["3", "c"], &["4", "d"]]);
        let b = t(&[&["x", "y"], &["1", "a"], &["2", "B"], &["4", "d"], &["5", "e"]]);
        let d = diff_unkeyed(&a, &b, &DiffOptions::default());
        assert_eq!(apply(&a, &b, &d), dense(&b));
        assert_eq!(d.removed_rows, vec![2]);
        assert_eq!(d.added_rows, vec![3]);
        assert_eq!(d.changed.len(), 1);
        let d = diff_unkeyed(&a, &b, &DiffOptions { ignore_case: true, ..DiffOptions::default() });
        assert_eq!(d.changed.len(), 0);
        assert_eq!(normalize(" 1,000 ", &DiffOptions { trim: true, number_commas: true, ..Default::default() }), "1000");
        assert_eq!(normalize("1,00", &DiffOptions { number_commas: true, ..Default::default() }), "1,00");
        assert_eq!(header_key("단가 (원)"), "단가");
        assert_eq!(header_key("ＩＤ"), "id");
    }

    #[test]
    fn random_property() {
        // deterministic xorshift; tables with duplicates, blanks and moves
        let mut s = 0x9E3779B97F4A7C15u64;
        let mut rnd = |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        };
        for _ in 0..300 {
            let rows_a = rnd(30) as usize;
            let mk = |rnd: &mut dyn FnMut(u64) -> u64, n: usize| -> Vec<Vec<String>> {
                (0..n).map(|_| (0..3).map(|_| format!("{}", rnd(6))).collect()).collect()
            };
            let mut ga = vec![vec!["k".to_string(), "v".to_string(), "w".to_string()]];
            ga.extend(mk(&mut rnd, rows_a));
            let mut gb = ga.clone();
            for _ in 0..rnd(6) {
                let n = gb.len();
                match rnd(3) {
                    0 if n > 1 => {
                        gb.remove(1 + rnd(n as u64 - 1) as usize);
                    }
                    1 => {
                        let at = 1 + rnd(n as u64) as usize;
                        gb.insert(at.min(n), mk(&mut rnd, 1).remove(0));
                    }
                    _ if n > 1 => {
                        let r = 1 + rnd(n as u64 - 1) as usize;
                        gb[r][rnd(3) as usize] = format!("{}", rnd(9));
                    }
                    _ => {}
                }
            }
            let (a, b) = (Table::from_grid(ga, 0), Table::from_grid(gb, 0));
            for ord in [false, true] {
                let d = diff_unkeyed(&a, &b, &DiffOptions { ignore_row_order: ord, ..Default::default() });
                assert_eq!(apply(&a, &b, &d), dense(&b));
            }
            let d = diff_keyed(&a, &b, &[0], &DiffOptions::default()).unwrap();
            assert_eq!(apply(&a, &b, &d), dense(&b));
        }
    }

    #[test]
    fn big_unkeyed_is_linear_enough() {
        let mk = |n: usize, f: &dyn Fn(usize) -> String| -> Table {
            let mut g = vec![vec!["a".to_string(), "b".to_string()]];
            g.extend((0..n).map(|i| vec![i.to_string(), f(i)]));
            Table::from_grid(g, 0)
        };
        let a = mk(50_000, &|i| format!("x{i}"));
        let b = mk(50_000, &|i| if i % 1000 == 0 { format!("y{i}") } else { format!("x{i}") });
        let d = diff_unkeyed(&a, &b, &DiffOptions::default());
        assert_eq!(d.changed.len(), 50);
        assert!(d.added_rows.is_empty() && d.removed_rows.is_empty());
    }
}
