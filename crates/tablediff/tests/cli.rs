//! The command line tool.
use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_tablediff")).args(args).output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablediff-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(name: &str, text: &[u8]) -> String {
    let p = dir().join(name);
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().to_string()
}

#[test]
fn diff_keys_align_merge() {
    let a = write("old.csv", "\u{FEFF}사번,이름,부서\r\nE1,김,인사\r\nE2,\"이, 영\",재무\r\nE3,박,영업\r\n".as_bytes());
    let b =
        write("new.csv", "이름,사번,부서,비고\nE1 김,E1,인사,\n박,E3,개발,\"두 줄\n메모\"\n정,E4,개발,\n".as_bytes());
    let (code, out, err) = run(&["diff", &a, &b, "--key", "사번"]);
    assert_eq!(code, 1, "{err}");
    assert!(out.contains("columns: + 비고"), "{out}");
    assert!(out.contains("rows: 3 -> 3 | added 1 | removed 1 | changed 2 rows (2 cells) | moved 0"), "{out}");
    assert!(out.contains("- old line 3: E2,\"이, 영\",재무"), "{out}");
    assert!(out.contains("+ new line 4: 정,E4,개발,"), "{out}");
    assert!(out.contains("~ line 4 -> 3 [E3] 부서: \"영업\" -> \"개발\""), "{out}");
    let (code, out, _) = run(&["diff", &a, &b, "--key", "#1", "--json"]);
    assert_eq!(code, 1);
    assert!(
        out.starts_with(&format!("{{\"input\":[{a:?},{b:?}],\"ok\":false,\"findings\":[{{\"rule\":\"tablediff/columns-added\""))
            && out.contains(
                ",\"summary\":{\"rows_a\":3,\"rows_b\":3,\"added_rows\":1,\"removed_rows\":1,\"changed_rows\":2"
            ),
        "{out}"
    );
    let (code, out, _) = run(&["diff", &a, &a]);
    assert_eq!(code, 0);
    assert!(out.contains("rows: 3 -> 3 | added 0 | removed 0 | changed 0 rows (0 cells) | moved 0"), "{out}");
    let (code, out, _) = run(&["diff", &a, &b, "--key", "auto", "--summary"]);
    assert_eq!(code, 1);
    assert!(out.contains("key: 사번"), "{out}");
    let (_, out, _) = run(&["keys", &a, &b]);
    assert!(out.starts_with("#1 사번: unique 100.0%, blank 0.0%, perfect, id-like name, overlap 50.0%"), "{out}");
    let (_, out, _) = run(&["align", &a, &b]);
    assert!(out.contains("비고: - | 4"), "{out}");
    let c = write("c.tsv", "부서\t이름\t사번\n인사\t김\tE1\n합계\t\t\n".as_bytes());
    let merged = dir().join("all.csv");
    let (code, _, err) = run(&[
        "merge",
        &a,
        &b,
        &c,
        "--source-col",
        "출처",
        "--dedupe",
        "exact",
        "--skip-total",
        "-o",
        merged.to_str().unwrap(),
        "--bom",
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("merged 3 files: 6 rows, 5 columns; 1 duplicates and 1 skipped rows left out"), "{err}");
    let text = std::fs::read_to_string(&merged).unwrap();
    assert!(text.starts_with("\u{FEFF}출처,사번,이름,부서,비고\r\n"), "{text}");
    assert!(text.contains(",E3,박,개발,\"두 줄\n메모\"\r\n"), "{text}");
}

#[test]
fn trouble() {
    let cp949 = write("cp949.csv", &[0xC7, 0xD1, 0xB1, 0xDB, b'\n']);
    let (code, _, err) = run(&["keys", &cp949]);
    assert_eq!(code, 2);
    assert!(err.contains("not UTF-8"), "{err}");
    let a = write("t.csv", b"k,v\n1,a\n");
    let (code, _, err) = run(&["diff", &a, &a, "--key", "nope"]);
    assert_eq!(code, 2);
    assert!(err.contains("--key nope: no such header"), "{err}");
    let (code, _, err) = run(&["frobnicate"]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown command") && err.contains("usage:"), "{err}");
    let (code, out, _) = run(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("tablediff diff OLD NEW"));
}
