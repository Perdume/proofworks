//! The command line: exit codes, the summary, files written, errors.
use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sheetdiff"))
}

fn fx(n: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/sheetdiff/tests/fixtures").join(n)
}

#[test]
fn compares_and_writes() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let (x, c) = (dir.join("sheetdiff-cli.xlsx"), dir.join("sheetdiff-cli.csv"));
    let out = bin().arg(fx("roster-old.xlsx")).arg(fx("roster-new.xlsx")).arg("--xlsx").arg(&x).arg("--csv").arg(&c).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "different: exit 1");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("키 열: 사번") && text.contains("추가 2줄, 삭제 1줄, 바뀐 줄 2 (칸 2)"), "{text}");
    assert!(std::fs::read(&x).unwrap().starts_with(b"PK\x03\x04"));
    assert!(std::fs::read(&c).unwrap().starts_with("\u{feff}구분,".as_bytes()));
    let same = bin().arg(fx("roster-old.xlsx")).arg(fx("roster-old.xlsx")).output().unwrap();
    assert_eq!(same.status.code(), Some(0), "same: exit 0");
    let json = bin().arg(fx("stock-old.xlsx")).arg(fx("stock-new.xlsx")).args(["--key", "품번", "--json"]).output().unwrap();
    let j = sheetdiff::json::parse(std::str::from_utf8(&json.stdout).unwrap().trim()).unwrap();
    assert_eq!(j.get("dup_keys").and_then(|d| d.as_arr()).map(<[_]>::len), Some(1));
    assert_eq!(j.get("ok").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(j.get("input").and_then(|d| d.as_arr()).map(<[_]>::len), Some(2));
    let rules: Vec<&str> = j
        .get("findings")
        .and_then(|d| d.as_arr())
        .unwrap()
        .iter()
        .filter_map(|f| f.get("rule").and_then(|r| r.as_str()))
        .collect();
    assert!(rules.contains(&"sheetdiff/duplicate-keys") && rules.contains(&"sheetdiff/rows-changed"), "{rules:?}");
    let order = bin().arg(fx("stock-old.xlsx")).arg(fx("stock-new.xlsx")).args(["--order"]).output().unwrap();
    assert!(String::from_utf8(order.stdout).unwrap().contains("줄 순서대로 비교"));
}

#[test]
fn errors() {
    let out = bin().arg(fx("roster-old.xlsx")).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().arg(fx("roster-old.xlsx")).arg(fx("roster-new.xlsx")).args(["--key", "없는열"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("'없는열' 열이 없어요"));
    let out = bin().arg(fx("roster-old.xlsx")).arg("/nonexistent/x.xlsx").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = bin().arg("--help").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8(out.stdout).unwrap().contains("\n사용법: sheetdiff"));
}

/// The repository's command-line rules (CLI.md).
#[test]
fn conventions() {
    for flag in ["--version", "-V"] {
        let out = bin().arg(flag).output().unwrap();
        assert_eq!(
            (out.status.code(), String::from_utf8(out.stdout).unwrap()),
            (Some(0), format!("sheetdiff {}\n", env!("CARGO_PKG_VERSION")))
        );
    }
    let help = bin().arg("-h").output().unwrap().stdout;
    assert_eq!(bin().args(["x.xlsx", "--help"]).output().unwrap().stdout, help, "--help after a file");
    let out = bin().args(["--no-such-option", "a", "b"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(String::from_utf8(out.stderr).unwrap(), "sheetdiff: unknown option '--no-such-option'\nTry 'sheetdiff --help'.\n");
    let out = bin().stdin(std::process::Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "no arguments");
    assert!(String::from_utf8(out.stderr).unwrap().contains("사용법"));
    let out = bin().args(["--sheet-a", "0", "a", "b"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("Try 'sheetdiff --help'."));
    // - reads one of the files from standard input; -- ends the options
    let old = std::fs::read(fx("roster-old.xlsx")).unwrap();
    let mut child = bin()
        .args(["--", "-", &fx("roster-new.xlsx").to_string_lossy()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), &old).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("표준입력 → roster-new.xlsx (키 열: 사번)"), "{text}");
    let out = bin().args(["-", "-"]).stdin(std::process::Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}
