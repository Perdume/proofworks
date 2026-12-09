//! Answers in the shapes people paste (ChatGPT and Claude answers as Markdown
//! and as the HTML a browser copies, a 공문 draft, edge cases) in the three
//! forms → `.hwpx` and `.docx` → read back by the writers' own readers:
//! the same outline as the model, package rules intact. The model, the clean
//! text and the file digests are recorded in tests/data/expected
//! (`AIDOC_RECORD=1 cargo test -p aidoc --test fixtures` writes them).

mod common;
use aidoc::{Form, render};
use common::*;

fn expected(name: &str) -> std::path::PathBuf {
    data().join("expected").join(name)
}

fn same_or_record(name: &str, got: &str, record: bool) {
    let p = expected(name);
    if record {
        std::fs::write(&p, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&p)
        .unwrap_or_else(|_| panic!("{name} missing: run with AIDOC_RECORD=1"));
    if want != got {
        let k = want
            .lines()
            .zip(got.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        panic!(
            "{name} differs from the record at line {}:\n  want {:?}\n  got  {:?}",
            k + 1,
            want.lines().nth(k).unwrap_or(""),
            got.lines().nth(k).unwrap_or("")
        );
    }
}

#[test]
fn fixtures() {
    let record = std::env::var_os("AIDOC_RECORD").is_some();
    let dump = std::env::var_os("AIDOC_DUMP").map(std::path::PathBuf::from);
    let (mut files, mut lines) = (0, 0);
    let mut digests = String::new();
    for (name, src) in answers() {
        for f in FORMS {
            let o = opts(f);
            let (doc, _) = aidoc::convert(&src, &o);
            let what = format!("{name} {}", f.name());
            let docx = aidoc::docx(&doc, &o);
            let hwpx = aidoc::hwpx(&doc, &o);
            lines += check_docx(&doc, &o, &docx, &what);
            lines += check_hwpx(&doc, &o, &hwpx, &what);
            files += 2;
            let stem = format!("{}.{}", name.replace('.', "-"), f.name());
            same_or_record(
                &format!("{stem}.json"),
                &(docxwrite::json::to_json(&doc) + "\n"),
                record,
            );
            same_or_record(
                &format!("{stem}.txt"),
                &render::text(&doc, aidoc::look(&o)),
                record,
            );
            for (ext, b) in [("docx", &docx), ("hwpx", &hwpx)] {
                digests.push_str(&format!(
                    "{stem}.{ext}\t{}\t{:08x}\n",
                    b.len(),
                    zipkit::crc32::crc32(b)
                ));
            }
            if let Some(d) = &dump {
                std::fs::create_dir_all(d).unwrap();
                std::fs::write(d.join(format!("{stem}.docx")), &docx).unwrap();
                std::fs::write(d.join(format!("{stem}.hwpx")), &hwpx).unwrap();
                std::fs::write(
                    d.join(format!("{stem}.json")),
                    docxwrite::json::to_json(&doc),
                )
                .unwrap();
            }
        }
    }
    same_or_record("digests.tsv", &digests, record);
    println!(
        "aidoc fixtures: {} answers x 3 forms -> {files} files read back as the model says ({lines} outline lines), \
         models, clean text and file digests as recorded",
        answers().len()
    );
}

/// The same answer copied as Markdown (the copy button) and as the page's
/// HTML (selecting the answer) gives the same document.
#[test]
fn markdown_and_html_agree() {
    let all = answers();
    let mut pairs = 0;
    for (name, src) in &all {
        let Some(stem) = name.strip_suffix(".md") else {
            continue;
        };
        let Some((_, html)) = all.iter().find(|(n, _)| *n == format!("{stem}.html")) else {
            continue;
        };
        if stem == "edge" {
            continue; // two different edge collections
        }
        for f in FORMS {
            let o = opts(f);
            let a = docxwrite::json::to_json(&aidoc::convert(src, &o).0);
            let b = docxwrite::json::to_json(&aidoc::convert(html, &o).0);
            assert_eq!(
                a,
                b,
                "{stem} {}: Markdown and HTML give different documents",
                f.name()
            );
        }
        pairs += 1;
    }
    assert!(pairs >= 2);
    println!("aidoc parity: {pairs} answers, Markdown = copied page HTML in all 3 forms");
}

/// "깨끗한 글" keeps no Markdown symbol.
#[test]
fn clean_text_has_no_markdown() {
    for (name, src) in answers() {
        for f in FORMS {
            let o = opts(f);
            let (doc, _) = aidoc::convert(&src, &o);
            let t = render::text(&doc, aidoc::look(&o));
            let bad = markdown_left(&t);
            assert!(
                bad.is_empty(),
                "{name} {}: Markdown left in the clean text: {bad:?}",
                f.name()
            );
        }
    }
}

/// The 공문 form passes the gongmun engine's structure rules (item symbols in
/// order and level, 끝., 붙임 at the margin) on every fixture.
#[test]
fn gongmun_form_passes_the_checker() {
    let structural =
        |r: &str| r.starts_with("item") || r.starts_with("end") || r.starts_with("attach");
    let mut checked = 0;
    for (name, src) in answers() {
        let o = opts(Form::Gongmun);
        let (doc, notes) = aidoc::convert(&src, &o);
        let t = render::text(&doc, aidoc::look(&o));
        let found = aidoc::gongmun_findings(&t, &o);
        let bad: Vec<String> = found
            .iter()
            .filter(|f| structural(f.rule))
            .map(|f| format!("line {} {} {:?}: {}", f.line, f.rule, f.text, f.message))
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:#?}\n{t}");
        assert!(
            notes.end_mark || t.trim_end().ends_with("끝."),
            "{name}: no end mark"
        );
        checked += 1;
    }
    println!(
        "aidoc gongmun: {checked} answers in the 공문 form, 0 item / 끝 / 붙임 findings by the gongmun engine"
    );
}
