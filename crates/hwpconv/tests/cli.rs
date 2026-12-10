//! The command line: every command on the fixture equals the library's output,
//! files, folders and zips, standard input, JSON Lines, and the exit codes of
//! CLI.md (3 for locked documents, as hwp5read).
mod common;
use common::*;
use docxwrite::json::{Value, parse};
use hwpconv::{Format, convert, open};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hwpconv"))
}

fn run(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut c = bin();
    c.current_dir(dir)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = c.spawn().expect("hwpconv runs");
    if let Some(data) = stdin {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(data).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("hwpconv-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn cli() {
    let d = tmp();
    let good = fixture(true);
    std::fs::write(d.join("보도자료.hwp"), &good).unwrap();
    std::fs::write(d.join("배포용.hwp"), fixture_with(1 << 2)).unwrap();
    std::fs::write(d.join("깨짐.hwp"), b"not a document").unwrap();
    let o = open(&good).unwrap();
    let lib = |f: Format| convert(&o, "보도자료", f).0;

    // one file: default names in the current folder, -o path, standard output
    let r = run(&d, &["hwpx", "보도자료.hwp"], None);
    assert_eq!(code(&r), 0, "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(
        std::fs::read(d.join("보도자료.hwpx")).unwrap(),
        lib(Format::Hwpx)
    );
    assert!(String::from_utf8_lossy(&r.stderr).contains("문단 43개"));
    let r = run(&d, &["docx", "보도자료.hwp", "-o", "out.docx"], None);
    assert_eq!(code(&r), 0);
    assert_eq!(
        std::fs::read(d.join("out.docx")).unwrap(),
        lib(Format::Docx)
    );
    let r = run(&d, &["images", "보도자료.hwp"], None);
    assert_eq!(code(&r), 0);
    assert_eq!(
        std::fs::read(d.join("보도자료-그림.zip")).unwrap(),
        lib(Format::Pictures)
    );
    let r = run(&d, &["md", "보도자료.hwp"], None);
    assert_eq!((code(&r), r.stdout.clone()), (0, lib(Format::Markdown)));
    let r = run(&d, &["text", "-"], Some(&good));
    assert_eq!(
        (code(&r), r.stdout.clone()),
        (0, convert(&o, "문서", Format::Text).0)
    );
    let r = run(&d, &["docx", "-o", "-"], Some(&good));
    assert_eq!(
        (code(&r), r.stdout.clone()),
        (0, convert(&o, "문서", Format::Docx).0)
    );
    // Markdown to a file: pictures in 그림/ beside it
    std::fs::create_dir_all(d.join("md")).unwrap();
    let r = run(&d, &["md", "보도자료.hwp", "-o", "md/글.md"], None);
    assert_eq!(code(&r), 0);
    assert_eq!(
        std::fs::read(d.join("md/글.md")).unwrap(),
        lib(Format::Markdown)
    );
    assert_eq!(std::fs::read(d.join("md/그림/BIN0001.png")).unwrap(), PNG);
    assert_eq!(std::fs::read(d.join("md/그림/BIN0002.jpg")).unwrap(), JPEG);

    // several files: one zip (like the page), or each into a folder
    let r = run(
        &d,
        &["docx", "보도자료.hwp", "보도자료.hwp", "-o", "모두.zip"],
        None,
    );
    assert_eq!(code(&r), 0);
    let names: Vec<String> = unzip(&std::fs::read(d.join("모두.zip")).unwrap())
        .into_iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(names, ["보도자료.docx", "보도자료 (2).docx"]);
    let r = run(&d, &["hwpx", "보도자료.hwp", "깨짐.hwp"], None);
    assert_eq!(code(&r), 1, "a damaged file among them: 1");
    assert!(d.join("hwpconv-hwpx.zip").exists());
    assert!(String::from_utf8_lossy(&r.stderr).contains("깨짐.hwp: 한글(.hwp) 문서가 아니에요."));
    std::fs::create_dir_all(d.join("폴더")).unwrap();
    let r = run(
        &d,
        &["md", "보도자료.hwp", "배포용.hwp", "-o", "폴더"],
        None,
    );
    assert_eq!(code(&r), 3, "a locked file among them: 3");
    assert_eq!(
        std::fs::read(d.join("폴더/보도자료/보도자료.md")).unwrap(),
        lib(Format::Markdown)
    );
    assert!(d.join("폴더/보도자료/그림/BIN0001.png").exists());

    // report: lines, JSON Lines with findings
    let r = run(&d, &["report", "보도자료.hwp"], None);
    assert_eq!(code(&r), 0);
    let out = String::from_utf8(r.stdout).unwrap();
    assert!(
        out.starts_with("보도자료.hwp (HWP 5.1.1.1, 227 characters)\n  kept    문단 43개"),
        "{out}"
    );
    assert!(out.contains("\n  dropped 수식 1개는 옮기지 못했어요.\n"));
    let r = run(
        &d,
        &["report", "--json", "보도자료.hwp", "배포용.hwp", "깨짐.hwp"],
        None,
    );
    assert_eq!(code(&r), 1);
    assert!(
        r.stderr.is_empty(),
        "--json keeps reasons in the JSON: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    let lines: Vec<Value> = String::from_utf8(r.stdout)
        .unwrap()
        .lines()
        .map(|l| parse(l.as_bytes()).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].get("ok"), Some(&Value::Bool(true)));
    let Some(Value::Array(f)) = lines[0].get("findings") else {
        panic!("findings")
    };
    assert_eq!(f.len(), 6);
    assert_eq!(
        f[0].get("rule"),
        Some(&Value::String("hwpconv/text-box-as-paragraphs".into()))
    );
    assert_eq!(
        lines[1].get("error_kind"),
        Some(&Value::String("distribution".into()))
    );
    assert_eq!(lines[1].get("locked"), Some(&Value::Bool(true)));
    assert_eq!(
        lines[2].get("error_kind"),
        Some(&Value::String("not_hwp".into()))
    );
    let r = run(&d, &["report", "배포용.hwp"], None);
    assert_eq!(code(&r), 3);
    assert!(String::from_utf8_lossy(&r.stderr).contains("배포용 문서"));

    // usage and I/O errors: 2
    for args in [
        &[][..],
        &["frob"],
        &["--frob"],
        &["docx", "--frob", "보도자료.hwp"],
        &["report", "-o", "x", "보도자료.hwp"],
        &["docx", "-o"],
        &["docx", "없는파일.hwp"],
        &["docx", "-", "-"],
    ] {
        let r = run(&d, args, None);
        assert_eq!(
            code(&r),
            2,
            "{args:?}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        assert!(r.stdout.is_empty());
    }
    for flag in ["-h", "--help", "-V", "--version"] {
        let r = run(&d, &[flag], None);
        assert_eq!(code(&r), 0);
        assert!(r.stdout.starts_with(b"hwpconv"));
    }
    let _ = std::fs::remove_dir_all(&d);
    println!(
        "cli: hwpx, docx, md (pictures beside), text, images = library; stdin; zip and folder for several files; report lines and JSON Lines; exit 0/1/2/3"
    );
}
