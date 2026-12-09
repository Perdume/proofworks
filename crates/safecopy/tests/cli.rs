//! The `safecopy` command line (CLI.md): check, pdf, exit codes, JSON lines
//! that carry places and kinds but never the hidden text.
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_safecopy"))
}
fn data(p: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(p).to_string_lossy().into_owned()
}
fn run(args: &[&str]) -> (i32, String, String) {
    let o = bin().args(args).stdin(Stdio::null()).output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn check_photos_and_pdfs() {
    let (c, out, _) = run(&["check", "--json", &data("photo/card-photo.jpg"), &data("photo/ok-opaque.jpg")]);
    assert_eq!(c, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].contains("\"ok\":false") && lines[0].contains("safecopy/gps") && lines[0].contains("safecopy/thumbnail"),
        "{}",
        lines[0]
    );
    assert!(lines[1].contains("\"ok\":true,\"findings\":[]"), "{}", lines[1]);
    let (c, out, _) = run(&["check", &data("photo/ok-opaque.jpg")]);
    assert_eq!((c, out.ends_with("nothing left behind\n")), (0, true));
    let (c, out, _) = run(&["check", "--json", &data("photo/trap-png-trailer.png")]);
    assert_eq!(c, 1);
    assert!(out.contains("safecopy/trailer") && out.contains("35417 bytes"), "{out}");

    for (f, kind) in [
        ("trap-black-box", "covered-text"),
        ("trap-ocr-layer", "invisible-text"),
        ("trap-incremental", "old-revision"),
        ("trap-redact-annot", "unapplied-redact"),
    ] {
        let (c, out, _) = run(&["check", "--json", &data(&format!("pdf/{f}.pdf"))]);
        assert_eq!(c, 1, "{f}");
        assert!(out.contains(&format!("safecopy/{kind}")), "{f}: {out}");
        assert!(!out.contains("1234567") && !out.contains("GILDONG"), "{f}: the hidden text is printed");
        assert_eq!(out.matches("\"ok\":").count(), 1, "{f}: {out}");
        assert!(out.contains("\"revisions\":") && out.contains("\"pages\":[{\"media\":"), "{f}: {out}");
    }
    let (_, out, _) = run(&["check", &data("pdf/trap-libreoffice-shape.pdf")]);
    assert!(out.contains("high: page 1: 12 glyphs under an opaque cover") && out.contains("주민등록번호 모양"), "{out}");
    let (c, out, _) = run(&["check", "--json", &data("pdf/ok-text-removed.pdf"), &data("pdf/ok-highlight.pdf")]);
    assert_eq!(c, 0, "{out}");
    // one path per line of standard input
    let mut ch = bin().args(["check", "--json"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    use std::io::Write;
    ch.stdin
        .take()
        .unwrap()
        .write_all(format!("{}\r\n\n{}\n", data("pdf/ok-highlight.pdf"), data("photo/ok-opaque.jpg")).as_bytes())
        .unwrap();
    let o = ch.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(String::from_utf8(o.stdout).unwrap().lines().count(), 2);
}

#[test]
fn pdf_writes_a_copy_and_a_locked_copy() {
    let dir = std::env::temp_dir().join(format!("safecopy-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("copy.pdf");
    let (c, _, err) = run(&["pdf", &data("photo/ok-opaque.jpg"), out.to_str().unwrap()]);
    assert_eq!(c, 0, "{err}");
    let pdf = std::fs::read(&out).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let (c, o, _) = run(&["check", out.to_str().unwrap()]);
    assert_eq!(c, 0, "{o}");

    let pw = dir.join("pw.txt");
    std::fs::write(&pw, "s3cret 암호\nignored\n").unwrap();
    let locked = dir.join("locked.pdf");
    let (c, _, err) = run(&[
        "pdf",
        "--width-mm",
        "125",
        "--margin-mm",
        "0",
        "--password-file",
        pw.to_str().unwrap(),
        &data("photo/ok-opaque.jpg"),
        locked.to_str().unwrap(),
    ]);
    assert_eq!(c, 0, "{err}");
    let l = std::fs::read(&locked).unwrap();
    assert_eq!(safecopy::pdfout::embedded_jpeg(&l, Some("s3cret 암호")).unwrap(), std::fs::read(data("photo/ok-opaque.jpg")).unwrap());
    assert!(safecopy::pdfout::embedded_jpeg(&l, Some("s3cret")).is_err());
    // two runs, two different files (fresh randomness)
    let again = dir.join("again.pdf");
    run(&["pdf", "--password-file", pw.to_str().unwrap(), &data("photo/ok-opaque.jpg"), again.to_str().unwrap()]);
    assert_ne!(std::fs::read(&again).unwrap(), l);
    // a locked PDF cannot be checked: one JSON line, exit 1
    let (c, o, _) = run(&["check", "--json", locked.to_str().unwrap()]);
    assert_eq!(c, 1);
    assert!(o.contains("\"ok\":false") && o.contains("\"error\":\"encrypted\""), "{o}");
    // to standard output
    let o = bin().args(["pdf", &data("photo/ok-opaque.jpg"), "-"]).output().unwrap();
    assert!(o.status.success() && o.stdout.starts_with(b"%PDF-"));
    // not a picture: exit 1
    let (c, _, err) = run(&["pdf", &data("photo/photos.tsv"), dir.join("x.pdf").to_str().unwrap()]);
    assert_eq!(c, 1, "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn usage_errors() {
    for args in [
        &["frobnicate"][..],
        &["--no-such-option"],
        &["check", "--frob", "x"],
        &["pdf", "only-one"],
        &["pdf", "--width-mm"],
        &["pdf", "--width-mm", "wide", "a", "b"],
        &["pdf", "--width-mm", "0", "a", "b"],
    ] {
        let (c, _, err) = run(args);
        assert_eq!(c, 2, "{args:?}");
        assert!(err.starts_with("safecopy: ") && err.contains("Try 'safecopy --help'."), "{args:?}: {err}");
    }
    let (c, _, err) = run(&["check", "/no/such/file"]);
    assert_eq!(c, 2);
    assert!(err.starts_with("safecopy: /no/such/file: "), "{err}");
    let (c, out, _) = run(&["--help"]);
    assert_eq!(c, 0);
    assert!(out.starts_with("safecopy: 신분증 사본 안전하게") && out.contains("exit status:"));
    let (c, out, _) = run(&["check", "--version"]);
    assert_eq!((c, out.as_str()), (0, concat!("safecopy ", env!("CARGO_PKG_VERSION"), "\n")));
}
