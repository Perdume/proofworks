//! The CLI: the same bytes as the shared cases, the scan's DPI kept by default,
//! inspect, and errors in words: exit 1 for a picture it cannot use, 2 for usage.
use std::process::Command;

const APP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/stampcut/tests/");

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("stampcut-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_stampcut")).args(args).output().unwrap()
}

#[test]
fn same_bytes_as_the_cases() {
    let fix = format!("{APP}fixtures/");
    for (case, args) in [
        ("round-18mm-300dpi", vec!["seal-round-scan.png", "--mm", "18", "--dpi", "300"]),
        // no --dpi: the scan's pHYs (300) is kept and the pixel size unchanged
        ("round-as-scanned", vec!["seal-round-scan.png"]),
        ("square-red-24mm-300dpi", vec!["seal-square-photo.png", "--ink", "red", "--mm", "24", "--dpi", "300"]),
        (
            "round-crop-turned-hard",
            vec![
                "seal-round-scan.png",
                "--crop",
                "40,20,330,300",
                "--rotate",
                "90",
                "--threshold",
                "100",
                "--softness",
                "0",
                "--no-flatten",
                "--mm",
                "24",
                "--dpi",
                "600",
            ],
        ),
    ] {
        let out = tmp(&format!("{case}.png"));
        let mut a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        a[0] = format!("{fix}{}", a[0]);
        a.push("-o".into());
        a.push(out.to_string_lossy().into());
        a.push("--json".into());
        let r = Command::new(env!("CARGO_BIN_EXE_stampcut")).args(&a).output().unwrap();
        assert!(r.status.success(), "{case}: {}", String::from_utf8_lossy(&r.stderr));
        let json = String::from_utf8_lossy(&r.stdout);
        assert!(json.starts_with("{\"input\":") && json.contains("\"ok\":true,\"findings\":["), "{case}: {json}");
        assert!(json.contains("\"dpi\":"), "{case}: JSON printed");
        let want = std::fs::read(format!("{APP}expected/{case}.png")).unwrap();
        assert!(std::fs::read(&out).unwrap() == want, "{case}: CLI output differs from expected/{case}.png");
    }
}

#[test]
fn inspect_and_errors() {
    let r = cli(&["inspect", &format!("{APP}fixtures/seal-square-photo.jpg")]);
    assert!(r.status.success());
    assert!(String::from_utf8_lossy(&r.stdout).contains("\"format\":\"jpeg\""));
    let r = cli(&[&format!("{APP}fixtures/seal-square-photo.jpg")]);
    assert_eq!(r.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&r.stderr).contains("not a PNG"));
    let r = cli(&[&format!("{APP}fixtures/seal-square-photo.jpg"), "--json", "-o", &tmp("y.png").to_string_lossy()]);
    assert_eq!(r.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&r.stdout).contains("\"ok\":false,\"findings\":[{\"rule\":\"stampcut/not-png\""));
    let r = cli(&[
        &format!("{APP}fixtures/seal-round-scan.png"),
        "--mm",
        "18",
        "--dpi",
        "0",
        "-o",
        &tmp("x.png").to_string_lossy(),
    ]);
    assert_eq!(r.status.code(), Some(2));
    let r = cli(&["--frobnicate"]);
    assert_eq!(r.status.code(), Some(2));
    assert!(cli(&["--help"]).status.success());
}
