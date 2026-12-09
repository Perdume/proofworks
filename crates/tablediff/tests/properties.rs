//! Properties over random table pairs:
//! - apply(diff(a, b), a) == b, exactly when comparing exactly and up to the normalization
//!   otherwise, for keyed and unkeyed diffs, in order and ignoring order;
//! - every row of each table is accounted for once; reported changes are real; moved rows
//!   are the fewest that restore order; duplicate and blank key lists are right;
//! - merge keeps every row that is not a reported duplicate or skipped row; header
//!   alignment never loses a column.
mod common;

use common::{Rng, pair};
use tablediff::{
    AlignOptions, Columns, Dedupe, Diff, DiffOptions, MergeOptions, Normalize, Table, Why, align_headers, apply,
    diff_keyed, diff_unkeyed, header_key, is_blank, merge,
};

const CASES: usize = 6000;

fn same_up_to(x: &Table, y: &Table, n: Normalize) -> bool {
    x.header == y.header
        && x.rows.len() == y.rows.len()
        && x.rows
            .iter()
            .zip(&y.rows)
            .all(|(p, q)| p.len() == q.len() && p.iter().zip(q).all(|(u, v)| n.apply(u) == n.apply(v)))
}

/// Structural invariants of any diff of `a` and `b`.
fn check_structure(d: &Diff, a: &Table, b: &Table, n: Normalize, what: &str) {
    let mut seen_a = vec![0u8; a.rows.len()];
    let mut seen_b = vec![0u8; b.rows.len()];
    for &(ra, rb) in &d.matched {
        seen_a[ra] += 1;
        seen_b[rb] += 1;
    }
    for &r in &d.removed_rows {
        seen_a[r] += 1;
    }
    for &r in &d.added_rows {
        seen_b[r] += 1;
    }
    assert!(seen_a.iter().all(|&x| x == 1), "{what}: rows of a not covered once");
    assert!(seen_b.iter().all(|&x| x == 1), "{what}: rows of b not covered once");
    assert!(d.matched.windows(2).all(|w| w[0].1 < w[1].1), "{what}: matched not sorted by b");
    assert!(d.added_rows.windows(2).all(|w| w[0] < w[1]) && d.removed_rows.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(d.added_cells.len(), d.added_rows.len());
    let (mut bx, mut by) = (String::new(), String::new());
    for c in &d.changed {
        assert!(!n.eq(&c.old, &c.new, &mut bx, &mut by), "{what}: reported change is not a change");
        assert_eq!((a.cell(c.row_a, c.col), b.cell(c.row_b, c.col_b)), (c.old.as_str(), c.new.as_str()));
        assert!(d.matched.binary_search_by_key(&c.row_b, |p| p.1).is_ok_and(|i| d.matched[i].0 == c.row_a));
    }
    assert!(d.changed.windows(2).all(|w| (w[0].row_b, w[0].col_b) < (w[1].row_b, w[1].col_b)), "{what}: changes order");
    for m in &d.moved {
        assert!(d.matched.contains(m), "{what}: moved pair not matched");
    }
}

#[test]
fn keyed_apply_and_structure() {
    let mut rng = Rng(1);
    let (mut changes, mut dups, mut blanks, mut moved) = (0, 0, 0, 0);
    for case in 0..CASES {
        let p = pair(&mut rng, case % 10 == 0);
        for (norm, ignore_order) in [(Normalize::EXACT, false), (p.norm, false), (p.norm, true)] {
            let opts = DiffOptions { normalize: norm, ignore_order, ..DiffOptions::default() };
            let d = diff_keyed(&p.a, &p.b, &p.key, &opts).unwrap_or_else(|e| panic!("case {case}: {e}"));
            let what = format!("keyed case {case} {norm:?} order={ignore_order}");
            check_structure(&d, &p.a, &p.b, norm, &what);
            let back = apply(&d, &p.a).unwrap();
            if norm.is_exact() {
                assert_eq!(back, p.b, "{what}: apply");
            } else {
                assert!(same_up_to(&back, &p.b, norm), "{what}: apply up to normalization");
            }
            // Pairs agree on the key, or both keys are blank and the shared cells agree.
            let key_b: Vec<usize> = p.key.iter().map(|&k| d.columns.a_to_b[k].unwrap()).collect();
            let shared = d.columns.shared();
            for &(ra, rb) in &d.matched {
                let ba = p.key.iter().all(|&k| is_blank(p.a.cell(ra, k)));
                let bb = key_b.iter().all(|&k| is_blank(p.b.cell(rb, k)));
                assert_eq!(ba, bb, "{what}: blank paired with non-blank");
                let cols: Vec<(usize, usize)> =
                    if ba { shared.clone() } else { p.key.iter().copied().zip(key_b.iter().copied()).collect() };
                for (ca, cb) in cols {
                    assert_eq!(norm.apply(p.a.cell(ra, ca)), norm.apply(p.b.cell(rb, cb)), "{what}: pair disagrees");
                }
            }
            // No removed row could have paired with an added row.
            let key_of = |t: &Table, r: usize, k: &[usize], s: &[usize]| -> (bool, Vec<String>) {
                if k.iter().all(|&c| is_blank(t.cell(r, c))) {
                    (true, s.iter().map(|&c| norm.apply(t.cell(r, c))).collect())
                } else {
                    (false, k.iter().map(|&c| norm.apply(t.cell(r, c))).collect())
                }
            };
            let sa: Vec<usize> = shared.iter().map(|x| x.0).collect();
            let sb: Vec<usize> = shared.iter().map(|x| x.1).collect();
            let removed: std::collections::HashSet<_> =
                d.removed_rows.iter().map(|&r| key_of(&p.a, r, &p.key, &sa)).collect();
            for &r in &d.added_rows {
                assert!(!removed.contains(&key_of(&p.b, r, &key_b, &sb)), "{what}: added row had a removed partner");
            }
            // Duplicates and blanks.
            for dk in &d.dup_keys_a {
                assert!(dk.rows.len() > 1);
                let k0 = key_of(&p.a, dk.rows[0], &p.key, &sa);
                assert!(!k0.0 && dk.rows.iter().all(|&r| key_of(&p.a, r, &p.key, &sa) == k0));
            }
            let dup_rows: usize = d.dup_keys_a.iter().map(|k| k.rows.len()).sum();
            let mut counts = std::collections::HashMap::new();
            for r in 0..p.a.rows.len() {
                let k = key_of(&p.a, r, &p.key, &sa);
                if !k.0 {
                    *counts.entry(k).or_insert(0usize) += 1;
                }
            }
            assert_eq!(dup_rows, counts.values().filter(|&&c| c > 1).sum::<usize>(), "{what}: dup rows");
            assert_eq!(
                d.blank_keys_a.len(),
                (0..p.a.rows.len()).filter(|&r| p.key.iter().all(|&k| is_blank(p.a.cell(r, k)))).count()
            );
            // Moved: the rest is in order in both tables, and the count is minimal.
            if ignore_order {
                assert!(d.moved.is_empty());
            } else {
                let mut stay: Vec<(usize, usize)> =
                    d.matched.iter().copied().filter(|m| !d.moved.contains(m)).collect();
                stay.sort();
                assert!(stay.windows(2).all(|w| w[0].1 < w[1].1), "{what}: moved does not restore order");
                let mut by_a = d.matched.clone();
                by_a.sort();
                let mut best = vec![1usize; by_a.len()];
                for i in 0..by_a.len() {
                    for j in 0..i {
                        if by_a[j].1 < by_a[i].1 {
                            best[i] = best[i].max(best[j] + 1);
                        }
                    }
                }
                assert_eq!(
                    d.moved.len(),
                    by_a.len() - best.iter().max().copied().unwrap_or(0),
                    "{what}: moved not minimal"
                );
            }
            changes += d.changed.len();
            dups += d.dup_keys_a.len() + d.dup_keys_b.len();
            blanks += d.blank_keys_a.len() + d.blank_keys_b.len();
            moved += d.moved.len();
        }
    }
    println!(
        "properties: keyed {} cases x 3 option sets: apply = b, structure ok ({changes} changed cells, {dups} duplicate keys, {blanks} blank keys, {moved} moved rows)",
        CASES
    );
}

#[test]
fn unkeyed_apply_and_structure() {
    let mut rng = Rng(2);
    let (mut changes, mut moved, mut paired) = (0, 0, 0);
    for case in 0..CASES {
        let p = pair(&mut rng, case % 10 == 0);
        for (norm, ignore_order, columns) in [
            (Normalize::EXACT, false, Columns::ByHeader),
            (p.norm, false, Columns::ByHeader),
            (p.norm, true, Columns::ByHeader),
            (Normalize::EXACT, false, Columns::ByPosition),
        ] {
            let opts = DiffOptions { normalize: norm, ignore_order, columns, ..DiffOptions::default() };
            let d = diff_unkeyed(&p.a, &p.b, &opts);
            let what = format!("unkeyed case {case} {norm:?} order={ignore_order} {columns:?}");
            check_structure(&d, &p.a, &p.b, norm, &what);
            let back = apply(&d, &p.a).unwrap();
            if norm.is_exact() {
                assert_eq!(back, p.b, "{what}: apply");
            } else {
                assert!(same_up_to(&back, &p.b, norm), "{what}: apply up to normalization");
            }
            if ignore_order {
                assert!(d.changed.is_empty() && d.moved.is_empty());
            }
            // No removed row is equal to an added row (those would be matched or moved).
            let shared = d.columns.shared();
            let row_a = |r: usize| -> Vec<String> { shared.iter().map(|x| norm.apply(p.a.cell(r, x.0))).collect() };
            let row_b = |r: usize| -> Vec<String> { shared.iter().map(|x| norm.apply(p.b.cell(r, x.1))).collect() };
            let removed: std::collections::HashSet<Vec<String>> = d.removed_rows.iter().map(|&r| row_a(r)).collect();
            for &r in &d.added_rows {
                assert!(!removed.contains(&row_b(r)), "{what}: an added row equals a removed row");
            }
            changes += d.changed.len();
            moved += d.moved.len();
            paired += d.matched.len();
        }
        // Comparing a table with itself finds nothing.
        let d = diff_unkeyed(&p.a, &p.a, &DiffOptions::default());
        assert!(d.is_empty() && d.matched.len() == p.a.rows.len(), "case {case}: self diff");
    }
    println!(
        "properties: unkeyed {} cases x 4 option sets: apply = b, structure ok ({paired} matched rows, {changes} changed cells, {moved} moved rows)",
        CASES
    );
}

#[test]
fn merge_and_align() {
    let mut rng = Rng(3);
    let mut total_dups = 0;
    let mut total_skipped = 0;
    let mut fuzzy = 0;
    for case in 0..2000 {
        let k = 1 + rng.below(5);
        let tables: Vec<Table> = (0..k)
            .map(|_| {
                let p = pair(&mut rng, false);
                let mut t = p.b;
                // Some copies of rows across files, some total and blank rows.
                if rng.chance(0.3) && !t.rows.is_empty() {
                    let r = t.rows[rng.below(t.rows.len())].clone();
                    t.rows.push(r);
                }
                if rng.chance(0.2) {
                    let w = t.width();
                    let mut r = vec![String::new(); w];
                    r[0] = "합 계".into();
                    t.rows.push(r);
                    t.rows.push(vec![" ".into(); w]);
                }
                t
            })
            .collect();
        let heads: Vec<Vec<String>> = tables.iter().map(|t| t.header.clone()).collect();
        let al = align_headers(&heads, &AlignOptions::default());
        let widths: Vec<usize> = tables.iter().map(Table::width).collect();
        assert!(al.is_lossless(&widths), "case {case}: alignment lost a column");
        for f in &al.fuzzy {
            assert_eq!(f.why, Why::Normalized);
            assert_eq!(header_key(&f.a), header_key(&f.b), "case {case}");
            assert_eq!(heads[f.table][f.col], f.b);
        }
        fuzzy += al.fuzzy.len();
        for dedupe in [Dedupe::None, Dedupe::Exact, Dedupe::Normalized] {
            let opts = MergeOptions {
                source_col: Some("출처".into()),
                source_labels: vec![],
                dedupe,
                normalize: Normalize::ALL,
                skip_blank_rows: case % 2 == 0,
                skip_total_rows: case % 3 == 0,
            };
            let m = merge(&tables, &al, &opts).unwrap();
            let input: usize = tables.iter().map(|t| t.rows.len()).sum();
            assert_eq!(m.table.rows.len(), input - m.duplicates.len() - m.skipped.len(), "case {case}: row count");
            assert_eq!(m.origin.len(), m.table.rows.len());
            for (o, row) in m.origin.iter().zip(&m.table.rows) {
                assert_eq!(row[0], (o.0 + 1).to_string());
                for (u, cell) in row[1..].iter().enumerate() {
                    let want = al.column_of(o.0, u).map_or("", |c| tables[o.0].cell(o.1, c));
                    assert_eq!(cell, want, "case {case}: merged cell");
                }
            }
            let out_row = |t: usize, r: usize, n: Normalize| -> Vec<String> {
                (0..al.union.len()).map(|u| n.apply(al.column_of(t, u).map_or("", |c| tables[t].cell(r, c)))).collect()
            };
            let n = if dedupe == Dedupe::Normalized { Normalize::ALL } else { Normalize::EXACT };
            for dup in &m.duplicates {
                assert!((dup.first_table, dup.first_row) < (dup.table, dup.row));
                assert_eq!(
                    out_row(dup.table, dup.row, n),
                    out_row(dup.first_table, dup.first_row, n),
                    "case {case}: dup"
                );
            }
            if dedupe != Dedupe::None {
                let kept: std::collections::HashSet<Vec<String>> =
                    m.origin.iter().map(|o| out_row(o.0, o.1, n)).collect();
                assert_eq!(kept.len(), m.table.rows.len(), "case {case}: duplicates left in the output");
            } else {
                assert!(m.duplicates.is_empty());
            }
            total_dups += m.duplicates.len();
            total_skipped += m.skipped.len();
        }
    }
    println!(
        "properties: merge 2000 cases x 3 dedupe modes: rows = input - duplicates - skipped ({total_dups} duplicates, {total_skipped} skipped), alignment lossless ({fuzzy} normalized matches)"
    );
}
