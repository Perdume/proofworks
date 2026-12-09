//! JSON for the page and the command line: what was read, the plan, the result.

use crate::json::{self, Obj};
use crate::{Book, Merged, Output, Plan, csv, left_out_rows};
use tablediff::{SkipReason, Why};

/// Rows of each sheet shown for choosing the header row.
pub const SHEET_PREVIEW_ROWS: usize = 12;
/// Columns and characters shown per preview row and cell.
const PREVIEW_COLS: usize = 40;
const PREVIEW_CHARS: usize = 80;

fn clip(s: &str) -> String {
    match s.char_indices().nth(PREVIEW_CHARS) {
        Some((at, _)) => format!("{}…", &s[..at]),
        None => String::from(s),
    }
}

fn row_json(r: &[String]) -> String {
    json::array(r.iter().take(PREVIEW_COLS).map(|c| json::string(&clip(c))))
}

fn strings(v: &[String]) -> String {
    json::array(v.iter().map(|s| json::string(s)))
}

fn why_code(w: Why) -> &'static str {
    match w {
        Why::Exact => "exact",
        Why::Normalized => "normalized",
        Why::Synonym => "synonym",
        Why::Manual => "manual",
    }
}

/// Every file read: kind, encoding, sheets with their size, guessed header row and first rows.
pub fn books_json(books: &[Book]) -> String {
    json::array(books.iter().map(|b| {
        let sheets = json::array(b.sheets.iter().map(|s| {
            let width = s.grid.iter().map(Vec::len).max().unwrap_or(0);
            let shown = SHEET_PREVIEW_ROWS.max(s.header_row + 3).min(s.grid.len());
            Obj::new()
                .str("name", &s.name)
                .bool("hidden", s.hidden)
                .num("rows", s.grid.len())
                .num("cols", width)
                .num("header_row", s.header_row)
                .bool("header_sure", s.header_sure)
                .raw("preview", &json::array(s.grid[..shown].iter().map(|r| row_json(r))))
                .end()
        }));
        let problem = b
            .problem
            .as_ref()
            .map_or_else(|| String::from("null"), |p| Obj::new().str("code", p.code).str("message", &p.message).end());
        Obj::new()
            .str("name", &b.name)
            .str("kind", b.kind.code())
            .num("size", b.size)
            .opt_str("encoding", b.encoding)
            .opt_str("delimiter", b.delimiter.map(csv::delimiter_name))
            .num("decode_errors", b.decode_errors)
            .raw("problem", &problem)
            .raw("sheets", &sheets)
            .end()
    }))
}

/// Visible sheet names of the workbooks and how many workbooks have each, most first.
pub fn sheet_names_json(books: &[Book]) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for b in books.iter().filter(|b| b.kind == crate::Kind::Xlsx) {
        let mut seen: Vec<&str> = Vec::new();
        for s in b.sheets.iter().filter(|s| !s.hidden) {
            let n = s.name.trim();
            if seen.contains(&n) {
                continue;
            }
            seen.push(n);
            match counts.iter_mut().find(|(k, _)| k == n) {
                Some(c) => c.1 += 1,
                None => counts.push((String::from(n), 1)),
            }
        }
    }
    counts.sort_by_key(|c| std::cmp::Reverse(c.1));
    json::array(counts.iter().map(|(n, k)| Obj::new().str("name", n).num("files", *k).end()))
}

