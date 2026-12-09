//! The `vidshrink` command line: commands, JSON lines and exit codes (CLI.md).
use std::path::{Path, PathBuf};
use std::process::Command;

fn fx(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/vidshrink/tests/fixtures").join(name)
}

fn run(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vidshrink")).args(args).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

fn p(name: &str) -> String {
    fx(name).to_string_lossy().into_owned()
}

#[test]
fn info_plan_check() {
    let (c, out, _) = run(&["info", &p("portrait.mp4"), &p("silent.mp4")]);
    assert_eq!(c, 0);
    assert!(out.contains("180×320 (stored 320×180, turned 270°)") && out.contains("no sound"), "{out}");
    let (c, out, _) = run(&["info", "--json", &p("hevc.mov")]);
    assert_eq!(c, 0);
    assert!(out.contains("\"rule\":\"vidshrink/hevc\"") && out.contains("Most Compatible"), "{out}");
    let me = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cli.rs");
    let (c, out, _) = run(&["info", "--json", &me.to_string_lossy()]);
    assert_eq!(c, 1);
    assert!(out.contains("\"ok\":false") && out.contains("not an MP4"), "{out}");

    let (c, out, _) = run(&["plan", &p("land.mp4"), "--size", "0.05"]);
    assert_eq!(c, 0, "{out}");
    assert!(out.contains("320×180 H.264 (original size)"), "{out}");
    let (c, out, _) = run(&["plan", "--json", &p("land.mp4"), "--size", "0.02"]);
    assert_eq!(c, 1);
    assert!(out.contains("vidshrink/too-small") && out.contains("\"verdict\":\"too_small\""), "{out}");
    let (c, out, _) = run(&["plan", "--json", &p("land.mp4"), "--size", "10"]);
    assert_eq!(c, 0);
    assert!(out.contains("already_small"), "{out}");
    let (c, _, err) = run(&["plan", &p("land.mp4"), "--size", "1", "--quality", "low"]);
    assert_eq!(c, 2, "{err}");

    // a file with its index in front against itself keeps every promise
    let (c, out, _) = run(&["check", "--json", &p("frag.mp4"), &p("frag.mp4"), "--size", "1"]);
    assert_eq!(c, 0, "{out}");
    assert!(out.contains("\"sound_same\":true"), "{out}");
    // ffmpeg's own output keeps the index at the end: not a result vidshrink would give
    let (c, out, _) = run(&["check", "--json", &p("land.mp4"), &p("land.mp4")]);
    assert_eq!(c, 1);
    assert!(out.contains("vidshrink/index-at-end"), "{out}");
    // a different rotation, an HEVC "result", a size over the limit
    let (c, out, _) = run(&["check", "--json", &p("land.mp4"), &p("portrait.mp4")]);
    assert_eq!(c, 1);
    assert!(out.contains("vidshrink/rotation"), "{out}");
    let (c, out, _) = run(&["check", "--json", &p("land.mp4"), &p("hevc.mov")]);
    assert_eq!(c, 1);
    assert!(out.contains("vidshrink/not-h264"), "{out}");
    let (c, out, _) = run(&["check", &p("land.mp4"), &p("land.mp4"), "--size", "0.01"]);
    assert_eq!(c, 1);
    assert!(out.contains("over the limit"), "{out}");
    let (c, _, _) = run(&["check", &p("land.mp4")]);
    assert_eq!(c, 2);
    let (c, _, _) = run(&["frobnicate"]);
    assert_eq!(c, 2);
    println!("cli: info, plan, check and exit codes ok");
}
