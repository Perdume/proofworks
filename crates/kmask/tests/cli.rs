//! The `kmask` command: any encoding in, UTF-8 out, the table file written,
//! continued and used by `restore`.
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_kmask")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/kmask/tests/fixtures").join(name)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kmask-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn run(args: &[&str]) -> (bool, String, String) {
    let o = Command::new(bin()).args(args).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn cp949_csv_masks_to_utf8_with_bom_and_restores() {
    let out = tmp("customers.csv");
    let table = tmp("customers.table.txt");
    let _ = std::fs::remove_file(&table);
    let src = fixture("customers.cp949.csv");
    let (ok, _, err) = run(&["mask", src.to_str().unwrap(), "-o", out.to_str().unwrap(), "--table", table.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(err.contains("cp949로 읽었어요"), "{err}");
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[..3], b"\xEF\xBB\xBF", "Excel needs the BOM");
    let text = std::str::from_utf8(&bytes[3..]).unwrap();
    assert!(text.contains("[이름_1],[전화번호_1],[주민번호_1]"), "{text}");
    assert!(!text.contains("850315"), "{text}");

    let back = tmp("customers.back.csv");
    let (ok, _, err) = run(&["restore", out.to_str().unwrap(), "--table", table.to_str().unwrap(), "-o", back.to_str().unwrap()]);
    assert!(ok, "{err}");
    let original = std::fs::read(&src).unwrap();
    let restored = std::fs::read_to_string(&back).unwrap();
    // restore reads the BOM-marked UTF-8 file and writes the text back
    assert_eq!(restored.trim_start_matches('\u{feff}'), decode_cp949_fixture(&original));
}

/// The fixture decoded by the engine itself (hanenc), for comparison.
fn decode_cp949_fixture(b: &[u8]) -> String {
    kmask::read_text(b).text
}

#[test]
fn an_existing_table_is_continued() {
    let table = tmp("shared.table.txt");
    let _ = std::fs::remove_file(&table);
    let a = tmp("a.txt");
    let b = tmp("b.txt");
    std::fs::write(&a, "고객 홍길동님 010-1234-5678\n").unwrap();
    std::fs::write(&b, "고객 김철수님 010-9999-0000, 담당 홍길동 과장\n").unwrap();
    let (ok, ma, err) = run(&[a.to_str().unwrap(), "--table", table.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert_eq!(ma, "고객 [이름_1]님 [전화번호_1]\n");
    let (ok, mb, err) = run(&[b.to_str().unwrap(), "--table", table.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(err.contains("이어 썼어요"), "{err}");
    assert_eq!(mb, "고객 [이름_2]님 [전화번호_2], 담당 [이름_1] 과장\n");
    // one table restores answers about either text
    let reply = tmp("reply.txt");
    std::fs::write(&reply, "[이름_1]님과 [이름 2]님께 [전화번호_2]로 연락").unwrap();
    let (ok, r, err) = run(&["restore", reply.to_str().unwrap(), "--table", table.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert_eq!(r, "홍길동님과 김철수님께 010-9999-0000로 연락");
}

#[test]
fn a_file_that_is_not_a_table_is_refused() {
    let table = tmp("not-a-table.txt");
    std::fs::write(&table, "hello\n").unwrap();
    let a = tmp("c.txt");
    std::fs::write(&a, "고객 홍길동님\n").unwrap();
    let (ok, _, err) = run(&[a.to_str().unwrap(), "--table", table.to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("대응표 파일이 아니에요"), "{err}");
    assert_eq!(std::fs::read_to_string(&table).unwrap(), "hello\n", "left as it was");
}

#[test]
fn utf16_and_partial_style() {
    let src = fixture("contacts.utf16.tsv");
    let (ok, out, err) = run(&[src.to_str().unwrap(), "--style", "partial"]);
    assert!(ok, "{err}");
    assert!(err.contains("utf-16le로 읽었어요"), "{err}");
    assert!(out.starts_with('\u{feff}'));
    assert!(out.contains("한*민\t010-****-8888"), "{out}");
}

#[test]
fn scan_json_and_errors() {
    let src = fixture("memo.txt");
    let (ok, out, _) = run(&["scan", src.to_str().unwrap(), "--json"]);
    assert!(!ok, "scan exits 1 when it finds personal data");
    // one JSON line for the file, its findings inside (CLI.md)
    let lines: Vec<_> = out.lines().map(|l| kmask::json::parse(l).unwrap()).collect();
    assert_eq!(lines.len(), 1, "{out}");
    assert_eq!(lines[0].get("input").and_then(|k| k.as_str()), src.to_str());
    let found = lines[0].get("findings").and_then(|f| f.as_arr()).unwrap();
    assert!(found.len() >= 14, "{out}");
    assert!(found.iter().any(|j| j.get("kind").and_then(|k| k.as_str()) == Some("rrn")));
    assert!(found.iter().all(|j| j.get("rule").and_then(|k| k.as_str()).is_some_and(|r| r.starts_with("kmask/"))));
    let (ok, _, err) = run(&["restore", src.to_str().unwrap()]);
    assert!(!ok && err.contains("--table"), "{err}");
    let (ok, _, err) = run(&["nope.txt"]);
    assert!(!ok && err.contains("nope.txt"), "{err}");
    let (ok, out, _) = run(&["--help"]);
    assert!(ok && out.contains("kmask restore"));
}
