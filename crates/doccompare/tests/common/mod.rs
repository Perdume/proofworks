//! Shared helpers: the fixtures, canonical change lists, and Hangul .hwp files written with
//! hwp5read's own test writer (built from the format description).
#![allow(dead_code)]

use std::path::PathBuf;

use doccompare::{Comparison, Input, Options, compare};

#[path = "../../../hwp5read/tests/common/mod.rs"]
pub mod hwpw;

pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

pub fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn cmp(a: &str, b: &str, o: &Options) -> Comparison {
    let (x, y) = (read(a), read(b));
    compare(&Input::file(a, &x), &Input::file(b, &y), o).unwrap_or_else(|e| panic!("{a} vs {b}: {e}"))
}

/// One line per change: kind, class, old → new (white space runs as one space).
pub fn canon(c: &Comparison) -> Vec<String> {
    let ws = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    c.changes.iter().map(|x| format!("{}\t{}\t{}\t{}", x.kind.name(), x.class.name(), ws(&x.old), ws(&x.new))).collect()
}

/// Where each change is, spaces removed (auto-numbered headings add one: `제7조 (지체상금)`).
pub fn wheres(c: &Comparison) -> Vec<String> {
    c.changes.iter().map(|x| x.where_ko.replace(' ', "")).collect()
}

/// A Hangul 5.0 file with the paragraphs of a text fixture; lines with tabs become one table.
pub fn hwp_from_text(src: &str) -> Vec<u8> {
    use hwpw::*;
    let mut w = W::default();
    let lines: Vec<&str> = src.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut i = 0;
    let mut first = true;
    while i < lines.len() {
        let last_line = |k: usize| k + 1 >= lines.len();
        if lines[i].contains('\t') {
            let mut rows: Vec<Vec<&str>> = Vec::new();
            while i < lines.len() && lines[i].contains('\t') {
                rows.push(lines[i].split('\t').collect());
                i += 1;
            }
            let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
            let cells: Vec<C> = rows
                .iter()
                .enumerate()
                .flat_map(|(r, row)| {
                    row.iter().enumerate().map(move |(k, t)| c(r as u16, k as u16, &[*t])).collect::<Vec<_>>()
                })
                .collect();
            para(&mut w, 0, &[T::C(11, b"tbl ")], P { last: i >= lines.len(), ..P::default() });
            table(&mut w, 1, rows.len() as u16, cols as u16, &cells, None);
            continue;
        }
        if first {
            para(&mut w, 0, &[T::C(2, b"secd"), T::S(lines[i])], P { last: last_line(i), ..P::default() });
            secd(&mut w, 1, 1);
            first = false;
        } else {
            para(&mut w, 0, &[T::S(lines[i])], P { last: last_line(i), ..P::default() });
        }
        i += 1;
    }
    cfb(&streams(&Info::default(), &[w.b], 0, true), 9)
}
