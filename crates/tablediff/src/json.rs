//! JSON renderings of the results, for the command line tool and WASM callers. Field names
//! follow the Rust field names; numbers are row and column numbers from 0.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::align::{Alignment, JoinSuggestion, Match, Why};
use crate::diff::Diff;
use crate::keys::KeyCandidate;
use crate::merge::{Merged, SkipReason};

/// Appends `s` as a JSON string.
pub fn push_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn strs(out: &mut String, v: &[String]) {
    out.push('[');
    for (i, s) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(out, s);
    }
    out.push(']');
}

fn nums(out: &mut String, v: impl IntoIterator<Item = usize>) {
    out.push('[');
    for (i, n) in v.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{n}");
    }
    out.push(']');
}

fn opt_nums(out: &mut String, v: &[Option<usize>]) {
    out.push('[');
    for (i, n) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match n {
            Some(n) => {
                let _ = write!(out, "{n}");
            }
            None => out.push_str("null"),
        }
    }
    out.push(']');
}

fn pairs(out: &mut String, v: &[(usize, usize)]) {
    out.push('[');
    for (i, (x, y)) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{x},{y}]");
    }
    out.push(']');
}

fn list<T>(out: &mut String, v: &[T], mut f: impl FnMut(&mut String, &T)) {
    out.push('[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        f(out, x);
    }
    out.push(']');
}

fn why(w: Why) -> &'static str {
    match w {
        Why::Exact => "exact",
        Why::Normalized => "normalized",
        Why::Synonym => "synonym",
        Why::Manual => "manual",
    }
}

fn fuzzy(out: &mut String, m: &Match) {
    let _ = write!(out, "{{\"table\":{},\"col\":{},\"union\":{},\"a\":", m.table, m.col, m.union);
    push_str(out, &m.a);
    out.push_str(",\"b\":");
    push_str(out, &m.b);
    let _ = write!(out, ",\"why\":\"{}\",\"alternatives\":", why(m.why));
    nums(out, m.alternatives.iter().copied());
    out.push('}');
}

/// A [`Diff`] as one JSON object: `summary`, `columns`, and the row and cell lists. The
/// `matched` list (one pair per unchanged row too) is included only with `with_matched`.
pub fn diff(d: &Diff, with_matched: bool) -> String {
    let mut o = String::new();
    let s = d.summary();
    let _ = write!(
        o,
        "{{\"summary\":{{\"rows_a\":{},\"rows_b\":{},\"added_rows\":{},\"removed_rows\":{},\"changed_rows\":{},\"changed_cells\":{},\"moved_rows\":{},\"added_cols\":{},\"removed_cols\":{},\"dup_keys_a\":{},\"dup_keys_b\":{},\"blank_keys_a\":{},\"blank_keys_b\":{}}}",
        s.rows_a,
        s.rows_b,
        s.added_rows,
        s.removed_rows,
        s.changed_rows,
        s.changed_cells,
        s.moved_rows,
        s.added_cols,
        s.removed_cols,
        s.dup_keys_a,
        s.dup_keys_b,
        s.blank_keys_a,
        s.blank_keys_b
    );
    let c = &d.columns;
    o.push_str(",\"columns\":{\"header_a\":");
    strs(&mut o, &c.header_a);
    o.push_str(",\"header_b\":");
    strs(&mut o, &c.header_b);
    o.push_str(",\"b_to_a\":");
    opt_nums(&mut o, &c.b_to_a);
    o.push_str(",\"added\":");
    nums(&mut o, c.added.iter().copied());
    o.push_str(",\"removed\":");
    nums(&mut o, c.removed.iter().copied());
    o.push_str(",\"fuzzy\":");
    list(&mut o, &c.fuzzy, fuzzy);
    o.push_str("},\"key_cols\":");
    nums(&mut o, d.key_cols.iter().copied());
    if with_matched {
        o.push_str(",\"matched\":");
        pairs(&mut o, &d.matched);
    }
    o.push_str(",\"added_rows\":");
    nums(&mut o, d.added_rows.iter().copied());
    o.push_str(",\"added_cells\":");
    list(&mut o, &d.added_cells, |o, r| strs(o, r));
    o.push_str(",\"removed_rows\":");
    nums(&mut o, d.removed_rows.iter().copied());
    o.push_str(",\"changed\":");
    list(&mut o, &d.changed, |o, ch| {
        o.push_str("{\"key\":");
        strs(o, &ch.key);
        let _ = write!(
            o,
            ",\"row_a\":{},\"row_b\":{},\"col\":{},\"col_b\":{},\"old\":",
            ch.row_a, ch.row_b, ch.col, ch.col_b
        );
        push_str(o, &ch.old);
        o.push_str(",\"new\":");
        push_str(o, &ch.new);
        o.push('}');
    });
    o.push_str(",\"new_cells\":");
    list(&mut o, &d.new_cells, |o, n| {
        let _ = write!(o, "{{\"row_b\":{},\"col_b\":{},\"value\":", n.row_b, n.col_b);
        push_str(o, &n.value);
        o.push('}');
    });
    for (name, v) in [("dup_keys_a", &d.dup_keys_a), ("dup_keys_b", &d.dup_keys_b)] {
        let _ = write!(o, ",\"{name}\":");
        list(&mut o, v, |o, k| {
            o.push_str("{\"key\":");
            strs(o, &k.key);
            o.push_str(",\"rows\":");
            nums(o, k.rows.iter().copied());
            o.push('}');
        });
    }
    o.push_str(",\"blank_keys_a\":");
    nums(&mut o, d.blank_keys_a.iter().copied());
    o.push_str(",\"blank_keys_b\":");
    nums(&mut o, d.blank_keys_b.iter().copied());
    o.push_str(",\"moved\":");
    pairs(&mut o, &d.moved);
    o.push('}');
    o
}

