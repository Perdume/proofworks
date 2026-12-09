//! The `maskcheck` binary: exit codes, JSON lines, hints, and that no
//! output ever carries the hidden text.
mod common;
use common::*;
use std::process::{Command, Stdio};

fn run(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_maskcheck"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn p(name: &str) -> String {
    data(name).to_string_lossy().into_owned()
}

#[test]
fn cli() {
    let bx = "12,12,204,38";
    // image with a box: 0 only for opaque
    for r in tsv("images.tsv") {
        let (code, out, _) = run(&["image", "--box", bx, &p(&r[0])]);
        assert_eq!(
            code,
            if r[5] == "opaque" { 0 } else { 1 },
            "{}: {out}",
            r[0]
        );
        let (code, out, _) = run(&["image", "--json", &format!("--box={bx}"), &p(&r[0])]);
        assert_eq!(code, if r[5] == "opaque" { 0 } else { 1 });
        let j = json(out.trim());
        assert_eq!(j.get("ok"), &J::Bool(r[5] == "opaque"));
        assert_eq!(j.get("findings").arr().len(), usize::from(r[5] != "opaque"));
    }
    // search mode
    assert_eq!(run(&["image", &p("none.pgm")]).0, 0);
    let (code, out, _) = run(&["image", "--json", &p("mosaic-8.pgm")]);
    assert_eq!(code, 1);
    assert_eq!(
        json(out.trim()).get("findings").arr()[0].get("rule").str(),
        "maskcheck/mosaic"
    );
    // thumbnails
    let tb = "--box=239,117,102,19";
    assert_eq!(
        run(&["thumb", tb, &p("thumb-main.pgm"), &p("thumb-old.pgm")]).0,
        1
    );
    assert_eq!(
        run(&["thumb", tb, &p("thumb-main.pgm"), &p("thumb-new.pgm")]).0,
        0
    );
    let (_, out, _) = run(&[
        "thumb",
        "--json",
        tb,
        &p("thumb-main.pgm"),
        &p("thumb-old.pgm"),
    ]);
    assert_eq!(json(out.trim()).get("input").arr().len(), 2);
    // paint logs
    for r in tsv("pdflogs.tsv") {
        if r[0] == "incremental" || r[0] == "linearized" {
            continue;
        }
        let (code, out, _) = run(&["pdflog", "--json", &p(&format!("{}.json", r[0]))]);
        assert_eq!(code, if r[1] == "-" { 0 } else { 1 }, "{}", r[0]);
        let j = json(out.trim());
        for f in j.get("findings").arr() {
            assert!(f.get("rule").str().starts_with("maskcheck/"));
            assert!(matches!(f.get("tier").str(), "sure" | "check"));
        }
    }
    // revisions: counts and byte ranges only
    let dir = std::env::temp_dir().join(format!("maskcheck-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (old, new) = (dir.join("old.txt"), dir.join("new.txt"));
    std::fs::write(&old, "Name: HONG GILDONG\nRRN: 900101-1234567\n").unwrap();
    std::fs::write(&new, "Name: HONG GILDONG\nRRN: 900101-\n").unwrap();
    let (code, out, err) = run(&[
        "revdiff",
        "--json",
        old.to_str().unwrap(),
        new.to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(!out.contains("1234567"), "{out}");
    let j = json(out.trim());
    assert_eq!(j.get("findings").arr()[0].get("chars").num(), 7.0);
    let (code, out, _) = run(&["revdiff", old.to_str().unwrap(), new.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        !out.contains("1234567") && out.contains("7 characters"),
        "{out}"
    );
    assert_eq!(
        run(&["revdiff", new.to_str().unwrap(), new.to_str().unwrap()]).0,
        0
    );
    // refusals and errors
    let junk = dir.join("photo.jpg");
    std::fs::write(&junk, b"\xff\xd8\xff\xe0 not a pgm").unwrap();
    let (code, _, err) = run(&["image", junk.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(err.contains("convert photo.jpg photo.pgm"), "{err}");
    let (code, out, _) = run(&["image", "--json", junk.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(json(out.trim()).get("error").str().contains("PGM"));
    assert_eq!(run(&["image", "/no/such/file.pgm"]).0, 2);
    let (code, out, _) = run(&["pdflog", "--json", "/no/such/file.json"]);
    assert_eq!((code, json(out.trim()).get("ok")), (1, &J::Bool(false)));
    assert_eq!(run(&["image", "--box", "1,2,3", &p("none.pgm")]).0, 2);
    assert_eq!(run(&["image", "--box", "1,2,0,4", &p("none.pgm")]).0, 2);
    assert_eq!(run(&["image", "--nope", &p("none.pgm")]).0, 2);
    assert_eq!(
        run(&["thumb", &p("thumb-main.pgm"), &p("thumb-old.pgm")]).0,
        2
    );
    assert_eq!(run(&["frobnicate"]).0, 2);
    assert_eq!(run(&[]).0, 2);
    let (code, out, _) = run(&["--help"]);
    assert!(code == 0 && out.contains("usage:") && out.contains("exit status"));
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "cli: image (box and search), thumb, pdflog, revdiff exit codes and JSON; refusals; no hidden text printed"
    );
}
