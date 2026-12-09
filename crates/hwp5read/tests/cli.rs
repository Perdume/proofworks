//! The command-line tool on fixture files.

mod common;
use common::*;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hwp5read"))
}

fn fixture(dir: &std::path::Path, name: &str, prop: u32) -> std::path::PathBuf {
    let mut w = W::default();
    para(&mut w, 0, &[T::C(2, b"secd"), T::S("제목입니다")], P { shape: 2, ..P::default() });
    secd(&mut w, 1, 1);
    para(&mut w, 0, &[T::U(&[0xF53A]), T::S("글"), T::C(11, b"tbl ")], P::default());
    table(&mut w, 1, 1, 2, &[c(0, 0, &["가"]), c(0, 1, &["나"])], None);
    para(&mut w, 0, &[T::C(11, b"eqed")], P { last: true, ..P::default() });
    w.rec(71, 1, &common(b"eqed", true, 10, 10, None));
    let m = streams(&Info::default(), &[w.b], prop, true);
    let p = dir.join(name);
    std::fs::write(&p, cfb(&m, 9)).unwrap();
    p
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

    let o = bin().args(["--json"]).arg(&f).output().unwrap();
    let j = String::from_utf8(o.stdout).unwrap();
    assert!(j.starts_with("{\"version\":\"5.1.1.1\""), "{j}");
    assert!(j.contains("\"list_label\":\"1.\"") && j.contains("\"rows\":[[\"가\",\"나\"]]"), "{j}");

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

    let n = dir.join("not.hwp");
    std::fs::write(&n, b"hello").unwrap();
    assert_eq!(bin().arg(&n).status().unwrap().code(), Some(1));
    assert_eq!(bin().arg(dir.join("missing.hwp")).status().unwrap().code(), Some(2));
    assert_eq!(bin().arg("--bogus").status().unwrap().code(), Some(2));
    assert_eq!(bin().arg(&f).arg(&n).status().unwrap().code(), Some(2));
    assert!(bin().arg("--").arg(&f).status().unwrap().success());
    assert_eq!(bin().arg("--help").status().unwrap().code(), Some(0));
    let o = bin().arg("--version").output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().starts_with("hwp5read "));

    // standard input
    let o = bin().arg("-").stdin(std::fs::File::open(&f).unwrap()).output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().starts_with("1. 제목입니다"));
    std::fs::remove_dir_all(&dir).ok();
    println!("cli: text, json, info, pua table, refused (3), not hwp (1), usage and missing file (2), --, stdin");
}
