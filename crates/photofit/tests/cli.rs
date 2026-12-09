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
    let o = Command::new(bin()).args(args).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn specs_and_plan() {
    let (ok, out, _) = run(&["specs"]);
    assert!(ok);
    assert!(out.contains("passport\t여권\t3.5×4.5cm\t413×531\t300\t200KB\t32~36mm (규정)"), "{out}");
    assert!(out.contains("half\t반명함판(이력서)\t3×4cm\t354×472"), "{out}");
    let (ok, out, _) = run(&["plan", "custom", "--cm", "3.5x4.5", "--dpi", "300", "--kb", "100"]);
    assert!(ok);
    assert!(out.contains("\"w\":413,\"h\":531") && out.contains("\"limit\":100000"), "{out}");
    let (ok, out, _) = run(&["plan", "custom", "--px", "600x600"]);
    assert!(ok && out.contains("\"w\":600,\"h\":600"), "{out}");
    let (ok, _, err) = run(&["plan", "custom", "--px", "1x1"]);
    assert!(!ok && err.contains("픽셀은 16에서 8000 사이"), "{err}");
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
