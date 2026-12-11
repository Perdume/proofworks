//! Records to rows: each value below a record becomes a cell named by its
//! path (`a.b`, `a.b[0].c`); arrays inside a record are numbered, joined in
//! one cell, or exploded into rows.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::findings::{Check, Sink};
use crate::node::Node;
use crate::table::{Cell, CellKind, Column, ColumnKind, Table};

/// What to do with an array inside a record.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Arrays {
    /// A column per element: `tags[0]`, `tags[1]`, `photos[0].url`.
    #[default]
    Index,
    /// One cell holding every element, separated by the string
    /// (`a;b;c`); for an array of objects, one cell per key, elements in
    /// order (an element without the key adds an empty part). An array
    /// whose parts would be mostly empty (more than [`MAX_EXPLODE`] parts
    /// and more than twice its values) is numbered as with
    /// [`Arrays::Index`] instead, and [`Check::JoinCapped`] is reported.
    Join(String),
    /// A row per element; the other cells of the record are repeated.
    /// Several arrays multiply (every combination), up to
    /// [`MAX_EXPLODE`] rows per record.
    Explode,
}

/// At most this many rows come from one record with [`Arrays::Explode`];
/// past it the array that would exceed it is numbered as with
/// [`Arrays::Index`] and [`Check::ExplodeCapped`] is reported. Also the
/// number of parts (columns times elements) past which a mostly empty
/// array is not joined ([`Arrays::Join`]).
pub const MAX_EXPLODE: usize = 10_000;

/// Cells of one row by column name, in output order.
type Row = Vec<(String, Cell)>;

struct Builder<'s> {
    arrays: Arrays,
    /// The name of a record that is a bare value (not an object).
    bare: String,
    sink: &'s mut Sink,
    record: usize,
    capped: bool,
    join_capped: bool,
    collided: BTreeSet<String>,
}

/// Flattens `records` into a table. `bare` names the column of a record
/// that is a bare value (the list's own key, else `value`).
pub(crate) fn flatten(records: &[&Node], arrays: &Arrays, bare: &str, sink: &mut Sink) -> Table {
    let mut b = Builder {
        arrays: arrays.clone(),
        bare: bare.to_string(),
        sink,
        record: 0,
        capped: false,
        join_capped: false,
        collided: BTreeSet::new(),
    };
    let mut rows: Vec<Row> = Vec::with_capacity(records.len());
    let mut prefix = String::new();
    for (i, r) in records.iter().enumerate() {
        b.record = i;
        if b.arrays == Arrays::Explode {
            let many = b.many(r, &mut prefix);
            for row in many {
                rows.push(b.dedupe(row));
            }
        } else {
            let mut row = Row::new();
            b.one(r, &mut prefix, &mut row);
            rows.push(b.dedupe(row));
        }
    }
    // Columns in the order they first appear in the rows.
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    let mut columns: Vec<Column> = Vec::new();
    let mut sparse: Vec<Vec<(usize, Cell)>> = Vec::with_capacity(rows.len());
    for r in rows {
        let mut out = Vec::with_capacity(r.len());
        for (name, cell) in r {
            let c = match at.get(&name) {
                Some(&c) => c,
                None => {
                    at.insert(name.clone(), columns.len());
                    columns.push(Column { name, kind: ColumnKind::Text, why: None });
                    columns.len() - 1
                }
            };
            out.push((c, cell));
        }
        sparse.push(out);
    }
    let width = columns.len();
    let mut t = Table { columns, rows: Vec::with_capacity(sparse.len()) };
    for r in sparse {
        let mut dense = alloc::vec![None; width];
        for (c, cell) in r {
            dense[c] = Some(cell);
        }
        t.rows.push(dense);
    }
    t.infer_kinds();
    t
}

/// How many rows `n` explodes into (stops counting past [`MAX_EXPLODE`]).
fn count(n: &Node) -> usize {
    match n {
        Node::Obj(_) => {
            let mut p = 1usize;
            for (_, v) in n.entries() {
                p = p.saturating_mul(count(v));
                if p > MAX_EXPLODE {
                    return MAX_EXPLODE + 1;
                }
            }
            p
        }
        Node::Arr(items) if !items.is_empty() => {
            let mut s = 0usize;
            for v in items {
                s += count(v);
                if s > MAX_EXPLODE {
                    return MAX_EXPLODE + 1;
                }
            }
            s
        }
        _ => 1,
    }
}

