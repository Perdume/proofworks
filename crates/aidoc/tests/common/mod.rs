//! Shared by the integration tests: fixtures, unzipping, and the checks that
//! a written file reads back as the model says.
#![allow(dead_code)]

use aidoc::{Doc, Form, Options, form, model};
use std::path::{Path, PathBuf};

pub const FORMS: [Form; 3] = [Form::Basic, Form::Report, Form::Gongmun];

pub fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// The answer fixtures: (file name, text).
pub fn answers() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(data().join("answers"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("md" | "html")))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

pub fn opts(form: Form) -> Options {
    Options {
        form,
        ..Options::default()
    }
}

/// The entries of a ZIP: (name, method, extra field length, data).
pub fn unzip(bytes: &[u8]) -> Vec<(String, u16, usize, Vec<u8>)> {
    let a = zipkit::read::Archive::open(bytes).expect("a ZIP");
    a.entries
        .iter()
        .map(|e| {
            let data = a.extract(bytes, e, 64 << 20).expect("entry data");
            (
                String::from_utf8(e.name.clone()).unwrap(),
                e.method,
                e.extra.len(),
                data,
            )
        })
        .collect()
}

/// The `.docx` of `doc` read back by docxwrite's own reader equals the outline
/// docxwrite predicts from the model, and the package rules hold. Returns the
/// number of outline lines.
pub fn check_docx(doc: &Doc, o: &Options, bytes: &[u8], what: &str) -> usize {
    let parts: Vec<docxwrite::Part> = unzip(bytes)
        .into_iter()
        .map(|(name, _, _, data)| docxwrite::Part {
            name,
            data,
            compress: true,
        })
        .collect();
    let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, docxwrite::PART_NAMES, "{what}: docx part order");
    let problems = docxwrite::check::check(&parts);
    assert!(problems.is_empty(), "{what}: docx check: {problems:?}");
    let wopts = form::docx_options(o.form, false);
    let got =
        docxwrite::readback::read(&parts).unwrap_or_else(|e| panic!("{what}: docx readback: {e}"));
    let want = docxwrite::outline(doc, &wopts);
    if got != want {
        for (k, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{what}: docx line {k}");
        }
        panic!(
            "{what}: docx has {} lines, the model {}",
            got.len(),
            want.len()
        );
    }
    got.len()
}

/// The same for `.hwpx`, plus Hangul's packing rules: `mimetype` first,
/// stored, no extra field, `application/hwp+zip`; entries in Hangul's order.
pub fn check_hwpx(doc: &Doc, o: &Options, bytes: &[u8], what: &str) -> usize {
    let entries = unzip(bytes);
    let (n0, m0, x0, d0) = &entries[0];
    assert_eq!(
        (n0.as_str(), *m0, *x0, d0.as_slice()),
        ("mimetype", 0, 0, &b"application/hwp+zip"[..]),
        "{what}: mimetype"
    );
    let parts: Vec<hwpxwrite::Part> = entries
        .into_iter()
        .map(|(name, method, _, data)| hwpxwrite::Part {
            compress: method != 0,
            name,
            data,
        })
        .collect();
    let hdoc = model::to_hwpx(doc);
    let wopts = form::hwpx_options(o.form, false);
    let want_names: Vec<String> = hwpxwrite::write(&hdoc, &wopts)
        .into_iter()
        .map(|p| p.name)
        .collect();
    let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, want_names, "{what}: hwpx entry order");
    let problems = hwpxwrite::check::check(&parts);
    assert!(problems.is_empty(), "{what}: hwpx check: {problems:?}");
    let got =
        hwpxwrite::readback::read(&parts).unwrap_or_else(|e| panic!("{what}: hwpx readback: {e}"));
    let want = hwpxwrite::outline(&hdoc, &wopts);
    if got != want {
        for (k, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{what}: hwpx line {k}");
        }
        panic!(
            "{what}: hwpx has {} lines, the model {}",
            got.len(),
            want.len()
        );
    }
    got.len()
}

/// Markdown symbols that must not be left in a document's text.
pub fn markdown_left(text: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for (k, line) in text.lines().enumerate() {
        let l = line.trim_start();
        let hit = l.contains("**")
            || l.contains("```")
            || l.starts_with("# ")
            || l.starts_with("## ")
            || l.starts_with("### ")
            || (l.starts_with('|') && l.contains("---"))
            || l.starts_with("- [")
            || l.starts_with("> ");
        if hit {
            bad.push(format!("{}: {line}", k + 1));
        }
    }
    bad
}
