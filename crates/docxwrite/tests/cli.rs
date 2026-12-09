//! The command line tool: build, batch, parts, demo, outline, exit codes.

use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_docxwrite"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("docxwrite-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

#[test]
fn build_outline_parts_batch_demo() {
    let d = tmp("all");
    let out = d.join("demo.docx");
    let st = bin().args(["build", "--preset", "report"]).arg(data("demo.json")).arg(&out).status().unwrap();
    assert!(st.success());
    let bytes = std::fs::read(&out).unwrap();
    let parts = docxwrite::zip::read_stored(&bytes).unwrap();
    assert_eq!(parts, docxwrite::write(&docxwrite::demo::demo(), &docxwrite::Options::report()));

    // demo writes the same file
    let out2 = d.join("demo2.docx");
    assert!(bin().args(["demo", "--preset", "report"]).arg(&out2).status().unwrap().success());
    assert_eq!(std::fs::read(&out2).unwrap(), bytes);

    // outline: rule check clean, the outline printed
    let o = bin().arg("outline").arg(&out).output().unwrap();
    assert!(o.status.success());
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(!text.contains("rule:"));
    assert!(text.contains("Heading(1) @0\t2027학년도 체육대회 운영 계획"));
    assert!(text.contains("[쪽] Heading(1)"));

    // parts: files and their order
    let pd = d.join("parts");
    assert!(bin().arg("parts").arg(data("demo.json")).arg(&pd).status().unwrap().success());
    let order = std::fs::read_to_string(pd.join("ORDER")).unwrap();
    assert_eq!(order.lines().collect::<Vec<_>>(), docxwrite::PART_NAMES);
    assert!(pd.join("word/document.xml").exists());

    // batch with options
    let bd = d.join("batch");
    std::fs::create_dir_all(&bd).unwrap();
    std::fs::copy(data("demo.json"), bd.join("a.json")).unwrap();
    std::fs::write(bd.join("b.json"), r#"[{"type":"paragraph","content":[{"text":"x","link":"https://e.com"}]}]"#)
        .unwrap();
    let st = bin().args(["batch", "--arabic", "--no-link-urls", "--title", "제목"]).arg(&bd).status().unwrap();
    assert!(st.success());
    let b = docxwrite::zip::read_stored(&std::fs::read(bd.join("b.docx")).unwrap()).unwrap();
    let doc = String::from_utf8(b[2].data.clone()).unwrap();
    assert!(!doc.contains("(https://e.com)"));
    let core = String::from_utf8(b[7].data.clone()).unwrap();
    assert!(core.contains("<dc:title>제목</dc:title>") && !core.contains("creator"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn exit_codes() {
    let d = tmp("codes");
    // usage and I/O errors: 2
    assert_eq!(bin().status().unwrap().code(), Some(2));
    assert_eq!(bin().args(["build", "--preset", "fancy", "a", "b"]).status().unwrap().code(), Some(2));
    assert_eq!(bin().args(["build", "/nonexistent.json", "x.docx"]).status().unwrap().code(), Some(2));
    std::fs::write(d.join("bad.json"), "{\"blocks\": [").unwrap();
    assert_eq!(bin().arg("build").arg(d.join("bad.json")).arg(d.join("o.docx")).status().unwrap().code(), Some(2));
    // a package that breaks a rule: 1
    let mut parts = docxwrite::write(&docxwrite::demo::demo(), &docxwrite::Options::basic());
    parts.retain(|p| p.name != "word/styles.xml");
    let f = d.join("broken.docx");
    std::fs::write(&f, docxwrite::zip::stored_zip(&parts)).unwrap();
    let o = bin().arg("outline").arg(&f).output().unwrap();
    assert!(o.status.code() == Some(1) || o.status.code() == Some(2));
    assert!(String::from_utf8_lossy(&o.stdout).contains("rule:") || !o.stderr.is_empty());
    let _ = std::fs::remove_dir_all(&d);
    println!("cli: build, batch, parts, demo, outline and exit codes");
}
