//! Every written `.docx` and `.hwpx` read back by `doctext` (R3-02), a reader
//! that shares no code with the writers: the text with the list numbers and
//! bullets a reader shows equals the page's clean text (`aidoc text`), the
//! headings have the levels, numbers and text of the model, and the tables
//! are all there.
mod common;
use aidoc::{Block, Form, model};
use common::*;

fn read(bytes: &[u8]) -> doctext::Doc {
    let entries = unzip(bytes);
    let mut parts = doctext::Parts::new();
    for (name, _, _, data) in &entries {
        parts.insert(name, data);
    }
    let kind = doctext::detect(&parts).expect("a known format");
    doctext::extract(&parts, kind).expect("readable")
}

const BULLETS: &[char] = &['•', '◦', '▪', '●', '○', '■', '□', '◆', '◇'];

/// Lines without indentation, blank lines and runs of spaces; every bullet
/// as `•`; a box drawn as the bullet itself (Hangul's task items) as `• ☐`.
fn norm(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in s.lines() {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            continue;
        }
        let mut cs = l.chars();
        let first = cs.next().unwrap();
        let rest: String = cs.collect();
        out.push(if BULLETS.contains(&first) && rest.starts_with(' ') {
            format!("•{rest}")
        } else if matches!(first, '☐' | '☑') {
            format!("• {l}")
        } else {
            l
        });
    }
    out
}

/// (level, number, text) of every heading paragraph.
fn headings(d: &doctext::Doc) -> Vec<(u8, String, String)> {
    d.blocks
        .iter()
        .filter_map(|b| match b {
            doctext::Block::Para(p) if p.style_level > 0 => {
                Some((p.style_level, p.list_label.clone(), p.text.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn doctext_reads_what_the_page_shows() {
    let (mut files, mut lines, mut heads, mut tables) = (0, 0, 0, 0);
    for (name, src) in answers() {
        for form in FORMS {
            let o = opts(form);
            let (doc, _) = aidoc::convert(&src, &o);
            let what = format!("{name} {}", form.name());
            let want = norm(&aidoc::render::text(&doc, aidoc::look(&o)));
            let model_heads: Vec<(u8, String)> = doc
                .blocks
                .iter()
                .filter_map(|b| match b {
                    Block::Heading { level, content } => Some((*level, model::plain(content))),
                    _ => None,
                })
                .collect();
            let model_tables = doc
                .blocks
                .iter()
                .filter(|b| matches!(b, Block::Table(_)))
                .count();
            let mut seen = Vec::new();
            for (kind, bytes) in [
                ("docx", aidoc::docx(&doc, &o)),
                ("hwpx", aidoc::hwpx(&doc, &o)),
            ] {
                let d = read(&bytes);
                let got = norm(&doctext::plain(&d));
                if got != want {
                    let i = got.iter().zip(&want).take_while(|(a, b)| a == b).count();
                    panic!(
                        "{what} {kind}: doctext line {i} is {:?}, the clean text has {:?}",
                        got.get(i),
                        want.get(i)
                    );
                }
                let hs = headings(&d);
                let levels: Vec<(u8, String)> =
                    hs.iter().map(|(l, _, t)| (*l, t.clone())).collect();
                assert_eq!(
                    levels, model_heads,
                    "{what} {kind}: heading levels and text"
                );
                for (_, label, text) in &hs {
                    // 보고서 numbers every heading (1. 가. 1)); 기본 numbers none
                    assert_eq!(
                        !label.is_empty(),
                        form == Form::Report,
                        "{what} {kind}: heading {text:?} number {label:?}"
                    );
                }
                let t = d
                    .blocks
                    .iter()
                    .filter(|b| matches!(b, doctext::Block::Table(_)))
                    .count();
                assert!(
                    t >= model_tables,
                    "{what} {kind}: {t} tables, the model has {model_tables} at the top"
                );
                seen.push(hs);
                files += 1;
                lines += got.len();
                heads += levels.len();
                tables += t;
            }
            assert_eq!(
                seen[0], seen[1],
                "{what}: Word and Hangul number the headings alike"
            );
        }
    }
    println!(
        "aidoc doctext: {files} files (.docx and .hwpx) read by doctext = the clean text ({lines} lines with list numbers), \
         {heads} headings at the model's levels and numbered alike in Word and Hangul, {tables} tables"
    );
}
