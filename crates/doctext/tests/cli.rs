//! The command line tool: plain and JSON output, options, old formats, exit codes.

mod common;

use common::{Json, data_dir, parse};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_doctext"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("doctext-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> Output {
    bin().args(args).stdin(Stdio::null()).output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn data(name: &str) -> String {
    data_dir().join(name).to_string_lossy().into_owned()
}

#[test]
fn plain_and_json() {
    let o = run(&[&data("hand-word.docx")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let text = stdout(&o);
    assert!(
        text.starts_with("[머리말] 머리글\n[머리말 첫 쪽] 첫 쪽 머리글\n[꼬리말] 바닥글 1쪽\n제1조 목적\n"),
        "{text}"
    );
    assert!(text.contains("\n1. 첫째\n가. 가 항목\n"), "{text}");
    assert!(text.contains("갑은 60일 안에 지급한다.\n"), "{text}");

    let o = run(&["--revisions", "reject", "--no-headers", "--no-notes", &data("hand-word.docx")]);
    let text = stdout(&o);
    assert!(
        text.contains("갑은 30일 안에 지급한다.\n") && !text.contains("[머리말]") && !text.contains("[각주"),
        "{text}"
    );

    // JSON lines: one object per input, equal to the fixture
    let o = run(&["--json", "--revisions", "show", &data("hand-open.odt"), &data("hx-00.hwpx")]);
    assert_eq!(o.status.code(), Some(0));
    let lines: Vec<String> = stdout(&o).lines().map(String::from).collect();
    assert_eq!(lines.len(), 2);
    let Json::Obj(mut first) = parse(&lines[0]) else { panic!() };
    assert_eq!(first.remove("input"), Some(Json::Str(data("hand-open.odt"))));
    assert_eq!(first.remove("ok"), Some(Json::Bool(true)));
    assert_eq!(first.remove("kind"), Some(Json::Str("odt".into())));
    let want = parse(&std::fs::read_to_string(data("hand-open.odt.show.json")).unwrap());
    assert_eq!(Json::Obj(first), want);

    // several plain inputs get headers
    let o = run(&[&data("lo-00.odt"), &data("lo-00.docx")]);
    let text = stdout(&o);
    assert!(text.starts_with(&format!("==> {} <==\n", data("lo-00.odt"))), "{text}");
    assert!(text.contains(&format!("==> {} <==\n", data("lo-00.docx"))));
}

#[test]
fn text_files_and_stdin() {
    let d = tmp("txt");
    let f = d.join("memo.txt");
    std::fs::write(&f, "\u{feff}첫 줄\r\n\r\n셋째 줄").unwrap();
    let o = run(&[f.to_str().unwrap()]);
    assert_eq!(stdout(&o), "첫 줄\n\n셋째 줄\n");

    let mut child = bin().arg("--json").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all("가\n나\n".as_bytes()).unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let Json::Obj(v) = parse(stdout(&o).trim_end()) else { panic!() };
    assert_eq!(v["input"], Json::Str("(stdin)".into()));
    assert_eq!(v["kind"], Json::Str("txt".into()));
    let Json::Arr(blocks) = &v["blocks"] else { panic!() };
    assert_eq!(blocks.len(), 2);

    // a single XML part given with --kind
    let x = d.join("content.xml");
    std::fs::write(&x, r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:h>제목</text:h></office:text></office:body></office:document-content>"#).unwrap();
    assert_eq!(stdout(&run(&["--kind", "odt", x.to_str().unwrap()])), "제목\n");
    let o = run(&[x.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1), "an XML file without --kind is not read as text");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn old_formats_and_packages_are_refused() {
    let d = tmp("old");
    let mut hwp = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    hwp.resize(512, 0);
    hwp.extend("FileHeader\0\0BodyText".encode_utf16().flat_map(|u| u.to_le_bytes()));
    std::fs::write(d.join("보고서.hwp"), &hwp).unwrap();
    std::fs::write(d.join("packed.docx"), b"PK\x03\x04\x14\0\0\0\0\0").unwrap();
    let hwp_path = d.join("보고서.hwp").to_string_lossy().into_owned();
    let zip_path = d.join("packed.docx").to_string_lossy().into_owned();

    let o = run(&[&hwp_path]);
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8(o.stderr).unwrap();
    assert!(err.contains("옛 한글 파일(.hwp)") && err.contains("HWPX(*.hwpx)"), "{err}");

    // a real Word 97 file (saved by LibreOffice)
    let o = run(&[&data("old-word.doc")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("Word 문서(*.docx)"));

    let o = run(&[&zip_path]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("unzip"));

    let o = run(&["--sniff", "--json", &hwp_path, &data("old-word.doc"), &data("hand-hangul.hwpx"), &zip_path]);
    assert_eq!(o.status.code(), Some(1));
    let rows: Vec<Json> = stdout(&o).lines().map(parse).collect();
    let field = |i: usize, k: &str| {
        let Json::Obj(m) = &rows[i] else { panic!() };
        m.get(k).cloned()
    };
    assert_eq!(field(0, "format"), Some(Json::Str("hwp5".into())));
    assert_eq!(field(0, "ok"), Some(Json::Bool(false)));
    assert_eq!(field(1, "format"), Some(Json::Str("doc".into())));
    assert_eq!(field(2, "kind"), Some(Json::Str("hwpx".into())));
    assert_eq!(field(2, "ok"), Some(Json::Bool(true)));
    assert_eq!(field(3, "format"), Some(Json::Str("zip".into())));
    assert_eq!(field(3, "ok"), Some(Json::Bool(true)));

    // one bad input does not stop the others
    let o = run(&[&hwp_path, &data("lo-01.odt")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stdout(&o).contains(&format!("==> {} <==", data("lo-01.odt"))));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn broken_and_usage() {
    let d = tmp("broken");
    std::fs::create_dir_all(d.join("word")).unwrap();
    std::fs::write(d.join("word/document.xml"), "<w:document><w:body>").unwrap();
    let o = run(&["--json", d.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let Json::Obj(v) = parse(stdout(&o).trim_end()) else { panic!() };
    assert_eq!(v["ok"], Json::Bool(false));
    let Json::Str(e) = &v["error"] else { panic!() };
    assert!(e.starts_with("word/document.xml: not well-formed XML"), "{e}");

    let empty = tmp("emptydir");
    std::fs::write(empty.join("a.png"), b"x").unwrap();
    std::fs::write(empty.join("b.png"), b"y").unwrap();
    assert_eq!(run(&[empty.to_str().unwrap()]).status.code(), Some(1));

    for args in [&["--revisions", "maybe", "x"][..], &["--kind", "pdf", "x"], &["--bogus", "x"], &["--kind"]] {
        let o = run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
    }
    assert_eq!(run(&["/nonexistent/file.docx"]).status.code(), Some(2));
    let h = run(&["--help"]);
    assert_eq!(h.status.code(), Some(0));
    assert!(stdout(&h).contains("usage:"));
    let v = run(&["-V"]);
    assert_eq!(stdout(&v).trim(), format!("doctext {}", env!("CARGO_PKG_VERSION")));
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::remove_dir_all(&empty);
    println!("cli: plain, JSON lines, stdin, --kind, old .hwp/.doc refused with a message, exit codes 0/1/2");
}
