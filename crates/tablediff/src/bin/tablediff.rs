//! tablediff: compare and merge CSV tables from the command line.
use std::io::{Read, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

use tablediff::{
    AlignOptions, Columns, Dedupe, DiffOptions, KOREAN_SYNONYMS, KeyOptions, MergeOptions, Normalize, Table,
    align_headers, apply, diff_keyed, diff_unkeyed, json, merge, suggest_diff_keys, suggest_keys,
};

const USAGE: &str = "\
tablediff: compare and merge CSV tables (UTF-8, header row, comma or tab)

usage:
  tablediff keys FILE [NEW]            rank key columns (of FILE, or for comparing FILE with NEW)
  tablediff diff OLD NEW [--key COL]...
                                        added, removed, changed and moved rows;
                                        without --key the rows are compared in order
  tablediff align FILE...              which columns of the files are the same column
  tablediff merge FILE... [-o OUT]     one table from all files, columns matched by header

options:
  --key COL          key column of OLD: a header name, or #N for column N (1-based);
                     repeat for a composite key; `--key auto` takes the best perfect key
  --header-row N     the header is line N of every file (1-based, default 1)
  --spaces           ignore leading, trailing and repeated spaces in cells
  --ignore-case      ignore letter case in cells
  --numbers          1,000 = 1000 = 1000.00 in cells
  --width            full-width letters and digits equal ASCII ones
  --loose            all four of the above
  --ignore-order     row order does not matter (diff)
  --by-position      pair columns by position, not by header (diff)
  --synonyms         also match headers through the built-in Korean synonym list
                     (연락처 = 전화번호, 성명 = 이름, ...)
  --source-col NAME  merge: first column NAME with the file each row came from
  --dedupe MODE      merge: drop duplicate rows, MODE exact or normalized (with the
                     cell options above)
  --skip-blank       merge: drop blank rows
  --skip-total       merge: drop total rows (합계, 소계, Total, ...)
  -o OUT             merge: write OUT instead of standard output
  --bom              merge: start the output with a UTF-8 byte order mark (for Excel)
  --delimiter C      field delimiter (default: tab for .tsv files, comma otherwise)
  --json             one JSON line: input (the file or files), ok, findings (the
                     differences of diff, suggested joins of align, rows left out
                     by merge) and the full report; merge writes it to standard
                     error unless -o is given, since the table goes to standard output
  --summary          diff: counts only
  -h, --help         print this help
  -V, --version      print the version

exit status: diff 0 = same, 1 = different; 2 = trouble
";

struct Args {
    cmd: String,
    files: Vec<String>,
    keys: Vec<String>,
    header_row: usize,
    norm: Normalize,
    ignore_order: bool,
    by_position: bool,
    synonyms: bool,
    source_col: Option<String>,
    dedupe: Dedupe,
    skip_blank: bool,
    skip_total: bool,
    out: Option<String>,
    bom: bool,
    delimiter: Option<u8>,
    json: bool,
    summary: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or_else(|| String::from("missing command"))?;
    if cmd == "-h" || cmd == "--help" || cmd == "help" {
        print!("{USAGE}");
        std::process::exit(0);
    }
    let mut a = Args {
        cmd,
        files: Vec::new(),
        keys: Vec::new(),
        header_row: 0,
        norm: Normalize::EXACT,
        ignore_order: false,
        by_position: false,
        synonyms: false,
        source_col: None,
        dedupe: Dedupe::None,
        skip_blank: false,
        skip_total: false,
        out: None,
        bom: false,
        delimiter: None,
        json: false,
        summary: false,
    };
    let value =
        |it: &mut std::iter::Skip<std::env::Args>, name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
    while let Some(x) = it.next() {
        match x.as_str() {
            "--key" => a.keys.push(value(&mut it, "--key")?),
            "--header-row" => {
                let n: usize =
                    value(&mut it, "--header-row")?.parse().map_err(|_| "--header-row needs a number from 1")?;
                if n == 0 {
                    return Err("--header-row counts from 1".into());
                }
                a.header_row = n - 1;
            }
            "--spaces" => a.norm.spaces = true,
            "--ignore-case" => a.norm.ignore_case = true,
            "--numbers" => a.norm.numbers = true,
            "--width" => a.norm.width = true,
            "--loose" => a.norm = Normalize::ALL,
            "--ignore-order" => a.ignore_order = true,
            "--by-position" => a.by_position = true,
            "--synonyms" => a.synonyms = true,
            "--source-col" => a.source_col = Some(value(&mut it, "--source-col")?),
            "--dedupe" => {
                a.dedupe = match value(&mut it, "--dedupe")?.as_str() {
                    "exact" => Dedupe::Exact,
                    "normalized" => Dedupe::Normalized,
                    "none" => Dedupe::None,
                    m => return Err(format!("--dedupe {m}: use exact or normalized")),
                }
            }
            "--skip-blank" => a.skip_blank = true,
            "--skip-total" => a.skip_total = true,
            "-o" | "--output" => a.out = Some(value(&mut it, "-o")?),
            "--bom" => a.bom = true,
            "--delimiter" => {
                let d = value(&mut it, "--delimiter")?;
                let d = if d == "\\t" || d == "tab" { "\t".to_string() } else { d };
                if d.len() != 1 {
                    return Err("--delimiter takes one ASCII character".into());
                }
                a.delimiter = Some(d.as_bytes()[0]);
            }
            "--json" => a.json = true,
            "--summary" => a.summary = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option {s}")),
            _ => a.files.push(x),
        }
    }
    Ok(a)
}

/// RFC 4180 fields: quoted fields may hold the delimiter, quotes (doubled) and line breaks;
/// lines end with LF or CRLF; a final line break adds no row.
fn parse_csv(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    let mut at_start = true;
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            c if c == delim => {
                row.push(std::mem::take(&mut field));
                at_start = true;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                at_start = true;
                any = false;
            }
            c => {
                field.push(c);
                at_start = false;
            }
        }
    }
    if any {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn write_csv(rows: impl Iterator<Item = Vec<String>>, delim: char, bom: bool) -> String {
    let mut out = String::new();
    if bom {
        out.push('\u{FEFF}');
    }
    for row in rows {
        for (i, f) in row.iter().enumerate() {
            if i > 0 {
                out.push(delim);
            }
            if f.contains([delim, '"', '\n', '\r']) || f.starts_with(' ') || f.ends_with(' ') {
                out.push('"');
                out.push_str(&f.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(f);
            }
        }
        out.push_str("\r\n");
    }
    out
}

fn delimiter(a: &Args, path: &str) -> char {
    match a.delimiter {
        Some(d) => d as char,
        None if path.to_ascii_lowercase().ends_with(".tsv") => '\t',
        None => ',',
    }
}

fn read_table(a: &Args, path: &str) -> Result<Table, String> {
    let mut bytes = Vec::new();
    if path == "-" {
        std::io::stdin().read_to_end(&mut bytes).map_err(|e| format!("standard input: {e}"))?;
    } else {
        bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        format!("{path}: not UTF-8 (a CP949 or UTF-16 file? convert it first, e.g. `hanenc convert --to utf-8 {path}`)")
    })?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    Ok(Table::from_grid(parse_csv(text, delimiter(a, path)), a.header_row))
}

fn column(t: &Table, spec: &str) -> Result<usize, String> {
    if let Some(n) = spec.strip_prefix('#') {
        let n: usize = n.parse().map_err(|_| format!("--key {spec}: #N needs a number"))?;
        if n == 0 || n > t.width() {
            return Err(format!("--key {spec}: the old table has columns #1 to #{}", t.width()));
        }
        return Ok(n - 1);
    }
    t.column(spec).ok_or_else(|| format!("--key {spec}: no such header in the old table ({})", t.header.join(", ")))
}

fn align_opts(a: &Args) -> AlignOptions {
    if a.synonyms { AlignOptions::with_synonyms(KOREAN_SYNONYMS) } else { AlignOptions::default() }
}

fn show(row: &[String]) -> String {
    row.iter().map(|c| if c.contains([',', '"']) { format!("{c:?}") } else { c.clone() }).collect::<Vec<_>>().join(",")
}

fn run() -> Result<u8, String> {
    let a = parse_args()?;
    let stdout = &mut std::io::stdout().lock();
    let line = |r: usize| r + a.header_row + 2;
    match a.cmd.as_str() {
        "keys" => {
            let (t, b) = match a.files.as_slice() {
                [f] => (read_table(&a, f)?, None),
                [f, g] => (read_table(&a, f)?, Some(read_table(&a, g)?)),
                _ => return Err("keys takes one file (or two to compare)".into()),
            };
            let opts = KeyOptions::default();
            let ks = match &b {
                Some(b) => suggest_diff_keys(&t, b, &opts),
                None => suggest_keys(&t, &opts),
            };
            if a.json {
                let found = if ks.iter().any(|k| k.is_perfect()) {
                    Vec::new()
                } else {
                    vec![cli::finding_json("tablediff/no-unique-key", "low", "no column is a unique, non-blank key")]
                };
                let report = format!("{{\"keys\":{}}}", json::keys(&ks));
                writeln!(stdout, "{}", json_line(&a.files, true, &found, &report)).ok();
            } else {
                for k in &ks {
                    let mut notes = Vec::new();
                    if k.is_perfect() {
                        notes.push("perfect".to_string());
                    }
                    if k.row_number {
                        notes.push("row numbers".into());
                    }
                    if k.name_hint {
                        notes.push("id-like name".into());
                    }
                    if let Some(o) = k.overlap {
                        notes.push(format!("overlap {:.1}%", o * 100.0));
                    }
                    let cols: Vec<String> =
                        k.cols.iter().zip(&k.names).map(|(c, n)| format!("#{} {n}", c + 1)).collect();
                    writeln!(
                        stdout,
                        "{}: unique {:.1}%, blank {:.1}%{}{}",
                        cols.join(" + "),
                        k.unique_ratio * 100.0,
                        k.blank_ratio * 100.0,
                        if notes.is_empty() { "" } else { ", " },
                        notes.join(", ")
                    )
                    .ok();
                }
            }
            Ok(0)
        }
        "diff" => {
            let [f, g] = a.files.as_slice() else { return Err("diff takes two files: OLD NEW".into()) };
            let (ta, tb) = (read_table(&a, f)?, read_table(&a, g)?);
            let opts = DiffOptions {
                normalize: a.norm,
                ignore_order: a.ignore_order,
                columns: if a.by_position { Columns::ByPosition } else { Columns::ByHeader },
                align: align_opts(&a),
            };
            let d = if a.keys.is_empty() {
                diff_unkeyed(&ta, &tb, &opts)
            } else {
                let cols =
                    if a.keys == ["auto"] {
                        let ks = suggest_diff_keys(&ta, &tb, &KeyOptions { normalize: a.norm, pairs: true });
                        match ks.first() {
                            Some(k) if k.is_perfect() && !k.row_number => k.cols.clone(),
                            _ => return Err(
                                "--key auto: no column is a unique, non-blank key in both files; name one with --key"
                                    .into(),
                            ),
                        }
                    } else {
                        a.keys.iter().map(|k| column(&ta, k)).collect::<Result<Vec<_>, _>>()?
                    };
                diff_keyed(&ta, &tb, &cols, &opts).map_err(|e| e.to_string())?
            };
            debug_assert!(apply(&d, &ta).is_ok());
            if a.json {
                writeln!(stdout, "{}", cli::json_line_all(&a.files, d.is_empty(), &diff_findings(&d), &json::diff(&d, false)))
                    .ok();
            } else {
                let s = d.summary();
                let c = &d.columns;
                let mut cols = Vec::new();
                cols.extend(c.added.iter().map(|&x| format!("+ {}", c.header_b[x])));
                cols.extend(c.removed.iter().map(|&x| format!("- {}", c.header_a[x])));
                cols.extend(
                    c.fuzzy
                        .iter()
                        .map(|m| format!("{:?} = {:?} ({})", m.a, m.b, format!("{:?}", m.why).to_lowercase())),
                );
                if !cols.is_empty() {
                    writeln!(stdout, "columns: {}", cols.join(" | ")).ok();
                }
                if !d.key_cols.is_empty() {
                    let names: Vec<&str> = d.key_cols.iter().map(|&k| c.header_a[k].as_str()).collect();
                    writeln!(stdout, "key: {}", names.join(" + ")).ok();
                }
                writeln!(
                    stdout,
                    "rows: {} -> {} | added {} | removed {} | changed {} rows ({} cells) | moved {}",
                    s.rows_a, s.rows_b, s.added_rows, s.removed_rows, s.changed_rows, s.changed_cells, s.moved_rows
                )
                .ok();
                if !d.key_cols.is_empty() {
                    writeln!(
                        stdout,
                        "duplicate keys: {} in old, {} in new | blank keys: {} in old, {} in new",
                        s.dup_keys_a, s.dup_keys_b, s.blank_keys_a, s.blank_keys_b
                    )
                    .ok();
                }
                if !a.summary {
                    for k in &d.dup_keys_a {
                        let lines: Vec<String> = k.rows.iter().map(|&r| line(r).to_string()).collect();
                        writeln!(stdout, "! old key {} on lines {}", k.key.join(" + "), lines.join(", ")).ok();
                    }
                    for k in &d.dup_keys_b {
                        let lines: Vec<String> = k.rows.iter().map(|&r| line(r).to_string()).collect();
                        writeln!(stdout, "! new key {} on lines {}", k.key.join(" + "), lines.join(", ")).ok();
                    }
                    for &r in &d.removed_rows {
                        writeln!(stdout, "- old line {}: {}", line(r), show(&ta.padded_row(r, ta.width()))).ok();
                    }
                    for (&r, cells) in d.added_rows.iter().zip(&d.added_cells) {
                        writeln!(stdout, "+ new line {}: {}", line(r), show(cells)).ok();
                    }
                    for ch in &d.changed {
                        let key = if ch.key.is_empty() { String::new() } else { format!(" [{}]", ch.key.join(" + ")) };
                        writeln!(
                            stdout,
                            "~ line {} -> {}{} {}: {:?} -> {:?}",
                            line(ch.row_a),
                            line(ch.row_b),
                            key,
                            c.header_b[ch.col_b],
                            ch.old,
                            ch.new
                        )
                        .ok();
                    }
                    for &(ra, rb) in &d.moved {
                        writeln!(stdout, "> moved: old line {} -> new line {}", line(ra), line(rb)).ok();
                    }
                }
            }
            Ok(if d.is_empty() { 0 } else { 1 })
        }
        "align" => {
            if a.files.is_empty() {
                return Err("align takes files".into());
            }
            let tables = a.files.iter().map(|f| read_table(&a, f)).collect::<Result<Vec<_>, _>>()?;
            let heads: Vec<Vec<String>> = tables.iter().map(|t| t.header.clone()).collect();
            let al = align_headers(&heads, &align_opts(&a));
            let sugg = al.suggest_joins(KOREAN_SYNONYMS);
            if a.json {
                let found: Vec<String> = sugg
                    .iter()
                    .map(|s| {
                        let msg = format!("{} and {} may be the same column", al.union[s.keep], al.union[s.other]);
                        cli::finding_json("tablediff/maybe-same-column", "low", &msg)
                    })
                    .collect();
                writeln!(stdout, "{}", cli::json_line_all(&a.files, true, &found, &json::alignment(&al, &sugg))).ok();
            } else {
                for (u, name) in al.union.iter().enumerate() {
                    let srcs: Vec<String> = (0..tables.len())
                        .map(|t| match al.column_of(t, u) {
                            Some(c) if tables[t].name(c) == name => format!("{}", c + 1),
                            Some(c) => format!("{} ({})", c + 1, tables[t].name(c)),
                            None => "-".into(),
                        })
                        .collect();
                    writeln!(stdout, "{name}: {}", srcs.join(" | ")).ok();
                }
                for s in &sugg {
                    writeln!(
                        stdout,
                        "? {} and {} may be the same column ({:?})",
                        al.union[s.keep], al.union[s.other], s.why
                    )
                    .ok();
                }
            }
            Ok(0)
        }
        "merge" => {
            if a.files.is_empty() {
                return Err("merge takes files".into());
            }
            let tables = a.files.iter().map(|f| read_table(&a, f)).collect::<Result<Vec<_>, _>>()?;
            let heads: Vec<Vec<String>> = tables.iter().map(|t| t.header.clone()).collect();
            let al = align_headers(&heads, &align_opts(&a));
            let opts = MergeOptions {
                source_col: a.source_col.clone(),
                source_labels: a.files.clone(),
                dedupe: a.dedupe,
                normalize: if a.norm.is_exact() { Normalize::ALL } else { a.norm },
                skip_blank_rows: a.skip_blank,
                skip_total_rows: a.skip_total,
            };
            let m = merge(&tables, &al, &opts).map_err(|e| e.to_string())?;
            let delim = match &a.out {
                Some(o) => delimiter(&a, o),
                None => a.delimiter.map_or(',', char::from),
            };
            let text =
                write_csv(std::iter::once(m.table.header.clone()).chain(m.table.rows.iter().cloned()), delim, a.bom);
            match &a.out {
                Some(o) => std::fs::write(o, text).map_err(|e| format!("{o}: {e}"))?,
                None => stdout.write_all(text.as_bytes()).map_err(|e| e.to_string())?,
            }
            if a.json {
                let mut found = Vec::new();
                for (n, rule, what) in
                    [(m.duplicates.len(), "duplicate-rows", "duplicate"), (m.skipped.len(), "skipped-rows", "blank or total")]
                {
                    if n > 0 {
                        let msg = format!("{n} {what} rows left out");
                        found.push(cli::finding_with(&format!("tablediff/{rule}"), "low", &msg, &format!("\"count\":{n}")));
                    }
                }
                for f in &al.fuzzy {
                    let msg = format!("{} column {:?} joined {:?} ({:?})", a.files[f.table], f.b, f.a, f.why);
                    found.push(cli::finding_json("tablediff/column-joined", "low", &msg));
                }
                let line = cli::json_line_all(&a.files, true, &found, &json::merged(&m));
                // The table itself goes to standard output unless -o names a file.
                if a.out.is_some() {
                    writeln!(stdout, "{line}").ok();
                } else {
                    eprintln!("{line}");
                }
            } else {
                eprintln!(
                    "merged {} files: {} rows, {} columns; {} duplicates and {} skipped rows left out",
                    tables.len(),
                    m.table.rows.len(),
                    m.table.header.len(),
                    m.duplicates.len(),
                    m.skipped.len()
                );
                for f in &al.fuzzy {
                    eprintln!("  {} column {:?} joined {:?} ({:?})", a.files[f.table], f.b, f.a, f.why);
                }
            }
            Ok(0)
        }
        c => Err(format!("unknown command {c}")),
    }
}

/// `input` of a `--json` line: the file, or the list of files a command combines.
fn json_line(files: &[String], ok: bool, found: &[String], report: &str) -> String {
    match files {
        [f] => cli::json_line(f, ok, found, report),
        _ => cli::json_line_all(files, ok, found, report),
    }
}

/// The differences of a diff as findings, one per kind, with its count.
fn diff_findings(d: &tablediff::Diff) -> Vec<String> {
    let s = d.summary();
    let mut v = Vec::new();
    let mut add = |n: usize, rule: &str, sev: &str, msg: String| {
        if n > 0 {
            v.push(cli::finding_with(&format!("tablediff/{rule}"), sev, &msg, &format!("\"count\":{n}")));
        }
    };
    add(s.added_cols, "columns-added", "medium", format!("{} columns added", s.added_cols));
    add(s.removed_cols, "columns-removed", "medium", format!("{} columns removed", s.removed_cols));
    add(s.added_rows, "rows-added", "medium", format!("{} rows added", s.added_rows));
    add(s.removed_rows, "rows-removed", "medium", format!("{} rows removed", s.removed_rows));
    add(s.changed_cells, "cells-changed", "medium", format!("{} cells changed in {} rows", s.changed_cells, s.changed_rows));
    add(s.moved_rows, "rows-moved", "low", format!("{} rows moved", s.moved_rows));
    let dups = s.dup_keys_a + s.dup_keys_b;
    add(dups, "duplicate-keys", "high", format!("duplicate keys: {} in old, {} in new", s.dup_keys_a, s.dup_keys_b));
    let blanks = s.blank_keys_a + s.blank_keys_b;
    add(blanks, "blank-keys", "medium", format!("blank keys: {} in old, {} in new", s.blank_keys_a, s.blank_keys_b));
    v
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("tablediff: {e}");
            if e.starts_with("missing command") || e.starts_with("unknown") {
                eprint!("{USAGE}");
            }
            ExitCode::from(2)
        }
    }
}
