//! The `chatlog` command line: help, version, usage errors, the table, the
//! summary, the documents, a file that is not a chat.
use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_chatlog"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/chatlog/tests/fixtures").join(name)
}

#[test]
fn help_version_and_usage_errors() {
    let o = bin().arg("--help").output().unwrap();
    assert!(o.status.success());
    let help = String::from_utf8(o.stdout).unwrap();
    assert!(help.starts_with("사용법: chatlog") && help.contains("종료 코드"));
    let o = bin().arg("-V").output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), format!("chatlog {}\n", env!("CARGO_PKG_VERSION")));
    let o = bin().arg("--no-such-option").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8(o.stderr).unwrap().contains("Try 'chatlog --help'."));
    let o = bin().args(["a.txt", "b.txt"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = bin().arg("/no/such/file.txt").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = bin().args([fixture("pc-ko.txt").to_str().unwrap(), "--kind", "pictures"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn table_summary_and_documents() {
    let f = fixture("pc-ko.txt");
    let o = bin().arg(&f).args(["--list", "--person", "김민수", "--find", "입금"]).output().unwrap();
    assert!(o.status.success());
    let t = String::from_utf8(o.stdout).unwrap();
    assert_eq!(t.lines().count(), 3, "{t}");
    assert!(t.lines().nth(1).unwrap().starts_with("13\t13\t2024-03-01\t12:30\t김민수\ttext\t\t"));
    let o = bin().arg(&f).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("SHA-256: 7b37c5aa") && s.contains("확인이 필요한 메시지(붙여 넣은 대화일 수 있음): 1건"), "{s}");
    let dir = std::env::temp_dir().join(format!("chatlog-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (h, x) = (dir.join("e.html"), dir.join("e.xlsx"));
    let o = bin()
        .arg(&f)
        .args(["--hide", "김민수", "--hide-numbers", "--now", "2026-12-09 22:00:00 (UTC+09:00)", "--html"])
        .arg(&h)
        .arg("--xlsx")
        .arg(&x)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let html = std::fs::read_to_string(&h).unwrap();
    assert!(html.contains("2026-12-09 22:00:00 (UTC+09:00)") && !html.contains("김민수") && html.contains("7b37c5aa"));
    assert!(std::fs::read(&x).unwrap().starts_with(b"PK"));
    // standard input
    let o = bin().arg("-").arg("--stats").stdin(std::fs::File::open(&f).unwrap()).output().unwrap();
    assert!(o.status.success());
    assert!(String::from_utf8(o.stdout).unwrap().contains("박[총무]\t6건"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn not_a_chat_exits_1() {
    let o = bin().arg(fixture("not-chat.txt")).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("대화 내보내기"));
    let o = bin().arg(fixture("not-chat.txt")).arg("--json").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let s = String::from_utf8(o.stdout).unwrap();
    assert_eq!(s.lines().count(), 1, "{s}");
    assert!(s.contains("\"ok\":false") && s.contains("\"rule\":\"chatlog/not-chat\"") && s.contains("\"code\":\"not_chat\""), "{s}");
}

#[test]
fn json_is_one_line_with_findings() {
    let f = fixture("pc-ko.txt");
    let o = bin().arg(&f).args(["--json", "--hide", "김민수"]).output().unwrap();
    assert!(o.status.success());
    let s = String::from_utf8(o.stdout).unwrap();
    assert_eq!(s.lines().count(), 1, "{s}");
    // The path as a JSON string: a Windows path's backslashes are escaped.
    let input = format!("{{\"input\":\"{}\",\"ok\":true,\"findings\":[{{\"rule\":\"chatlog/possibly-pasted\"", f.display().to_string().replace('\\', "\\\\"));
    assert!(s.starts_with(&input), "{s}");
    assert!(s.contains("\"line\":22,\"reasons\":[\"order\"]") && s.contains("\"load\":{") && s.contains("\"query\":{"), "{s}");
    assert!(s.contains("[이름_1]"), "rows are masked: {s}");
}
