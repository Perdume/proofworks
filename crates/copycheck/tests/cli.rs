//! The command line: help, exit codes, folders, standard input, --json, --xlsx and --text.
mod common;

use common::*;
use copycheck::{Input, Options, check, input, xlsx};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_copycheck"));
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().unwrap();
    if let Some(b) = stdin {
        child.stdin.take().unwrap().write_all(b).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn path(name: &str) -> String {
    data(name).to_str().unwrap().to_string()
}

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    let at = line.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("{key} missing in {line}"));
    &line[at + key.len() + 3..]
}

#[test]
fn help_and_usage_errors() {
    let h = run(&["--help"], None);
    assert_eq!(code(&h), 0);
    let text = out(&h);
    assert!(text.contains("사용법:") && text.contains("종료 코드:") && text.contains("--json"), "{text}");
    let v = run(&["-V"], None);
    assert_eq!(code(&v), 0);
    assert!(out(&v).starts_with("copycheck "));
    let one = path("class/s01.txt");
    for args in [
        vec![],
        vec![one.as_str()],
        vec!["--bogus", one.as_str(), one.as_str()],
        vec!["--min-shared", "0", one.as_str(), one.as_str()],
        vec!["-k", "x", one.as_str(), one.as_str()],
        vec!["--exclude"],
        vec!["--text"],
        vec!["/nonexistent/copycheck/a.txt", one.as_str()],
        vec!["-", "-"],
    ] {
        let o = run(&args, Some(b""));
        assert_eq!(code(&o), 2, "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        assert!(!o.stderr.is_empty());
    }
    println!("cli: --help (사용법, 종료 코드), -V, 9 usage and I/O errors exit 2");
}

#[test]
fn exit_codes_and_the_report() {
    let (s01, s05, s03) = (path("class/s01.txt"), path("class/s05.txt"), path("class/s03.hwp"));
    let h = path("class/handout.docx");
    // s01 copied two sentences into s03
    let o = run(&["--exclude", &h, &s01, &s03], None);
    assert_eq!(code(&o), 1);
    assert!(out(&o).contains("같은 구간이 있는 짝 1쌍"), "{}", out(&o));
    // s01 and s05 share only the assignment sheet
    let o = run(&["--exclude", &h, &s01, &s05], None);
    assert_eq!(code(&o), 0, "{}", out(&o));
    assert!(out(&o).contains("같은 구간이 있는 짝은 없어요"));
    let o = run(&[&s01, &s05], None);
    assert_eq!(code(&o), 1, "without the sheet the prompt matches");
    // a file that cannot be read: exit 1, said
    let scan = path("class/scan.pdf");
    let o = run(&["--exclude", &h, &s01, &s05, &scan], None);
    assert_eq!(code(&o), 1);
    assert!(out(&o).contains("읽지 못한 파일 1개"), "{}", out(&o));
    // nothing left to compare is not "nothing shared"
    let o = run(&[&scan, &scan.replace("scan", "s05")], None);
    assert_eq!(code(&o), 1);
    assert!(out(&o).contains("비교하지 못했어요") && !out(&o).contains("짝은 없어요"), "{}", out(&o));
    // the paths on standard input, one per line; and a file on standard input
    let lines = format!("{s01}\n{s03}\n");
    let o = run(&["--exclude", &h], Some(lines.as_bytes()));
    assert_eq!(code(&o), 1);
    let o = run(&["--exclude", &h, "-", &s03], Some(&read("class/s01.txt")));
    assert_eq!(code(&o), 1);
    assert!(out(&o).contains("같은 구간이 있는 짝 1쌍"));
    println!("cli: exit 1 for a shared passage or an unreadable file, 0 for none; paths and a file on standard input");
}

#[test]
fn a_folder_of_the_class() {
    let dir = std::env::temp_dir().join(format!("copycheck-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let formats = ["hwp", "hwpx", "docx", "pdf", "odt", "txt", "hwp", "docx"];
    for (i, s) in STUDENTS.iter().enumerate() {
        let sub = dir.join(format!("{:02}번 {s}", i + 1));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("과제 {s}.{}", formats[i])), class_file(s, formats[i])).unwrap();
    }
    std::fs::write(dir.join(".DS_Store"), b"\0\0\0\x01Bud1").unwrap();
    let h = path("class/handout.hwpx");
    let d = dir.to_str().unwrap();
    let o = run(&["--json", "--exclude", &h, d], None);
    assert_eq!(code(&o), 1);
    let line = out(&o);
    assert!(json_ok(line.trim_end()), "{line}");
    assert!(field(&line, "input").starts_with(&format!("[\"{}\"]", d.replace('\\', "\\\\"))));
    assert!(field(&line, "ok").starts_with("false"));
    assert_eq!(line.matches("\"rule\":\"copycheck/shared-passage\"").count(), 5);
    assert_eq!(line.matches("\"rule\":\"copycheck/shared-via-other\"").count(), 1);
    assert!(field(&line, "ignored").starts_with('1'), "the .DS_Store");
    // the workbook the CLI writes is the library's
    let x = dir.join("결과.xlsx");
    let o = run(&["--exclude", &h, "--xlsx", x.to_str().unwrap(), d], None);
    assert_eq!(code(&o), 1);
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, s) in STUDENTS.iter().enumerate() {
        let p = dir.join(format!("{:02}번 {s}", i + 1)).join(format!("과제 {s}.{}", formats[i]));
        files.push((p.to_str().unwrap().to_string(), std::fs::read(&p).unwrap()));
    }
    files.push((dir.join(".DS_Store").to_str().unwrap().to_string(), b"\0\0\0\x01Bud1".to_vec()));
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    let hb = read("class/handout.hwpx");
    let c = check(&inputs, &[Input::new(&h, &hb)], &Options::default());
    assert_eq!(canon(&c), expected());
    assert_eq!(std::fs::read(&x).unwrap(), xlsx::workbook(&c));
    // a link to a folder elsewhere, or to nothing, is not followed, and said
    #[cfg(unix)]
    {
        let links = [("09번", "/"), ("10번 과제.hwp", "없는 파일.hwp")].map(|(name, to)| (dir.join(name), to));
        for (link, to) in &links {
            std::os::unix::fs::symlink(to, link).unwrap();
        }
        let line = out(&run(&["--json", "--exclude", &h, d], None));
        assert_eq!(line.matches("\"reason\":\"link\"").count(), 4, "{line}");
        assert_eq!(line.matches("\"format\":\"").count(), 9, "{line}");
        for (link, _) in links {
            std::fs::remove_file(link).unwrap();
        }
    }
    // a file named again with its folder is one file, which is said; a copy of it is another
    let s01 = dir.join("01번 s01").join("과제 s01.hwp");
    let once = |args: &[&str]| {
        let o = run(&[&["--json", "--exclude", &h], args].concat(), None);
        (out(&o).matches("\"format\":\"").count() - 1, String::from_utf8(o.stderr.clone()).unwrap(), out(&o))
    };
    std::fs::remove_file(&x).unwrap();
    let (docs, said, line) = once(&[d, s01.to_str().unwrap()]);
    assert_eq!(docs, 8, "{line}");
    assert!(said.contains("두 번 준 파일") && field(&line, "same_files").starts_with("[]"), "{said}{line}");
    std::fs::copy(&s01, dir.join("08번 s08").join("과제.hwp")).unwrap();
    let (docs, said, line) = once(&[d]);
    assert_eq!((docs, said.as_str()), (9, ""), "{line}");
    assert_eq!(line.matches("\"rule\":\"copycheck/same-file\"").count(), 1, "{line}");
    let o = run(&["--exclude", &h, d], None);
    assert!(out(&o).contains("통째로 똑같은 파일 1묶음"), "{}", out(&o));
    std::fs::remove_dir_all(&dir).unwrap();
    println!(
        "cli: a folder per student in 6 formats: the 6 pairs in --json (5 shared-passage, 1 shared-via-other), --xlsx = the library's workbook"
    );
}

