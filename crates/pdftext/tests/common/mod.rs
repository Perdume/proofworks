//! Shared helpers of the pdftext tests.
#![allow(dead_code)]
use pdftext::{Encoding, Options, PageInput, PageText, dump, page};
use std::path::PathBuf;

pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

pub fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn pages(name: &str) -> Vec<PageInput> {
    dump::read(&read(&format!("{name}.dump"))).expect("dump")
}

pub fn run(p: &[PageInput], o: &Options) -> Vec<PageText> {
    p.iter().map(|x| page(x, o)).collect()
}

/// Every dump in tests/data (names without .dump), sorted.
pub fn dumps() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(data(""))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".dump"))
                .map(String::from)
        })
        .collect();
    v.sort();
    v
}

/// White space removed.
pub fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

pub fn unescape(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => o.push('\t'),
                Some('n') => o.push('\n'),
                Some(x) => o.push(x),
                None => {}
            }
        } else {
            o.push(c);
        }
    }
    o
}

/// truth.tsv rows: (kind, file, values).
pub fn truth() -> Vec<(String, String, Vec<String>)> {
    String::from_utf8(read("truth.tsv"))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let mut f = l.split('\t');
            let k = f.next().unwrap().to_string();
            let n = f.next().unwrap().to_string();
            (k, n, f.map(unescape).collect())
        })
        .collect()
}

/// pdftotext without poppler-data cannot read non-embedded CJK fonts on a
/// predefined CMap: such files are checked against the truth only.
pub fn pdftotext_blind(p: &[PageInput]) -> bool {
    p.iter().any(|pg| {
        pg.resources.fonts.iter().any(
            |(_, f)| matches!(&f.encoding, Encoding::CMapName(n) if !n.starts_with(b"Identity")),
        )
    })
}
