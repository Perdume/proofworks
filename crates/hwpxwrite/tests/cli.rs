//! The command line tool.

use std::path::PathBuf;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hwpxwrite"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hwpxwrite-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn build_outline_parts_batch() {
    let model = tmp("m.json");
    std::fs::write(&model, r#"{"title":"t","blocks":[{"type":"heading","level":1,"content":"장"},{"type":"heading","level":2,"content":"제목"},{"type":"paragraph","content":["본문 ",{"text":"굵게","bold":true}]}]}"#).unwrap();
    let out = tmp("m.hwpx");
    assert!(bin().args(["build", "--preset", "report"]).arg(&model).arg(&out).status().unwrap().success());
    let o = bin().arg("outline").arg(&out).output().unwrap();
    assert!(o.status.success());
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("Heading(2)\t제목") && text.contains("Para\t본문 굵게"), "{text}");

    let dir = tmp("parts");
    assert!(bin().arg("parts").arg(&model).arg(&dir).status().unwrap().success());
    let order = std::fs::read_to_string(dir.join("ORDER")).unwrap();
    assert!(order.starts_with("mimetype\tstored\nversion.xml\tdeflate\n"), "{order}");
    assert_eq!(std::fs::read(dir.join("mimetype")).unwrap(), b"application/hwp+zip");

    let bdir = tmp("batch");
    std::fs::create_dir_all(&bdir).unwrap();
    std::fs::copy(&model, bdir.join("a.json")).unwrap();
    std::fs::copy(&model, bdir.join("b.json")).unwrap();
    assert!(bin().arg("batch").arg(&bdir).status().unwrap().success());
    assert!(bdir.join("a.hwpx").exists() && bdir.join("b.hwpx").exists());

    let demo = tmp("demo.hwpx");
    assert!(bin().args(["demo", "--preset", "gongmun"]).arg(&demo).status().unwrap().success());
    assert!(bin().arg("outline").arg(&demo).status().unwrap().success());
}

#[test]
fn usage_and_io_errors_exit_2_invalid_input_exits_1() {
    let bad = tmp("bad.json");
    std::fs::write(&bad, "{").unwrap();
    let missing = tmp("missing.json").display().to_string();
    for (args, code) in [
        (vec!["build".to_string(), bad.display().to_string(), "x.hwpx".into()], 1),
        (vec!["outline".to_string(), bad.display().to_string()], 1),
        (vec!["build".to_string(), missing, "x.hwpx".into()], 2),
        (vec!["nope".into()], 2),
        (vec![], 2),
        (vec!["build".into(), "--preset".into(), "zz".into(), "a".into(), "b".into()], 2),
        (vec!["build".into(), "--no-such-option".into()], 2),
        (vec!["demo".into()], 2),
    ] {
        let s = bin().args(&args).output().unwrap();
        assert_eq!(s.status.code(), Some(code), "{args:?}");
        let err = String::from_utf8_lossy(&s.stderr);
        assert!(err.starts_with("hwpxwrite: "), "{args:?}: {err}");
        assert!(s.stdout.is_empty(), "{args:?}");
    }
    let v = bin().arg("--version").output().unwrap();
    assert_eq!(String::from_utf8(v.stdout).unwrap(), format!("hwpxwrite {}\n", env!("CARGO_PKG_VERSION")));
    let h = bin().args(["build", "--help"]).output().unwrap();
    assert!(h.status.success() && String::from_utf8(h.stdout).unwrap().contains("exit status"));
}
