//! The command line: text, lines, tables, info, paint (read by maskcheck),
//! standard input, refusals and exit codes.
mod common;
use common::*;
use pdftext::{Options, plain};
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pdftext"))
}

fn out(args: &[&str]) -> (i32, String) {
    let o = bin().args(args).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
    )
}

fn path(name: &str) -> String {
    data(&format!("{name}.dump")).to_string_lossy().into_owned()
}

#[test]
fn text_is_the_library_text() {
    for f in ["lo_doc", "rl_bank", "cmaps", "overprint"] {
        let (rc, s) = out(&["text", &path(f)]);
        assert_eq!(rc, 0);
        assert_eq!(s, plain(&run(&pages(f), &Options::default())), "{f}");
    }
    // standard input
    let mut c = bin()
        .args(["text", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(&read("rotated.dump"))
        .unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success());
    assert!(
        String::from_utf8(o.stdout)
            .unwrap()
            .starts_with("First line as shown\n")
    );
    println!("cli: text equals the library's plain text, - reads standard input");
}

#[test]
fn json_reports() {
    let (rc, s) = out(&["info", "--json", &path("cmaps"), &path("scanned")]);
    assert_eq!(rc, 0);
    let l: Vec<&str> = s.lines().collect();
    assert_eq!(l.len(), 2);
    assert!(l[0].contains("\"rule\":\"pdftext/unmapped\"") && l[0].contains("\"count\":4"));
    assert!(l[1].contains("\"rule\":\"pdftext/scanned\"") && l[1].contains("\"pages\":[1,2]"));
    assert_eq!(l[1].matches("\"images\":1,\"image_cover\":1,").count(), 2);
    let (_, s) = out(&["lines", "--json", &path("rotated")]);
    assert!(s.contains("\"text\":\"First line as shown\",\"dir\":90"));
    let (_, s) = out(&["tables", "--json", &path("lo_merged")]);
    assert!(s.contains("{\"text\":\"구분\",\"rows\":2,\"cols\":1},{\"text\":\"2026년 상반기\",\"rows\":1,\"cols\":3}"));
    let (_, s) = out(&["tables", &path("lo_merged")]);
    assert!(s.starts_with(
        "# page 1 lattice table, 8 rows\n구분 [2x1]\t2026년 상반기 [1x3]\t<\t<\t비고 [2x1]\n"
    ));
    println!("cli: info, lines and tables --json; merged cells marked in the tab-separated form");
}

#[test]
fn refusals() {
    let dir = std::env::temp_dir().join(format!("pdftext-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("x.pdf");
    std::fs::write(&bad, b"%PDF-1.7\n").unwrap();
    let bad = bad.to_string_lossy().into_owned();
    let (rc, _) = out(&["text", &bad]);
    assert_eq!(rc, 1);
    let (rc, s) = out(&["info", "--json", &bad]);
    assert_eq!(rc, 1);
    assert!(s.contains("\"ok\":false") && s.contains("\"error\""));
    let (rc, _) = out(&["text", "/no/such/file.dump"]);
    assert_eq!(rc, 2);
    let (rc, _) = out(&["frobnicate"]);
    assert_eq!(rc, 2);
    let (rc, s) = out(&["--help"]);
    assert_eq!(rc, 0);
    assert!(s.starts_with("pdftext: "));
    let _ = std::fs::remove_dir_all(&dir);
    println!("cli: not a dump -> 1, I/O and usage errors -> 2");
}

/// `pdftext paint` writes the paint log maskcheck reads.
#[test]
fn paint_json_reads_in_maskcheck() {
    for f in [
        "trap-black-box",
        "trap-libreoffice-shape",
        "ok-highlight",
        "scanned",
    ] {
        let (rc, s) = out(&["paint", &path(f)]);
        assert_eq!(rc, 0);
        let doc = maskcheck::paint_doc_from_json(&s).unwrap_or_else(|e| panic!("{f}: {e:?}"));
        let lib = run(
            &pages(f),
            &Options {
                paint_log: true,
                ..Options::default()
            },
        );
        assert_eq!(doc.pages.len(), lib.len());
        for (d, l) in doc.pages.iter().zip(&lib) {
            assert_eq!(d.log.ops.len(), l.paint.len(), "{f}");
        }
        let found: usize = doc
            .pages
            .iter()
            .map(|p| maskcheck::pdf_page(&p.log, &p.annots, &|_, _| None, p.area).len())
            .sum();
        assert_eq!(found > 0, f.starts_with("trap-"), "{f}");
    }
    println!("cli: paint output read by maskcheck's paint_doc_from_json, covers found");
}