/// Key candidates as a JSON array.
pub fn keys(v: &[KeyCandidate]) -> String {
    let mut o = String::new();
    list(&mut o, v, |o, k| {
        o.push_str("{\"cols\":");
        nums(o, k.cols.iter().copied());
        o.push_str(",\"names\":");
        strs(o, &k.names);
        let _ = write!(
            o,
            ",\"unique_ratio\":{:.6},\"blank_ratio\":{:.6},\"perfect\":{},\"row_number\":{},\"name_hint\":{}",
            k.unique_ratio,
            k.blank_ratio,
            k.is_perfect(),
            k.row_number,
            k.name_hint
        );
        if let Some(x) = k.overlap {
            let _ = write!(o, ",\"overlap\":{x:.6}");
        }
        o.push('}');
    });
    o
}

/// An [`Alignment`] (and join suggestions) as one JSON object.
pub fn alignment(a: &Alignment, suggestions: &[JoinSuggestion]) -> String {
    let mut o = String::from("{\"union\":");
    strs(&mut o, &a.union);
    o.push_str(",\"map\":");
    list(&mut o, &a.map, |o, m| opt_nums(o, m));
    o.push_str(",\"fuzzy\":");
    list(&mut o, &a.fuzzy, fuzzy);
    o.push_str(",\"suggest_joins\":");
    list(&mut o, suggestions, |o, s| {
        let _ = write!(o, "{{\"keep\":{},\"other\":{},\"why\":\"{}\"}}", s.keep, s.other, why(s.why));
    });
    o.push('}');
    o
}

/// The bookkeeping of a [`Merged`] (not its table) as one JSON object.
pub fn merged(m: &Merged) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"rows\":{},\"cols\":{},\"duplicates\":{},\"skipped\":{},\"header\":",
        m.table.rows.len(),
        m.table.header.len(),
        m.duplicates.len(),
        m.skipped.len()
    );
    strs(&mut o, &m.table.header);
    o.push_str(",\"duplicate_rows\":");
    list(&mut o, &m.duplicates, |o, d| {
        let _ = write!(
            o,
            "{{\"table\":{},\"row\":{},\"first_table\":{},\"first_row\":{}}}",
            d.table, d.row, d.first_table, d.first_row
        );
    });
    o.push_str(",\"skipped_rows\":");
    list(&mut o, &m.skipped, |o, s| {
        let r = match s.reason {
            SkipReason::Blank => "blank",
            SkipReason::Total => "total",
        };
        let _ = write!(o, "{{\"table\":{},\"row\":{},\"reason\":\"{r}\"}}", s.table, s.row);
    });
    o.push('}');
    o
}

/// Rows as a JSON array of arrays of strings.
pub fn rows(v: &[Vec<String>]) -> String {
    let mut o = String::new();
    list(&mut o, v, |o, r| strs(o, r));
    o
}
