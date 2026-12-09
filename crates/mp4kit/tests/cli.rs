//! The command line: every subcommand on a fixture, and the exit codes.
mod common;
use common::*;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_mp4kit")).args(args).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn subcommands() {
    let f = dir().join("rotate90.mp4");
    let f = f.to_str().unwrap();
    let (c, out, _) = run(&["info", f]);
    assert_eq!(c, 0);
    for want in [
        "\"codec\":\"avc1.64000a\"",
        "\"rotation\":270",
        "\"codec\":\"mp4a.40.2\"",
        "\"sample_rate\":44100",
        "\"moov_first\":false",
    ] {
        assert!(out.contains(want), "info lacks {want}: {out}");
    }
    let (c, out, _) = run(&["packets", f]);
    assert_eq!(c, 0);
    let recorded = std::fs::read_to_string(dir().join("rotate90.packets")).unwrap();
    // same rows; ffprobe interleaves streams in file order, the CLI lists them per stream
    let mut a: Vec<&str> = out.lines().collect();
    let mut b: Vec<&str> = recorded.lines().collect();
    a.sort();
    b.sort();
    assert_eq!(a, b);
    let (c, out, _) = run(&["samples", f, "1"]);
    assert_eq!(c, 0);
    assert_eq!(out.lines().count(), 88);
    assert!(out.lines().all(|l| l.starts_with("1\t") && l.ends_with("\t1")));
    let tmp = std::env::temp_dir().join(format!("mp4kit-cli-{}.mp4", std::process::id()));
    let t = tmp.to_str().unwrap();
    let (c, _, err) = run(&["remux", f, t]);
    assert_eq!(c, 0, "{err}");
    let d = std::fs::read(&tmp).unwrap();
    assert_eq!(top_level(&d), ["ftyp", "moov", "mdat"]);
    let (c, out, _) = run(&["info", t]);
    assert_eq!(c, 0);
    assert!(out.contains("\"rotation\":270") && out.contains("\"moov_first\":true"));
    let (c, out2, _) = run(&["packets", t]);
    assert_eq!(c, 0);
    let strip = |s: &str| {
        s.lines()
            .map(|l| {
                l.split(',')
                    .filter(|_| true)
                    .enumerate()
                    .filter(|(i, _)| *i != 4)
                    .map(|(_, x)| x)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
    };
    let (_, out1, _) = run(&["packets", f]);
    assert_eq!(strip(&out1), strip(&out2));
    let (c, _, _) = run(&["remux", f, t, "--gap", "100000"]);
    assert_eq!(c, 0);
    let d2 = std::fs::read(&tmp).unwrap();
    assert_eq!(top_level(&d2), ["ftyp", "moov", "free", "mdat"]);
    assert_eq!(d2.len(), d.len() + 100_000);
    // standard input and output
    let data = std::fs::read(f).unwrap();
    let piped = |args: &[&str]| {
        use std::io::Write;
        let mut c = Command::new(env!("CARGO_BIN_EXE_mp4kit"))
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin.take().unwrap().write_all(&data).unwrap();
        c.wait_with_output().unwrap()
    };
    let o = piped(&["packets", "-"]);
    assert!(o.status.success());
    assert_eq!(String::from_utf8_lossy(&o.stdout), out1);
    let o = piped(&["remux", "-", "-"]);
    assert!(o.status.success());
    assert_eq!(o.stdout, d, "remux to standard output differs from remux to a file");
    let _ = std::fs::remove_file(&tmp);
    println!("cli: info, samples, packets (= recorded ffprobe rows), remux (+ --gap), - for stdin and stdout");
}

#[test]
fn exit_codes() {
    let (c, out, _) = run(&["--help"]);
    assert_eq!(c, 0);
    assert!(out.contains("usage:"));
    let (c, out, _) = run(&["-V"]);
    assert_eq!(c, 0);
    assert!(out.starts_with("mp4kit "));
    assert_eq!(run(&["info", "--help"]).0, 0);
    let (c, out, err) = run(&["info", "--no-such-option", "x"]);
    assert_eq!((c, out.as_str()), (2, ""));
    assert!(
        err.starts_with("mp4kit: unknown option '--no-such-option'") && err.contains("Try 'mp4kit --help'."),
        "{err}"
    );
    assert_eq!(run(&["info", "a", "--gap", "5"]).0, 2);
    assert_eq!(run(&["remux", "a", "b", "--gap", "x"]).0, 2);
    assert_eq!(run(&[]).0, 2);
    assert_eq!(run(&["info"]).0, 2);
    assert_eq!(run(&["frobnicate", "x"]).0, 2);
    assert_eq!(run(&["info", "/nonexistent/file.mp4"]).0, 2);
    let junk = std::env::temp_dir().join(format!("mp4kit-junk-{}.bin", std::process::id()));
    std::fs::write(&junk, b"this is not a movie at all, just some text").unwrap();
    let (c, _, err) = run(&["info", junk.to_str().unwrap()]);
    assert_eq!(c, 1);
    assert!(err.contains("not an MP4"), "{err}");
    // a recording cut before its moov was written
    let f = std::fs::read(dir().join("h264-nob-aac.mp4")).unwrap();
    std::fs::write(&junk, &f[..f.len() / 2]).unwrap();
    let (c, _, err) = run(&["info", junk.to_str().unwrap()]);
    assert_eq!(c, 1);
    assert!(err.contains("no movie header"), "{err}");
    let _ = std::fs::remove_file(&junk);
    println!("cli: exit codes 0 / 1 (not MP4, no moov) / 2 (usage, missing file)");
}
