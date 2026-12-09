//! The command line: subcommands, options, exit status 0 / 1 / 2.
mod common;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_jpegmeta")).args(args).output().unwrap();
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn cli() {
    let tmp = std::env::temp_dir().join(format!("jpegmeta-cli-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let fx = common::dir();
    let phone = fx.join("phone-samsung.jpg");
    let phone = phone.to_str().unwrap();

    let (c, out, _) = run(&["inspect", phone]);
    assert_eq!(c, 0);
    assert!(out.contains("format\tjpeg") && out.contains("orientation\t6") && out.contains("gps\ttrue"), "{out}");
    assert!(out.contains("position\t37.566535,126.977969"), "{out}");
    let (c, out, _) = run(&["inspect", "--json", phone]);
    assert_eq!(c, 0);
    assert!(
        out.starts_with("{\"input\":") && out.contains("\"ok\":true,\"findings\":[],\"format\":\"jpeg\",\"width\":64,\"height\":48,")
            && out.contains("\"has_gps\":true"),
        "{out}"
    );

    let clean = tmp.join("clean.jpg");
    let (c, _, err) = run(&["strip", phone, clean.to_str().unwrap()]);
    assert_eq!(c, 0, "{err}");
    assert!(err.contains("removed\t2\t") && err.contains("notice\tOrientationDropped(6)"), "{err}");
    let (_, out, _) = run(&["inspect", clean.to_str().unwrap()]);
    assert!(out.contains("gps\tfalse") && out.contains("orientation\t-"), "{out}");

    let loc = tmp.join("loc.jpg");
    let (c, _, err) = run(&["strip", "--location-only", phone, loc.to_str().unwrap()]);
    assert_eq!(c, 0, "{err}");
    assert!(err.contains("edited\t2\t") && !err.contains("GpsRemains"), "{err}");
    let (_, out, _) = run(&["inspect", loc.to_str().unwrap()]);
    assert!(out.contains("gps\tfalse") && out.contains("orientation\t6") && out.contains("thumbnail\ttrue"), "{out}");

    let (c, a, _) = run(&["pixels", phone]);
    let (_, b, _) = run(&["pixels", loc.to_str().unwrap()]);
    assert_eq!(c, 0);
    assert_eq!(a, b);

    let dpi = tmp.join("dpi.png");
    let (c, _, err) = run(&["dpi", "300", fx.join("meta.png").to_str().unwrap(), dpi.to_str().unwrap()]);
    assert_eq!(c, 0, "{err}");
    let (_, out, _) = run(&["inspect", dpi.to_str().unwrap()]);
    assert!(out.contains("dpi\t300.00x300.00\tPhys"), "{out}");

    let o = Command::new(env!("CARGO_BIN_EXE_jpegmeta"))
        .args([
            "strip",
            "--exif=keep",
            "--keep-xmp",
            "--keep-iptc",
            "--keep-comments",
            "--keep-trailer",
            "--keep-other",
            phone,
            "-",
        ])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(o.stdout, std::fs::read(phone).unwrap(), "keeping everything copies the file to stdout");

    // 1: rejected input; 2: usage or I/O
    let junk = tmp.join("junk.bin");
    std::fs::write(&junk, b"not a picture").unwrap();
    assert_eq!(run(&["inspect", junk.to_str().unwrap()]).0, 1);
    assert_eq!(run(&["strip", fx.join("header-only.heic").to_str().unwrap(), "-"]).0, 1);
    assert_eq!(run(&["dpi", "300", fx.join("lossy.webp").to_str().unwrap(), "-"]).0, 1);
    assert_eq!(run(&["inspect", "/nonexistent/x.jpg"]).0, 2);
    assert_eq!(run(&["strip", "--frobnicate", phone, "-"]).0, 2);
    assert_eq!(run(&["dpi", "0x", phone, "-"]).0, 2);
    assert_eq!(run(&[]).0, 2);
    let (c, out, _) = run(&["--help"]);
    assert!(c == 0 && out.contains("usage:"));
    let (c, out, _) = run(&["-V"]);
    assert!(c == 0 && out.starts_with("jpegmeta "));
    std::fs::remove_dir_all(&tmp).ok();
    println!("cli: inspect, inspect --json, strip (modes and keep flags), dpi, pixels, exit codes 0/1/2");
}
