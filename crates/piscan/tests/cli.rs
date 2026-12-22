//! The command line: folders, exit codes, JSON Lines, the workbook and the
//! locked copy, the same as the library gives.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cases() -> PathBuf {
    root().join("research/piscan/cases")
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("piscan-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_piscan")).args(args).stdin(Stdio::null()).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap()
}

#[test]
fn folder_scan_exit_codes_and_json() {
    let dir = cases();
    let d = dir.to_str().unwrap();
    let o = run(&["scan", "--year", "2026", d]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    assert!(out.contains("[개인정보]") && out.contains("[읽지 못함]") && out.contains("주민등록번호"));
    assert!(out.lines().last().unwrap().starts_with("파일 30개를 살펴봤어요"), "{out}");
    assert!(!out.contains("900101-1234568"), "values are masked");

    let o = run(&["--json", "--year", "2026", d]);
    assert_eq!(o.status.code(), Some(1));
    let lines: Vec<String> = text(&o.stdout).lines().map(str::to_string).collect();
    assert_eq!(lines.len(), 30, "one line per file, the manifest included");
    // each line is the library's line for that file
    let s = piscan::Settings { year: 2026, ..piscan::Settings::default() };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for (line, f) in lines.iter().zip(&files) {
        let name = f.to_str().unwrap();
        let bytes = std::fs::read(f).unwrap();
        let r = piscan::skip_by_name(name, bytes.len() as u64).unwrap_or_else(|| piscan::scan_file(name, &bytes, &s));
        assert_eq!(line, &piscan::out::line(name, &r, piscan::out::FailOn::Check));
    }

    let clean = format!("{d}/25-거래처.csv");
    assert_eq!(run(&[&clean]).status.code(), Some(0));
    let check_only = format!("{d}/07-메모.txt");
    let with_sure = run(&["--fail-on", "sure", &check_only]);
    assert_eq!(with_sure.status.code(), Some(1));
    assert_eq!(run(&["--fail-on", "never", d]).status.code(), Some(0));
    // to-check only: passes with --fail-on sure
    let tmpf = tmp("check-only.txt");
    std::fs::write(&tmpf, "참고 6709222123454 확인\n".as_bytes()).unwrap();
    let t = tmpf.to_str().unwrap();
    let probe = run(&["--json", t]);
    assert!(text(&probe.stdout).contains("\"sure\":0,\"check\":1"), "{}", text(&probe.stdout));
    assert_eq!(probe.status.code(), Some(1));
    assert_eq!(run(&["--fail-on", "sure", t]).status.code(), Some(0));
    // not read: fails even with sure
    assert_eq!(run(&["--fail-on", "sure", &format!("{d}/16-스캔.pdf")]).status.code(), Some(1));
    println!(
        "cli: a folder of {} files gives the library's line for each file; exit 1 for finds and unread documents, --fail-on sure and never",
        lines.len()
    );
}

#[test]
fn usage_and_io_errors() {
    assert_eq!(run(&["--kinds", "name", "x"]).status.code(), Some(2));
    assert_eq!(run(&["--fail-on", "high", "x"]).status.code(), Some(2));
    assert_eq!(run(&["--year", "3000", "x"]).status.code(), Some(2));
    assert_eq!(run(&["report", "x"]).status.code(), Some(2), "report needs -o");
    assert_eq!(run(&["lock", "-o", "x.zip", "x"]).status.code(), Some(2), "lock needs a password file");
    assert_eq!(run(&["/no/such/folder"]).status.code(), Some(2));
    let o = run(&[]);
    assert_eq!(o.status.code(), Some(0), "empty standard input is an empty file");
}

#[test]
fn password_file_opens_locked_files() {
    let pw = tmp("pw.txt");
    std::fs::write(&pw, "1234\r\n").unwrap();
    let pdf = cases().join("15-잠긴.pdf");
    let o = run(&["--json", "--password-file", pw.to_str().unwrap(), pdf.to_str().unwrap()]);
    let line = text(&o.stdout);
    assert!(line.contains("\"status\":\"read\"") && line.contains("\"sure\":2"), "{line}");
}

#[test]
fn report_is_the_libraries_workbook() {
    let out = tmp("결과.xlsx");
    let d = cases();
    let o = run(&["report", "--year", "2026", "-o", out.to_str().unwrap(), d.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    let s = piscan::Settings { year: 2026, ..piscan::Settings::default() };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut records = String::new();
    for f in &files {
        let name = f.to_str().unwrap();
        let bytes = std::fs::read(f).unwrap();
        let r = piscan::skip_by_name(name, bytes.len() as u64).unwrap_or_else(|| piscan::scan_file(name, &bytes, &s));
        records.push_str(&piscan::out::record(name, &r));
        records.push('\n');
    }
    assert_eq!(std::fs::read(&out).unwrap(), piscan::xlsx::workbook(&records).unwrap());
}

#[test]
fn lock_writes_the_libraries_copy() {
    let dir = tmp("보관");
    std::fs::create_dir_all(dir.join("2024")).unwrap();
    std::fs::write(dir.join("2024/명단.csv"), "이름,주민등록번호\n김민준,900101-1234568\n").unwrap();
    std::fs::write(dir.join("메모.txt"), "회의\n").unwrap();
    let pw = tmp("lockpw.txt");
    std::fs::write(&pw, "pa55word\n").unwrap();
    let out = tmp("사본.zip");
    let seed = "ab".repeat(64);
    let o = run(&[
        "lock",
        "--password-file",
        pw.to_str().unwrap(),
        "--seed",
        &seed,
        "-o",
        out.to_str().unwrap(),
        dir.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let z = std::fs::read(&out).unwrap();
    let a = zipkit::read::Archive::open(&z[..]).unwrap();
    let names: Vec<String> = a.entries.iter().map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect();
    assert_eq!(names, ["보관/메모.txt", "보관/2024/명단.csv"]);
    let r = piscan::scan_file(
        "사본.zip",
        &z,
        &piscan::Settings { password: Some("pa55word".into()), ..piscan::Settings::default() },
    );
    assert_eq!((r.counts(), r.incomplete()), ((1, 0), false));
    // a short password is refused, and nothing is written
    std::fs::write(&pw, "abc\n").unwrap();
    let out2 = tmp("짧은암호.zip");
    let o =
        run(&["lock", "--password-file", pw.to_str().unwrap(), "-o", out2.to_str().unwrap(), dir.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!out2.exists());
}

#[test]
fn outputs_never_replace_a_file() {
    let dir = tmp("원본");
    std::fs::create_dir_all(dir.join("폴더")).unwrap();
    let (a, b) = (dir.join("1.txt"), dir.join("2.txt"));
    std::fs::write(&a, "김민준 900101-1234568\n").unwrap();
    std::fs::write(&b, "회의\n").unwrap();
    let pw = tmp("pw-원본.txt");
    std::fs::write(&pw, "pa55word\n").unwrap();
    let folder = dir.join("폴더");
    let [a, b, pw, folder] = [&a, &b, &pw, &folder].map(|p| p.to_str().unwrap());
    // `-o *.txt`: the shell puts the first of the inputs after -o
    let runs: [&[&str]; 5] = [
        &["report", "-o", a, b],
        &["report", "-o", a, a],
        &["report", "-o", folder, b],
        &["lock", "--password-file", pw, "-o", a, b],
        &["lock", "--password-file", pw, "-o", a, a, b],
    ];
    for args in runs {
        let o = run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}{}", text(&o.stdout), text(&o.stderr));
        assert!(text(&o.stderr).contains("이미 있어요"), "{args:?}: {}", text(&o.stderr));
        assert_eq!(std::fs::read_to_string(a).unwrap(), "김민준 900101-1234568\n", "{args:?}");
    }
    // a result is not replaced by the next one either, a folder that is not there is no output
    for (args, name) in [(&["report"][..], "결과.xlsx"), (&["lock", "--password-file", pw][..], "사본.zip")] {
        let out = dir.join(name);
        let o = out.to_str().unwrap();
        let first = run(&[args, &["-o", o, a]].concat());
        assert!(matches!(first.status.code(), Some(0 | 1)), "{}", text(&first.stderr));
        let before = std::fs::read(&out).unwrap();
        assert_eq!(run(&[args, &["-o", o, b]].concat()).status.code(), Some(2));
        assert_eq!(std::fs::read(&out).unwrap(), before, "{name}");
        let nowhere = dir.join("없는 폴더").join(name);
        assert_eq!(run(&[args, &["-o", nowhere.to_str().unwrap(), b]].concat()).status.code(), Some(2));
    }
    #[cfg(unix)]
    {
        // a link to a file that is not there would be written through
        let link = dir.join("링크.xlsx");
        std::os::unix::fs::symlink(dir.join("다른 곳.xlsx"), &link).unwrap();
        assert_eq!(run(&["report", "-o", link.to_str().unwrap(), b]).status.code(), Some(2));
        assert!(!dir.join("다른 곳.xlsx").exists());
    }
}

#[cfg(unix)]
#[test]
fn links_in_a_folder() {
    let dir = tmp("링크");
    std::fs::create_dir_all(dir.join("안")).unwrap();
    std::fs::create_dir_all(dir.join("밖")).unwrap();
    std::fs::write(dir.join("밖/명단.txt"), "김민준 900101-1234568\n").unwrap();
    std::fs::write(dir.join("안/메모.txt"), "회의\n").unwrap();
    let scan = |json: &[&str]| run(&[json, &[dir.join("안").to_str().unwrap()]].concat());
    assert_eq!(scan(&[]).status.code(), Some(0));
    // a link to a folder is not followed (it may lead in a circle): said, and no clean result
    std::os::unix::fs::symlink(dir.join("밖"), dir.join("안/바로가기")).unwrap();
    let o = scan(&[]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stdout));
    assert!(text(&o.stderr).contains("안/바로가기"), "{}", text(&o.stderr));
    let o = scan(&["--json"]);
    assert!(text(&o.stdout).contains("안/바로가기"), "{}", text(&o.stdout));
    // the workbook has a row for it
    let book = dir.join("결과.xlsx");
    assert_eq!(scan(&["report", "-o", book.to_str().unwrap()]).status.code(), Some(1));
    let book = std::fs::read(book).unwrap();
    let z = zipkit::read::Archive::open(&book[..]).unwrap();
    let words = z.entries.iter().find(|e| e.name == b"xl/sharedStrings.xml").unwrap();
    let words = String::from_utf8(z.extract(&book[..], words, 1 << 20).unwrap()).unwrap();
    assert!(words.contains("안/바로가기") && words.contains("이어진 링크"), "{words}");
    // the files behind these are read under their own name, or are not there
    std::fs::remove_file(dir.join("안/바로가기")).unwrap();
    std::fs::create_dir(dir.join("안/하위")).unwrap();
    std::os::unix::fs::symlink(dir.join("안/하위"), dir.join("안/또")).unwrap();
    std::os::unix::fs::symlink(dir.join("안"), dir.join("안/하위/위로")).unwrap();
    std::os::unix::fs::symlink(dir.join("없는 파일"), dir.join("안/끊김")).unwrap();
    let o = scan(&[]);
    assert_eq!((o.status.code(), text(&o.stderr).as_str()), (Some(0), ""), "{}", text(&o.stdout));
}