/// The plan: tables taken, their headers, the column line-up and the suggested joins.
pub fn plan_json(books: &[Book], p: &Plan) -> String {
    let picks = json::array(p.picks.iter().zip(&p.tables).map(|(k, t)| {
        Obj::new()
            .num("book", k.book)
            .num("sheet", k.sheet)
            .str("label", &k.label)
            .num("header_row", k.header_row)
            .bool("header_sure", books[k.book].sheets[k.sheet].header_sure)
            .raw("header", &strings(&t.header))
            .num("rows", t.rows.len())
            .num("blank_columns", k.blank_columns.len())
            .end()
    }));
    let al = &p.alignment;
    let union = json::array(al.union.iter().enumerate().map(|(u, name)| {
        let tables: Vec<usize> = (0..al.map.len()).filter(|&t| al.map[t][u].is_some()).collect();
        let fuzzy = json::array(al.fuzzy.iter().filter(|f| f.union == u).map(|f| {
            Obj::new()
                .num("table", f.table)
                .str("name", &f.b)
                .str("why", why_code(f.why))
                .raw("alternatives", &json::array(f.alternatives.iter().map(|a| a.to_string())))
                .end()
        }));
        let filled: usize = tables
            .iter()
            .map(|&t| {
                let c = al.map[t][u].expect("listed tables have the column");
                p.tables[t].rows.iter().filter(|r| r.get(c).is_some_and(|v| !v.trim().is_empty())).count()
            })
            .sum();
        Obj::new()
            .num("index", u)
            .str("name", name)
            .raw("tables", &json::array(tables.iter().map(|t| t.to_string())))
            .num("filled", filled)
            .raw("fuzzy", &fuzzy)
            .bool("identifier", crate::id_header(name))
            .end()
    }));
    let suggestions = json::array(
        p.suggestions
            .iter()
            .map(|s| Obj::new().num("keep", s.keep).num("other", s.other).str("why", why_code(s.why)).end()),
    );
    let empty = json::array(p.empty_sheets.iter().map(|&(b, s)| {
        Obj::new()
            .num("book", b)
            .num("sheet", s)
            .str("label", &format!("{} / {}", books[b].name, books[b].sheets[s].name))
            .end()
    }));
    Obj::new()
        .opt_str("same_name", p.same_name.as_deref())
        .raw("sheet_names", &sheet_names_json(books))
        .raw("picks", &picks)
        .raw("union", &union)
        .raw("suggestions", &suggestions)
        .raw("empty_sheets", &empty)
        .num("input_rows", p.tables.iter().map(|t| t.rows.len()).sum())
        .end()
}

/// The result: counts, the first rows, the rows left out and the output file.
pub fn merge_json(m: &Merged, o: &Output, preview_rows: usize) -> String {
    let r = &m.result;
    let t = &r.table;
    let blank = r.skipped.iter().filter(|s| s.reason == SkipReason::Blank).count();
    let total = r.skipped.iter().filter(|s| s.reason == SkipReason::Total).count();
    let left = left_out_rows(m);
    let per_table = json::array(m.plan.picks.iter().enumerate().map(|(i, p)| {
        let rows_in = m.plan.tables[i].rows.len();
        let rows_out = r.origin.iter().filter(|o| o.0 == i).count();
        Obj::new().str("label", &p.label).num("rows_in", rows_in).num("rows_out", rows_out).end()
    }));
    let replaced = json::array(o.replaced.iter().take(300).map(|x| {
        Obj::new().num("row", x.row).num("col", x.col).str("text", &x.text).str("replacement", &x.replacement).end()
    }));
    let xlsx = o.xlsx_report.as_ref().map_or_else(
        || String::from("null"),
        |x| {
            Obj::new()
                .num("truncated_cells", x.truncated_cells.len())
                .num("dropped_cells", x.dropped_cells.iter().map(|d| d.1).sum())
                .num("split_sheets", x.split_sheets.len())
                .end()
        },
    );
    Obj::new()
        .str("filename", &o.filename)
        .str("mime", o.mime)
        .num("size", o.bytes.len())
        .num("tables", m.plan.picks.len())
        .num("input_rows", m.input_rows)
        .num("rows", t.rows.len())
        .num("duplicates", r.duplicates.len())
        .num("blank_rows", blank)
        .num("total_rows", total)
        .raw("columns", &strings(&t.header))
        .raw("text_columns", &json::array(o.text_columns.iter().map(|c| c.to_string())))
        .num("numbers", o.numbers)
        .raw("per_table", &per_table)
        .raw("preview", &json::array(t.rows.iter().take(preview_rows).map(|r| row_json(r))))
        .num("left_out_count", left.len())
        .raw("left_out", &json::array(left.iter().take(300).map(|r| row_json(r))))
        .num("replaced_count", o.replaced.len())
        .raw("replaced", &replaced)
        .raw("xlsx", &xlsx)
        .end()
}
