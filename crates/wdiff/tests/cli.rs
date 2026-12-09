//! The command line tool: output, options, exit status.
use std::process::Command;

fn exe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wdiff"))
}

fn files(a: &str, b: &str) -> (tempdir::Dir, String, String) {
    let d = tempdir::Dir::new();
    let pa = d.0.join("old.txt");
    let pb = d.0.join("new.txt");
    std::fs::write(&pa, a).unwrap();
    std::fs::write(&pb, b).unwrap();
    (d, pa.to_string_lossy().into(), pb.to_string_lossy().into())
}

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Dir {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static N: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().join(format!(
                "wdiff-cli-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[test]
fn cli() {
    let a = "제7조(대금) 대금은 금 9,400,000원(부가세 별도)으로 한다.\n지급은 계좌 이체로 하며 30일 이내로 한다.\n";
    let b = "제7조(대금) 대금은 금 9,900,000원(부가세 별도)으로 한다.\n지급은 계좌이체로 하며 60일 이내로 한다.\n";
    let (_d, pa, pb) = files(a, b);

    let o = exe().args([&pa, &pb]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("1줄 [금액] 바꿈: 9,400,000원 → 9,900,000원"), "{s}");
    assert!(s.contains("2줄 [기간] 바꿈: 30일 → 60일"), "{s}");
    assert!(s.contains("띄어쓰기만 바뀐 곳 1곳"), "{s}");

    let o = exe().args(["--exact", &pa, &pb]).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("[띄어쓰기] 바꿈: 계좌 이체로 → 계좌이체로"), "{s}");

    let o = exe().args(["--json", &pa, &pb]).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.starts_with(&format!("{{\"input\":[{pa:?},{pb:?}],\"ok\":false,\"findings\":[{{\"rule\":\"wdiff/amount\",\"severity\":\"high\"")), "{s}");
    assert!(s.contains(",\"stats\":{\"changes\":2,") && s.contains("\"class\":\"amount\""), "{s}");

    let o = exe().args(["--key-terms", "--summary", &pa, &pb]).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.starts_with("바뀐 곳 2곳 (금액 1, 기간 1)"), "{s}");

    let o = exe().args([&pa, &pa]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));

    let o = exe().args(["tokens", &pa]).output().unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("\tnumber\t9,400,000\n") && s.contains("\tword\t원\n") && s.contains("\topen\t(\n"), "{s}");

    let o = exe().args(["--bogus", &pa, &pb]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty() && String::from_utf8_lossy(&o.stderr).contains("Try 'wdiff --help'."));
    let o = exe().args(["--version"]).output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), format!("wdiff {}\n", env!("CARGO_PKG_VERSION")));
    let o = exe().args([&pa, "--help"]).output().unwrap();
    assert!(o.status.code() == Some(0) && String::from_utf8(o.stdout).unwrap().starts_with("wdiff: "));
    let o = exe().args(["--json", "--", &pa, &pb]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let o = exe().args([&pa, "/nonexistent/file"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    println!(
        "cli: output, --exact, --json, --key-terms --summary, tokens, --help, --version, --, exit status 0/1/2 ok"
    );
}
