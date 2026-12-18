//! The JSON the web page gets and `apidata --json` prints (CLI.md: `input`, `ok`, `findings`
//! first, then this tool's own fields).

use crate::json::{Obj, array, string};
use crate::{ColumnInfo, Converted, Finding, Output, Page, cell_out};
use treeflat::{ColumnKind, TextWhy};

/// One finding: rule, severity, message, then the file index (or null), line and count.
pub fn finding_json(f: &Finding) -> String {
    Obj::new()
        .str("rule", &f.rule())
        .str("severity", f.severity.as_str())
        .str("message", &f.message)
        .opt_num("file", f.file)
        .num("line", f.line as usize)
        .num("count", f.count as usize)
        .end()
}

fn column_json(c: &ColumnInfo) -> String {
    Obj::new()
        .str("name", &c.name)
        .str("kind", if c.kind == ColumnKind::Number { "number" } else { "text" })
        .opt_str("why", c.why.map(TextWhy::id))
        .opt_str("about", if c.forced { Some("글자로 두라고 고름") } else { c.why.map(TextWhy::about) })
        .bool("forced", c.forced)
        .num("filled", c.filled)
        .end()
}

/// What one file holds. `whole`: with its name and `ok` (a member of `files`); without
/// them for a `check --json` line, whose `input` and `ok` say the same.
pub fn page_fields(p: &Page, whole: bool) -> Obj {
    let h = &p.header;
    let header = Obj::new()
        .opt_str("resultCode", h.result_code.as_deref())
        .opt_str("resultMsg", h.result_msg.as_deref())
        .opt_str("totalCount", h.total_count.as_deref())
        .opt_str("pageNo", h.page_no.as_deref())
        .opt_str("numOfRows", h.num_of_rows.as_deref())
        .end();
    let api_error = match &p.api_error {
        Some(e) => Obj::new().str("code", &e.code).str("message", &e.message).str("explain", e.explain).end(),
        None => String::from("null"),
    };
    let candidates = array(p.candidates.iter().map(|(path, n)| Obj::new().str("path", path).num("length", *n).end()));
    let o = if whole { Obj::new().str("name", &p.name).bool("ok", p.ok) } else { Obj::new() };
    o.opt_str("format", p.format.map(treeflat::Format::as_str))
        .opt_str("encoding", p.encoding)
        .opt_str("declared_encoding", p.declared_encoding.as_deref())
        .num("decode_errors", p.decode_errors)
        .opt_str("record_path", p.record_path.as_deref())
        .num("records", p.records)
        .num("rows", p.rows)
        .raw("header", &header)
        .raw("api_error", &api_error)
        .raw("candidates", &candidates)
}

/// `apidata check --json`: one line for one file, its columns included.
pub fn check_line(input: &str, p: &Page, findings: &[Finding]) -> String {
    let fs = array(findings.iter().map(finding_json));
    let cols = array(p.columns.iter().map(column_json));
    let fields = page_fields(p, false).raw("columns", &cols).end();
    // `name` is the input already; the page's fields follow input, ok, findings.
    let mut o = Obj::new().str("input", input).bool("ok", p.ok).raw("findings", &fs).end();
    o.pop();
    o.push(',');
    o.push_str(&fields[1..]);
    o
}

/// The summary of a conversion: `input` (the file names), `ok`, `findings` (of reading and of
/// writing), then the files, the table's columns, the first `preview` rows as written, and
/// what was written.
pub fn convert_json(inputs: &[String], c: &Converted, out: &Output, preview: usize, dry: bool) -> String {
    let mut all: Vec<&Finding> = c.findings.iter().collect();
    all.extend(out.findings.iter());
    let ok = c.ok && !out.findings.iter().any(|f| f.severity == treeflat::Severity::High);
    let rows_shown = preview.min(c.table.rows.len());
    let preview_rows =
        array((0..rows_shown).map(|r| {
            array((0..c.table.columns.len()).map(|col| string(&cell_out(&c.table, r, col).unwrap_or_default())))
        }));
    let excel = match &out.xlsx_report {
        Some(r) => Obj::new()
            .num("truncated_cells", r.truncated_cells.len())
            .num("dropped_cells", r.dropped_cells.iter().map(|d| d.1).sum())
            .num("split_sheets", r.split_sheets.iter().map(Vec::len).sum())
            .end(),
        None => String::from("null"),
    };
    Obj::new()
        .raw("input", &array(inputs.iter().map(|s| string(s))))
        .bool("ok", ok)
        .raw("findings", &array(all.into_iter().map(finding_json)))
        .raw("files", &array(c.pages.iter().map(|p| page_fields(p, true).end())))
        .num("records", c.records)
        .num("rows", c.table.rows.len())
        .raw("columns", &array(c.columns.iter().map(column_json)))
        .raw("dropped", &array(c.dropped.iter().map(|s| string(s))))
        .str("target", out.target.code())
        .str("filename", &out.filename)
        .str("mime", out.mime)
        .bool("dry", dry)
        .num("size", out.bytes.len())
        .num("numbers", out.numbers)
        .num("numbers_as_text", out.numbers_as_text)
        .raw("excel", &excel)
        .raw("preview", &preview_rows)
        .end()
}
