//! The command line with named options gives the generator's table.

use std::process::Command;

fn data(s: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(s)
}

fn inputs(s: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(data(s).join("in")).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v
}

fn run(args: &[&str], files: &[std::path::PathBuf]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_sheetmerge")).args(args).args(files).output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn named_options_merge_like_the_page() {
    let want = |s: &str| std::fs::read_to_string(data(s).join("expect.tsv")).unwrap();
    let (code, out, _) = run(&["merge", "--join", "연락처=전화번호", "--tsv"], &inputs("branches"));
    assert_eq!((code, out), (0, want("branches")));
    let (_, out, _) = run(&["merge", "--sheets", "all", "--tsv"], &inputs("months"));
    assert_eq!(out, want("months"));
    let (_, out, _) = run(&["merge", "--sheets", "same", "--source-col", "파일", "--tsv"], &inputs("same-sheet"));
    assert_eq!(out, want("same-sheet"));
    let (_, out, _) = run(&["merge", "--join-suggested", "--dedupe", "--no-source", "--tsv"], &inputs("dupes"));
    assert_eq!(out, want("dupes"));
}

#[test]
fn plan_and_errors() {
    let (code, out, _) = run(&["plan"], &inputs("branches"));
    assert_eq!(code, 0);
    assert!(
        out.contains("합칠 표 4개") && out.contains("연락처 = 전화번호") && out.contains("2-부산.xlsx — 머리글 3행"),
        "{out}"
    );
    let (code, _, err) = run(&["merge", "--drop", "없는열"], &inputs("branches"));
    assert_eq!(code, 2);
    assert!(err.contains("no column"), "{err}");
    let (code, _, _) = run(&["merge", "--bogus"], &inputs("branches"));
    assert_eq!(code, 2);
    // an unreadable file is reported and the rest merged, exit 1
    let dir = std::env::temp_dir().join(format!("sheetmerge-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let xls = dir.join("old.xls");
    std::fs::write(&xls, [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]).unwrap();
    let mut files = inputs("dupes");
    files.push(xls);
    let (code, out, err) = run(&["merge", "--tsv"], &files);
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(code, 1);
    assert!(err.contains("옛 엑셀 형식"), "{err}");
    assert!(out.lines().count() > 3);
}
