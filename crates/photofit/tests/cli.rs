//! The `photofit` command: specs, plan, inspect, clean (location only, all), zip.
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_photofit")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/photofit/tests/fixtures").join(name)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("photofit-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn run(args: &[&str]) -> (bool, String, String) {
    let (code, out, err) = run_code(args);
    (code == 0, out, err)
}

fn run_code(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(bin()).args(args).stdin(std::process::Stdio::null()).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

#[test]
fn specs_and_plan() {
    let (ok, out, _) = run(&["specs"]);
    assert!(ok);
    assert!(out.contains("passport\t여권\t3.5×4.5cm\t413×531\t300\t200KB\t32~36mm (규정)"), "{out}");
    assert!(out.contains("half\t반명함판(이력서)\t3×4cm\t354×472"), "{out}");
    let (ok, out, _) = run(&["plan", "custom", "--cm", "3.5x4.5", "--dpi", "300", "--kb", "100", "--json"]);
    assert!(ok);
    assert!(out.starts_with("{\"input\":\"custom\",\"ok\":true,\"findings\":[],"), "{out}");
    assert!(out.contains("\"w\":413,\"h\":531") && out.contains("\"limit\":100000"), "{out}");
    let (ok, out, _) = run(&["plan", "custom", "--px=600x600", "--json"]);
    assert!(ok && out.contains("\"w\":600,\"h\":600"), "{out}");
    let (ok, out, _) = run(&["plan", "passport"]);
    assert!(ok && out.contains("픽셀\t413×531") && out.contains("용량\t200KB 이하 (200000바이트)"), "{out}");
    assert!(out.contains("머리\t정수리~턱 3.2~3.6cm (규정)"), "{out}");
    // A size the engine refuses is a rejected input (1), a line with --json too.
    let (code, out, err) = run_code(&["plan", "custom", "--px", "1x1", "--json"]);
    assert_eq!(code, 1);
    assert!(out.contains("\"ok\":false") && err.contains("픽셀은 16에서 8000 사이"), "{out} {err}");
    let (code, _, err) = run_code(&["plan", "nope"]);
    assert!(code == 1 && err.contains("모르는 규격"), "{err}");
    // A malformed number is a usage error (2).
    let (code, _, err) = run_code(&["plan", "custom", "--px", "axb"]);
    assert!(code == 2 && err.contains("Try 'photofit --help'."), "{err}");
}

#[test]
fn conventions() {
    // CLI.md: help and version on stdout with 0, usage errors 2 with a hint.
    let (code, help, err) = run_code(&["--help"]);
    assert!(code == 0 && err.is_empty() && help.contains("사용법:") && help.contains("종료 코드:"), "{help}");
    assert_eq!(run_code(&["inspect", "-h"]).1, help);
    let (code, out, _) = run_code(&["-V"]);
    assert!(code == 0 && out == format!("photofit {}\n", env!("CARGO_PKG_VERSION")), "{out}");
    for args in [&["--no-such-option"][..], &["inspect", "--nope", "a.jpg"], &["frob"], &["clean"], &["zip", "a.zip"]] {
        let (code, out, err) = run_code(args);
        assert!(code == 2 && out.is_empty() && err.contains("Try 'photofit --help'."), "{args:?}: {code} {err}");
    }
    let (code, out, err) = run_code(&[]);
    assert!(code == 2 && out.is_empty() && err.contains("사용법:"), "{err}");
    // A missing file is an I/O error (2); --json still writes its line.
    let (code, out, _) = run_code(&["inspect", "--json", "no-such-file.jpg"]);
    assert!(code == 2 && out.contains("\"input\":\"no-such-file.jpg\",\"ok\":false"), "{out}");
}

#[test]
fn inspect_and_clean() {
    let src = fixture("phone-iphone.jpg");
    let (ok, out, _) = run(&["inspect", src.to_str().unwrap()]);
    assert!(ok);
    assert!(out.contains("위치정보\t있음") && out.contains("방향\t6"), "{out}");
    let out_file = tmp("clean.jpg");
    let (ok, _, err) = run(&["clean", src.to_str().unwrap(), "-o", out_file.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(err.contains("위치정보 없음") && err.contains("원본과 같음"), "{err}");
    let (ok, out, _) = run(&["inspect", out_file.to_str().unwrap()]);
    assert!(ok && out.contains("위치정보\t없음") && out.contains("촬영 정보(EXIF)\t있음"), "{out}");
    let all = tmp("all.jpg");
    let (ok, _, err) = run(&["clean", src.to_str().unwrap(), "--all", "--dpi", "300", "-o", all.to_str().unwrap()]);
    assert!(ok, "{err}");
    let (_, out, _) = run(&["inspect", all.to_str().unwrap()]);
    assert!(out.contains("DPI\t300") && out.contains("편집 정보(XMP)\t없음") && out.contains("방향\t6"), "{out}");
    let (ok, out, _) = run(&["inspect", fixture("header-only.heic").to_str().unwrap()]);
    assert!(ok && out.contains("높은 호환성"), "{out}");
    let (ok, out, _) = run(&["inspect", "--json", src.to_str().unwrap(), out_file.to_str().unwrap()]);
    let lines: Vec<&str> = out.lines().collect();
    assert!(ok && lines.len() == 2, "{out}");
    assert!(lines[0].contains("\"ok\":true") && lines[0].contains("\"rule\":\"photofit/gps\""), "{out}");
    assert!(lines[0].contains("\"summary\":{\"format\":\"jpeg\""), "{out}");
    assert!(!lines[1].contains("photofit/gps"), "{out}");
    let (code, out, _) =
        run_code(&["inspect", "--json", fixture("../../../../crates/photofit/Cargo.toml").to_str().unwrap()]);
    assert!(code == 1 && out.contains("\"ok\":false,\"findings\":[],\"error\""), "{out}");
    let (ok, _, err) = run(&["clean", fixture("header-only.heic").to_str().unwrap()]);
    assert!(!ok && err.contains("HEIC"), "{err}");
}

#[test]
fn zip_files() {
    let z = tmp("모음.zip");
    let a = fixture("plain-grey.jpg");
    let b = fixture("canvas-chromium.jpg");
    let (ok, _, err) = run(&["zip", z.to_str().unwrap(), a.to_str().unwrap(), b.to_str().unwrap()]);
    assert!(ok, "{err}");
    let data = std::fs::read(&z).unwrap();
    let ar = zipkit::read::Archive::open(&data[..]).unwrap();
    assert_eq!(ar.entries.len(), 2);
    assert_eq!(ar.entries[1].name, b"canvas-chromium.jpg");
}