fn cell(n: &Node) -> Option<Cell> {
    Some(match n {
        Node::Null => Cell { text: String::new(), kind: CellKind::Null },
        Node::Bool(v) => Cell { text: String::from(if *v { "true" } else { "false" }), kind: CellKind::Bool },
        Node::Num(s) => Cell { text: s.clone(), kind: CellKind::Num },
        Node::Str(s) => Cell { text: s.clone(), kind: CellKind::Str },
        _ => return None,
    })
}

fn push_key(prefix: &mut String, k: &str) -> usize {
    let len = prefix.len();
    if !prefix.is_empty() {
        prefix.push('.');
    }
    prefix.push_str(k);
    len
}

fn push_index(prefix: &mut String, i: usize) -> usize {
    let len = prefix.len();
    prefix.push_str(&format!("[{i}]"));
    len
}

/// A column repeated in `r` keeps its last value in its first place.
fn last_value_first_place(r: Row) -> Row {
    if r.len() < 2 {
        return r;
    }
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    let mut out: Row = Vec::with_capacity(r.len());
    for (c, cell) in r {
        match at.get(&c) {
            Some(&i) => out[i].1 = cell,
            None => {
                at.insert(c.clone(), out.len());
                out.push((c, cell));
            }
        }
    }
    out
}

