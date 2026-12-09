//! The fixed diagnosis corpus: each tests/data/diag/<file> has a reviewed <file>.expect.
//! `UPDATE_EXPECT=1 cargo test -p csvfix --test diag` rewrites them (then review the diff).

use std::fmt::Write as _;
use std::path::Path;

use csvfix::{FileOptions, Settings, Target, analyze, load};

fn render(name: &str, bytes: &[u8]) -> String {
    let mut out = String::new();
    let l = load(name, bytes, &FileOptions::default());
    let d = &l.detection;
    writeln!(
        out,
        "encoding {} (detected {}, {:?}, bom {}, errors {}, first error line {:?})",
        l.encoding.name(),
        d.encoding.name(),
        d.confidence,
        l.bom,
        l.errors,
        l.first_error_line
    )
    .unwrap();
    writeln!(
        out,
        "delimiter {:?} header {} rows {} line ends {:?}",
        l.delimiter as char,
        l.header,
        l.table.rows.len(),
        l.line_ends
    )
    .unwrap();
    writeln!(out, "irregular {:?}", l.table.irregular).unwrap();
    for target in [Target::Xlsx, Target::LegacyCsv] {
        let a = analyze(&l, &Settings { target, preview_rows: 5, ..Settings::default() });
        writeln!(out, "\n[{}]", target.code()).unwrap();
        writeln!(
            out,
            "excel_open {} harmful {} width {} ragged {:?}",
            a.excel_open.code(),
            a.harmful(),
            a.width,
            a.ragged
        )
        .unwrap();
        writeln!(out, "headline {}", a.headline).unwrap();
        for f in &a.facts {
            writeln!(out, "{} {}: {}", f.level.code(), f.code, f.text).unwrap();
            if let Some(e) = &f.example {
                writeln!(out, "    e.g. {e}").unwrap();
            }
        }
        if target == Target::Xlsx {
            for c in &a.columns {
                let changes: Vec<String> = csvfix::excel::Change::ALL
                    .iter()
                    .filter(|&&k| c.changes[k as usize] > 0)
                    .map(|&k| format!("{}={}", k.code(), c.changes[k as usize]))
                    .collect();
                writeln!(
                    out,
                    "col {} {:?}: text={} ({}) {}",
                    c.letter,
                    c.name,
                    c.text,
                    c.reason.code(),
                    changes.join(" ")
                )
                .unwrap();
            }
        }
        for p in &a.preview {
            let marks: Vec<String> = (0..p.cells.len())
                .filter(|&i| p.codes[i].is_some() || p.after[i].is_some())
                .map(|i| {
                    format!(
                        "{}{}:{}{}",
                        ooxml::col_name(i),
                        p.row,
                        p.codes[i].unwrap_or("-"),
                        p.after[i].as_ref().map(|a| format!(" after {a:?}")).unwrap_or_default()
                    )
                })
                .collect();
            if !marks.is_empty() {
                writeln!(out, "preview {}", marks.join(", ")).unwrap();
            }
        }
    }
    out
}

#[test]
fn corpus_matches_reviewed_expectations() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/diag");
    let update = std::env::var_os("UPDATE_EXPECT").is_some();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| !n.ends_with(".expect"))
        .collect();
    names.sort();
    assert!(names.len() >= 15, "corpus has {} files", names.len());
    let mut failed = Vec::new();
    for n in &names {
        let got = render(n, &std::fs::read(dir.join(n)).unwrap());
        let path = dir.join(format!("{n}.expect"));
        if update {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_default();
        if got != want {
            failed.push(format!("--- {n}\n{got}"));
        }
    }
    assert!(failed.is_empty(), "diagnosis differs from the reviewed .expect:\n{}", failed.join("\n"));
}
