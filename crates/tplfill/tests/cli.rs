// The command line tool on the corpus: fields, fill, combine, preview, JSON
// and exit codes.
mod common;

use common::*;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tplfill"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tplfill-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn roster(n: usize, extra: &str) -> String {
    let keys = ["이름", "학년", "반", "번호", "보호자", "연락처", "금액", "생일", "주소"];
    let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut s = String::from("\u{feff}");
    s += &keys.join(",");
    s += extra;
    s += "\r\n";
    for i in 0..n {
        let r = person(i);
        let row: Vec<String> = keys.iter().map(|k| q(&r[*k])).collect();
        s += &row.join(",");
        if !extra.is_empty() {
            s += ",x";
        }
        s += "\r\n";
    }
    s
}

#[test]
fn fill_combine_preview_fields() {
    let d = tmp("main");
    let csv = d.join("명단.csv");
    std::fs::write(&csv, roster(40, "")).unwrap();
    let docx = data("word-split.docx");

    let o = bin().args(["fields", &docx]).output().unwrap();
    assert!(o.status.success());
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.starts_with("이름\tbraces\t가정통신문 수신: {{이름}} 학부모님\n"), "{s}");
    assert_eq!(s.lines().count(), 9);

    let out = d.join("out");
    let o = bin()
        .args(["fill", "--name", "{번호}_{이름}", &docx, csv.to_str().unwrap(), out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let files: Vec<_> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 40);
    // names are safe for every system: `<`, `>`, `"` replaced; namesakes numbered
    for f in &files {
        let n = f.file_name().unwrap().to_str().unwrap();
        assert!(!n.contains(['<', '>', '"', '/', '\\']), "{n}");
        let parts = unzip(&std::fs::read(f).unwrap());
        check_xml(&parts, n);
        check_opc(&parts, n);
    }
    let one = out.join("4_O'Neil & _주_003.docx");
    assert!(one.exists(), "{:?}", files);
    let t = text(&unzip(&std::fs::read(&one).unwrap()), tplfill::Kind::Docx);
    assert!(t.contains("O'Neil & <주>003 학부모님"), "{t}");

    let comb = d.join("모두.hwpx");
    let o = bin()
        .args(["combine", &data("hangul-split.hwpx"), csv.to_str().unwrap(), comb.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let z = std::fs::read(&comb).unwrap();
    assert_eq!(&z[30..38], b"mimetype", "mimetype first");
    let parts = unzip(&z);
    check_hwpx(&parts, "cli combine");
    let t = text(&parts, tplfill::Kind::Hwpx);
    assert!(t.contains(&norm(&person(39)["주소"])));

    let o = bin().args(["preview", &docx, csv.to_str().unwrap(), "2"]).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.starts_with("# 1\n가정통신문 수신: 학생000 학부모님\n"), "{s}");
    assert_eq!(s.matches("# ").count(), 2);
    println!("cli: fields, fill (40 files, --name), combine (.hwpx), preview");
}

#[test]
fn reports_and_exit_codes() {
    let d = tmp("codes");
    let csv = d.join("r.csv");
    // a roster without 주소 and 생일, with a column the template does not use
    let mut s = String::from("이름,학년,반,번호,보호자,연락처,금액,비고\n");
    s += "김,1,2,3,박,010,1000,x\n이,1,2,3,,010,2000,y\n";
    std::fs::write(&csv, s).unwrap();
    let docx = data("word-split.docx");
    let o = bin().args(["preview", "--json", &docx, csv.to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let line = String::from_utf8(o.stdout).unwrap();
    assert_eq!(line.lines().count(), 1);
    for want in [
        "\"ok\":false",
        "\"rule\":\"tplfill/missing-column\"",
        "\"key\":\"생일\"",
        "\"key\":\"주소\"",
        "\"rule\":\"tplfill/unused-column\"",
        "\"key\":\"비고\"",
        "\"rule\":\"tplfill/empty-value\"",
        "\"line\":3",
        "{{주소}}",
    ] {
        assert!(line.contains(want), "{want} not in {line}");
    }
    let o = bin().args(["fields", "--json", &docx]).output().unwrap();
    assert!(o.status.success());
    let l = String::from_utf8(o.stdout).unwrap();
    assert!(l.starts_with("{\"input\":") && l.contains("\"ok\":true") && l.contains("\"kind\":\"docx\""), "{l}");

    // not a template: exit 1 (an --json line), missing file: exit 2
    let junk = d.join("junk.docx");
    std::fs::write(&junk, b"PK\x03\x04 not really").unwrap();
    let o = bin().args(["fields", junk.to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let o = bin().args(["fields", "--json", junk.to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stdout).unwrap().contains("\"error\":"));
    let o = bin().args(["fields", d.join("none.docx").to_str().unwrap()]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = bin().args(["fill", &docx]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    // an unpacked template directory works too
    let dir = d.join("unpacked");
    for (n, b) in parts_of("word-merge.docx") {
        let p = dir.join(&n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }
    let o = bin().args(["fields", dir.to_str().unwrap()]).output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8(o.stdout).unwrap().contains("\tmergefield\t"));
    println!("cli: --json report (missing, unused, empty), exit codes 0/1/2, unpacked directory");
}