impl Builder<'_> {
    fn column(&self, prefix: &str) -> String {
        if prefix.is_empty() { self.bare.clone() } else { prefix.to_string() }
    }

    /// One row: last value of a repeated column, in its first place.
    fn dedupe(&mut self, row: Row) -> Row {
        if row.len() < 2 {
            return row;
        }
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut out: Row = Vec::with_capacity(row.len());
        for (c, cell) in row {
            match seen.get(&c) {
                Some(&i) => {
                    out[i].1 = cell;
                    if !self.collided.contains(&c) {
                        let r = self.record + 1;
                        self.sink.add(
                            Check::SameColumn,
                            0,
                            format!("열 이름이 겹쳐 뒤의 값을 썼어요({r}번째 기록, \"{c}\"): 키에 점이 있어요"),
                        );
                        self.collided.insert(c);
                    }
                }
                None => {
                    seen.insert(c.clone(), out.len());
                    out.push((c, cell));
                }
            }
        }
        out
    }

    /// Index and join modes: one row.
    fn one(&mut self, n: &Node, prefix: &mut String, row: &mut Row) {
        match n {
            Node::Obj(_) => {
                for (k, v) in n.entries() {
                    let len = push_key(prefix, k);
                    self.one(v, prefix, row);
                    prefix.truncate(len);
                }
            }
            Node::Arr(items) => match self.arrays.clone() {
                Arrays::Join(sep) => self.join(items, prefix, row, &sep),
                _ => {
                    for (i, v) in items.iter().enumerate() {
                        let len = push_index(prefix, i);
                        self.one(v, prefix, row);
                        prefix.truncate(len);
                    }
                }
            },
            _ => {
                if let Some(c) = cell(n) {
                    let col = self.column(prefix);
                    row.push((col, c));
                }
            }
        }
    }

    fn join(&mut self, items: &[Node], prefix: &mut String, row: &mut Row, sep: &str) {
        if items.is_empty() {
            return;
        }
        // Each element's cells; a column repeated inside one element keeps
        // its last value in its first place.
        let mut parts: Vec<Row> = Vec::with_capacity(items.len());
        for v in items {
            let mut r = Row::new();
            self.one(v, prefix, &mut r);
            parts.push(last_value_first_place(r));
        }
        if parts.len() == 1 {
            // One element keeps its cells as they are (a number stays one).
            row.extend(parts.pop().unwrap_or_default());
            return;
        }
        // Columns in the order they first appear in the elements.
        let mut at: BTreeMap<&str, usize> = BTreeMap::new();
        let mut order: Vec<&str> = Vec::new();
        let mut values = 0usize;
        for p in &parts {
            values += p.len();
            for (c, _) in p {
                if !at.contains_key(c.as_str()) {
                    at.insert(c, order.len());
                    order.push(c);
                }
            }
        }
        let slots = order.len().saturating_mul(parts.len());
        if slots > MAX_EXPLODE && slots > values.saturating_mul(2) {
            let (n, width) = (parts.len(), order.len());
            self.join_capped(items, prefix, row, n, width);
            return;
        }
        // texts[j] holds the parts of column j so far; seps[j] counts its
        // separators, so element i's value goes after the i-th one.
        let mut texts: Vec<String> = alloc::vec![String::new(); order.len()];
        let mut seps: Vec<usize> = alloc::vec![0; order.len()];
        for (i, p) in parts.iter().enumerate() {
            for (c, cell) in p {
                let j = at[c.as_str()];
                while seps[j] < i {
                    texts[j].push_str(sep);
                    seps[j] += 1;
                }
                texts[j].push_str(&cell.text);
            }
        }
        let last = parts.len() - 1;
        for (j, (c, mut text)) in order.iter().zip(texts).enumerate() {
            for _ in seps[j]..last {
                text.push_str(sep);
            }
            row.push((c.to_string(), Cell { text, kind: CellKind::Str }));
        }
    }

    /// The array numbered as in index mode, when joining it would make
    /// mostly empty parts.
    fn join_capped(&mut self, items: &[Node], prefix: &mut String, row: &mut Row, n: usize, width: usize) {
        if !self.join_capped {
            self.join_capped = true;
            let r = self.record + 1;
            let at = if prefix.is_empty() { self.bare.clone() } else { prefix.clone() };
            self.sink.add(
                Check::JoinCapped,
                0,
                format!(
                    "합치면 빈 자리가 너무 많아 번호를 붙인 열로 두었어요({r}번째 기록, 배열 {at}: 원소 {n}개, 열 {width}개)"
                ),
            );
        }
        let saved = core::mem::replace(&mut self.arrays, Arrays::Index);
        for (i, v) in items.iter().enumerate() {
            let len = push_index(prefix, i);
            self.one(v, prefix, row);
            prefix.truncate(len);
        }
        self.arrays = saved;
    }

    /// Explode mode: every combination of the elements of the arrays.
    fn many(&mut self, n: &Node, prefix: &mut String) -> Vec<Row> {
        match n {
            Node::Obj(_) => {
                let mut acc: Vec<Row> = alloc::vec![Row::new()];
                for (k, v) in n.entries() {
                    let len = push_key(prefix, k);
                    let mut child = if acc.len().saturating_mul(count(v)) > MAX_EXPLODE {
                        alloc::vec![self.capped_row(v, prefix)]
                    } else {
                        self.many(v, prefix)
                    };
                    prefix.truncate(len);
                    if child.len() == 1 {
                        let one = child.pop().unwrap_or_default();
                        for r in acc.iter_mut() {
                            r.extend(one.iter().cloned());
                        }
                    } else {
                        let mut next = Vec::with_capacity(acc.len() * child.len());
                        for a in &acc {
                            for c in &child {
                                let mut r = a.clone();
                                r.extend(c.iter().cloned());
                                next.push(r);
                            }
                        }
                        acc = next;
                    }
                }
                acc
            }
            Node::Arr(items) => {
                if items.is_empty() {
                    return alloc::vec![Row::new()];
                }
                if count(n) > MAX_EXPLODE {
                    return alloc::vec![self.capped_row(n, prefix)];
                }
                let mut out = Vec::new();
                for v in items {
                    out.extend(self.many(v, prefix));
                }
                out
            }
            _ => {
                let mut r = Row::new();
                if let Some(c) = cell(n) {
                    let col = self.column(prefix);
                    r.push((col, c));
                }
                alloc::vec![r]
            }
        }
    }

    /// `n` numbered as in index mode, when exploding it would pass the cap.
    fn capped_row(&mut self, n: &Node, prefix: &mut String) -> Row {
        if !self.capped {
            self.capped = true;
            let r = self.record + 1;
            let at = if prefix.is_empty() { self.bare.clone() } else { prefix.clone() };
            self.sink.add(
                Check::ExplodeCapped,
                0,
                format!("펼치면 행이 {MAX_EXPLODE}개를 넘어 번호를 붙인 열로 두었어요({r}번째 기록, 배열 {at})"),
            );
        }
        let saved = core::mem::replace(&mut self.arrays, Arrays::Index);
        let mut row = Row::new();
        self.one(n, prefix, &mut row);
        self.arrays = saved;
        row
    }
}