#[test]
fn text_and_options() {
    for f in ["class/s04.hwp", "class/s04.pdf", "class/s04.cp949.txt", "class/s04.odt"] {
        let o = run(&["--text", &path(f)], None);
        assert_eq!(code(&o), 0);
        assert_eq!(out(&o), input::load(&read(f)).unwrap().text + "\n", "{f}");
    }
    let o = run(&["--text", &path("class/scan.pdf")], None);
    assert_eq!(code(&o), 1);
    assert!(String::from_utf8_lossy(&o.stderr).contains("PDF"));
    // options reach the comparison
    let (a, b) = (path("class/s04.txt"), path("class/s08.txt"));
    let h = path("class/handout.txt");
    let base = out(&run(&["--json", "--exclude", &h, &a, &b], None));
    let k = out(&run(&["--json", "--exclude", &h, "-k", "20", "-w", "4", &a, &b], None));
    assert!(field(&base, "options").starts_with("{\"k\":12,\"w\":8"), "{base}");
    assert!(field(&k, "options").starts_with("{\"k\":20,\"w\":4"), "{k}");
    let all = out(&run(&["--json", "--min-shared", "1", &a, &b], None));
    assert!(field(&all, "options").contains("\"min_shared\":1,\"common\":null"));
    // the prompt that three of three files have is said once only when asked for
    let files = ["class/s01.txt", "class/s05.txt", "class/s07.txt"].map(path);
    let three = |args: &[&str]| out(&run(&[args, &files.each_ref().map(String::as_str)].concat(), None));
    let (pairs, once) = (three(&[]), three(&["--common", "3"]));
    assert!(pairs.contains("같은 구간이 있는 짝 3쌍") && !pairs.contains("함께 있는 글"), "{pairs}");
    assert!(once.contains("여러 파일에 함께 있는 글 1곳") && once.contains("모든 파일 3개에 함께 있는 글"), "{once}");
    assert_eq!(three(&["--common", "0"]), pairs);
    println!(
        "cli: --text = the library's text for .hwp, PDF, CP949 and ODT, a scanned PDF refused; -k, -w, --min-shared, --common reach the options"
    );
}
