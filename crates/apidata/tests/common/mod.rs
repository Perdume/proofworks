//! Shared by the tests: the fixture scenarios (research/apidata/make_fixtures.py) and readers
//! for what apidata writes.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use apidata::json::{self, Json};

pub fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// The scenario directories, by name.
pub fn scenarios() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(data())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("expect.tsv").exists())
        .collect();
    v.sort();
    assert!(v.len() >= 8, "fixture scenarios missing: run research/apidata/make_fixtures.py");
    v
}

/// The answers of a scenario, sorted by name (bytes).
pub fn inputs(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir.join("in"))
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (p.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read(&p).unwrap())
        })
        .collect();
    v.sort();
    v
}

pub fn opts(dir: &Path) -> (String, Json) {
    let s = std::fs::read_to_string(dir.join("opts.json")).unwrap();
    let j = json::parse(&s).unwrap();
    (s, j)
}

pub fn expect_json(dir: &Path) -> Json {
    json::parse(&std::fs::read_to_string(dir.join("expect.json")).unwrap()).unwrap()
}

/// expect.tsv: rows of cells, escapes undone.
pub fn expect_rows(dir: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(dir.join("expect.tsv"))
        .unwrap()
        .lines()
        .map(|l| l.split('\t').map(unescape).collect())
        .collect()
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(o) => panic!("bad escape \\{o} in expect.tsv"),
                None => panic!("trailing backslash in expect.tsv"),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The entries of a ZIP package.
pub fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let ar = apidata::zipkit::read::Archive::open(bytes).unwrap();
    ar.entries
        .iter()
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), ar.extract(bytes, e, 1 << 30).unwrap()))
        .collect()
}

/// The sheets of an .xlsx.
pub fn sheets(xlsx: &[u8]) -> Vec<apidata::ooxml::reader::Sheet> {
    let parts = unzip(xlsx);
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    apidata::ooxml::reader::read(&refs).unwrap()
}

/// A CSV (RFC 4180, CRLF) read back into rows.
pub fn read_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    let mut any = false;
    while let Some(c) = it.next() {
        any = true;
        if quoted {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    it.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' {
            quoted = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut cell));
        } else if c == '\r' && it.peek() == Some(&'\n') {
            it.next();
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
            any = false;
        } else {
            cell.push(c);
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows
}
