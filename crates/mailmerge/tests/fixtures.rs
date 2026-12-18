//! Every scenario of tests/data (written by research/mailmerge/make_fixtures.py) gives the
//! messages that script computed with its own implementation of the rules: the sheet, the
//! header row and the columns found, the recipient column guessed, the general findings,
//! and per person the line, the recipient, SMS/LMS, the byte count, the rule ids and the
//! text. Both output files read back to the same messages, and the page operation gives the
//! same bytes as the library.

use std::fs;
use std::path::{Path, PathBuf};

use mailmerge::json::{self, Json};
use mailmerge::{Options, Target, merge, read, wasm, write};

fn scenarios() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("data");
    let mut v: Vec<PathBuf> =
        fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).filter(|p| p.join("opts.json").is_file()).collect();
    v.sort();
    v
}

fn input(dir: &Path) -> (String, Vec<u8>) {
    let mut files: Vec<PathBuf> = fs::read_dir(dir.join("in")).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 1, "{}", dir.display());
    let f = files.pop().unwrap();
    (f.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&f).unwrap())
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(x) => out.push(x),
            None => out.push('\\'),
        }
    }
    out
}

struct Expected {
    line: usize,
    to: String,
    kind: String,
    bytes: usize,
    rules: String,
    text: String,
}

fn expected(dir: &Path) -> Vec<Expected> {
    let tsv = fs::read_to_string(dir.join("expect.tsv")).unwrap();
    tsv.lines()
        .skip(1)
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 6, "{l}");
            Expected {
                line: f[0].parse().unwrap(),
                to: unescape(f[1]),
                kind: f[2].to_string(),
                bytes: f[3].parse().unwrap(),
                rules: f[4].to_string(),
                text: unescape(f[5]),
            }
        })
        .collect()
}

fn strs(j: Option<&Json>) -> Vec<String> {
    j.and_then(Json::as_array).unwrap_or(&[]).iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

/// The column named `name` of a grid read back (header in its first row), by rows.
fn column(grid: &[Vec<String>], name: &str) -> Vec<String> {
    let c = grid[0].iter().position(|h| h == name).unwrap_or_else(|| panic!("no column {name}: {:?}", grid[0]));
    grid[1..].iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()
}

#[test]
fn scenarios_give_the_expected_messages() {
    let mut done = Vec::new();
    for dir in scenarios() {
        let label = dir.file_name().unwrap().to_string_lossy().into_owned();
        let (name, bytes) = input(&dir);
        let opts_text = fs::read_to_string(dir.join("opts.json")).unwrap();
        let opts = Options::from_json(&json::parse(&opts_text).unwrap());
        let meta = json::parse(&fs::read_to_string(dir.join("expect.json")).unwrap()).unwrap();
        let book = read::read(&name, &bytes).unwrap_or_else(|p| panic!("{label}: {}", p.message));
        let list = read::list(&book, opts.sheet, opts.header_row);
        if let Some(s) = meta.get("sheet").and_then(Json::as_str) {
            assert_eq!(book.sheets[list.sheet].name, s, "{label}: sheet");
        }
        assert_eq!(list.columns, strs(meta.get("columns")), "{label}: columns");
        assert_eq!(Some(list.header_row + 1), meta.get("header_row").and_then(Json::as_usize), "{label}: header row");
        assert!(list.header_sure, "{label}: header row not sure");

        let m = merge(&list, &opts);
        let to = m.to_col.map(|c| m.columns[c].clone());
        assert_eq!(to.as_deref(), meta.get("to_column").and_then(Json::as_str), "{label}: recipient column");
        let mut general: Vec<String> = m.general.iter().map(|n| n.check.id().to_string()).collect();
        general.sort();
        general.dedup();
        assert_eq!(general, strs(meta.get("general")), "{label}: general findings");

        let want = expected(&dir);
        assert_eq!(m.messages.len(), want.len(), "{label}: messages");
        assert_eq!(Some(want.len()), meta.get("messages").and_then(Json::as_usize));
        for (msg, e) in m.messages.iter().zip(&want) {
            let at = format!("{label} line {}", e.line);
            assert_eq!(msg.line, e.line, "{at}");
            assert_eq!(msg.text, e.text, "{at}: text");
            assert_eq!(msg.to, e.to, "{at}: recipient");
            assert_eq!(msg.kind.map_or("", |k| k.code()), e.kind, "{at}: kind");
            assert_eq!(msg.bytes, e.bytes, "{at}: bytes");
            let mut rules: Vec<&str> = msg.notes.iter().map(|n| n.check.id()).collect();
            rules.sort();
            rules.dedup();
            assert_eq!(rules.join(","), e.rules, "{at}: rules {:?}", msg.notes);
        }

        let stem = read::stem(&name).to_string();
        for target in [Target::Xlsx, Target::Csv] {
            let out = write(&book, &list, &m, target);
            assert_eq!(out.filename, format!("{stem} 문구{}", target.suffix()), "{label}");
            let back = read::read(&out.filename, &out.bytes).unwrap_or_else(|p| panic!("{label}: {}", p.message));
            let grid = &back.sheets[0].grid;
            assert_eq!(grid.len(), want.len() + 1, "{label} {}: rows", target.code());
            let texts: Vec<String> = want.iter().map(|e| e.text.clone()).collect();
            assert_eq!(column(grid, "문구"), texts, "{label} {}: texts", target.code());
            if m.to_col.is_some() {
                let tos: Vec<String> = want.iter().map(|e| e.to.clone()).collect();
                assert_eq!(column(grid, "받는 사람"), tos, "{label} {}", target.code());
            }
            if opts.channel == mailmerge::Channel::Sms {
                let counts: Vec<String> = want.iter().map(|e| e.bytes.to_string()).collect();
                assert_eq!(column(grid, "바이트"), counts, "{label} {}", target.code());
            }
            // the page: the same options with a target give the same file
            let with_target = format!("{{\"target\":\"{}\",{}", target.code(), &opts_text.trim_start()[1..]);
            let (report, data) = wasm::merge_json(&book, &with_target);
            assert_eq!(data, out.bytes, "{label} {}: page bytes", target.code());
            assert!(report.contains(&format!("\"filename\":{}", json::string(&out.filename))), "{label}");
        }
        done.push(label);
    }
    assert_eq!(done, ["booking", "course", "grades", "notice", "numbers", "points", "school"]);
}
