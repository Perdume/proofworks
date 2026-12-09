//! The command-line tool on fixture files.

mod common;
use common::*;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hwp5read"))
}

fn fixture_bytes(prop: u32) -> Vec<u8> {
    let mut w = W::default();
    para(&mut w, 0, &[T::C(2, b"secd"), T::S("제목입니다")], P { shape: 2, ..P::default() });
    secd(&mut w, 1, 1);
    para(&mut w, 0, &[T::U(&[0xF53A]), T::S("글"), T::C(11, b"tbl ")], P::default());
    table(&mut w, 1, 1, 2, &[c(0, 0, &["가"]), c(0, 1, &["나"])], None);
    para(&mut w, 0, &[T::C(11, b"eqed")], P { last: true, ..P::default() });
    w.rec(71, 1, &common(b"eqed", true, 10, 10, None));
    let m = streams(&Info::default(), &[w.b], prop, true);
    cfb(&m, 9)
}

fn fixture(dir: &std::path::Path, name: &str, prop: u32) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, fixture_bytes(prop)).unwrap();
    p
}

/// `tests/data/mini.hwp` is this fixture, kept in the repository for `make cli`
/// and for the apps that bundle the engine. HWP5READ_BLESS=1 rewrites it.
#[test]
fn committed_fixture_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mini.hwp");
    let want = fixture_bytes(0);
    if std::env::var_os("HWP5READ_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
    }
    assert_eq!(std::fs::read(&path).expect("tests/data/mini.hwp (HWP5READ_BLESS=1 writes it)"), want);
}

#[test]
fn cli() {
    let dir = std::env::temp_dir().join(format!("hwp5read-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = fixture(&dir, "a.hwp", 0);

    let o = bin().arg(&f).output().unwrap();
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "1. 제목입니다\n\u{F53A}글\n가\t나\n\n",
        "the equation leaves its empty paragraph"
    );
    let err = String::from_utf8(o.stderr).unwrap();
    assert!(err.contains("옛한글") && err.contains("수식 1개"), "{err}");

    let n = dir.join("not.hwp");
    std::fs::write(&n, b"hello").unwrap();
    let o = bin().args(["--json"]).arg(&f).arg(&n).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let j = String::from_utf8(o.stdout).unwrap();
    let lines: Vec<&str> = j.lines().collect();
    assert_eq!(lines.len(), 2, "{j}");
    let fp = f.to_str().unwrap();
    assert!(
        lines[0].starts_with(&format!(
            "{{\"input\":\"{fp}\",\"ok\":true,\"findings\":[{{\"rule\":\"hwp5read/pua\",\"severity\":\"low\""
        )),
        "{j}"
    );
    assert!(lines[0].contains("\"rule\":\"hwp5read/equation\",\"severity\":\"medium\""), "{j}");
    assert!(lines[0].contains("\"version\":\"5.1.1.1\""), "{j}");
    assert!(lines[0].contains("\"list_label\":\"1.\"") && lines[0].contains("\"rows\":[[\"가\",\"나\"]]"), "{j}");
    assert!(lines[1].contains("\"ok\":false,\"findings\":[],\"error\":\"한글(.hwp) 문서가 아닙니다.\""), "{j}");
    let err = String::from_utf8(o.stderr).unwrap();
    assert!(!err.contains("경고"), "--json keeps warnings in findings: {err}");
    assert_eq!(bin().arg(&f).arg(&n).status().unwrap().code(), Some(2), "several files only with --json");

    let o = bin().args(["--info"]).arg(&f).output().unwrap();
    let i = String::from_utf8(o.stdout).unwrap();
    assert!(i.contains("문단 5, 표 1") && i.contains("옮기지 않은 개체 1"), "{i}");

    let t = dir.join("pua.tbl");
    std::fs::write(&t, "U+F53A U+1112 U+119E U+11AB\n").unwrap();
    let o = bin().arg("--pua-table").arg(&t).arg(&f).output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().contains("\u{1112}\u{119E}\u{11AB}글"));
    std::fs::write(&t, "nonsense\n").unwrap();
    assert_eq!(bin().arg("--pua-table").arg(&t).arg(&f).status().unwrap().code(), Some(2));

    let d = fixture(&dir, "dist.hwp", 1 << 2);
    let o = bin().arg(&d).output().unwrap();
    assert_eq!(o.status.code(), Some(3));
    assert!(String::from_utf8(o.stderr).unwrap().contains("배포용 문서"));

    assert_eq!(bin().arg(&n).status().unwrap().code(), Some(1));
    assert_eq!(bin().arg(dir.join("missing.hwp")).status().unwrap().code(), Some(2));
    assert_eq!(bin().arg("--bogus").status().unwrap().code(), Some(2));
    assert!(bin().arg("--").arg(&f).status().unwrap().success());
    assert_eq!(bin().arg("--help").status().unwrap().code(), Some(0));
    let o = bin().arg("--version").output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().starts_with("hwp5read "));

    // standard input
    let o = bin().arg("-").stdin(std::fs::File::open(&f).unwrap()).output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().starts_with("1. 제목입니다"));
    std::fs::remove_dir_all(&dir).ok();
    println!("cli: text, JSON Lines, info, pua table, refused (3), not hwp (1), usage and missing file (2), --, stdin");
}
