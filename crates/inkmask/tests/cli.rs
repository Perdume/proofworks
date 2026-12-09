//! The command line: formats, options, report and exit codes.
mod common;
use common::*;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_inkmask"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("inkmask-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn ppm(s: &Scene) -> Vec<u8> {
    let mut v = format!("P6\n# a comment\n{} {}\n255\n", s.w, s.h).into_bytes();
    v.extend(s.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
    v
}

#[test]
fn formats_report_and_options() {
    let s = scene(Kind::Round, 3);
    let o = inkmask::extract(s.w as u32, s.h as u32, &s.rgba, &inkmask::Options::default()).unwrap();
    let input = tmp("in.ppm");
    std::fs::write(&input, ppm(&s)).unwrap();

    // PPM in, PAM out, JSON report
    let out = tmp("out.pam");
    let r = bin().args([input.to_str().unwrap(), out.to_str().unwrap(), "--json"]).output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let json = String::from_utf8(r.stdout).unwrap();
    let head = format!("{{\"input\":{:?},\"ok\":true,\"findings\":[],", input.to_str().unwrap());
    assert!(json.starts_with(&head), "{json}");
    let (x, y, w, h) = o.bbox.unwrap();
    assert!(json.contains(&format!("\"bbox\":[{x},{y},{w},{h}]")), "{json}");
    assert!(json.contains(&format!("\"ink_pixels\":{}", o.ink_pixels)), "{json}");
    assert!(json.contains(&format!("\"ink\":\"#{:02x}{:02x}{:02x}\"", o.ink[0], o.ink[1], o.ink[2])), "{json}");
    let pam = std::fs::read(&out).unwrap();
    let head = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", s.w, s.h);
    assert!(pam.starts_with(head.as_bytes()));
    assert_eq!(&pam[head.len()..], &o.rgba[..], "CLI output equals the library's");

    // PAM RGBA in (the scene itself), stdout out, --trim
    let mut pam_in =
        format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", s.w, s.h).into_bytes();
    pam_in.extend_from_slice(&s.rgba);
    let mut child = bin()
        .args(["-", "-", "--trim", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(&pam_in).unwrap();
    let r = child.wait_with_output().unwrap();
    assert!(r.status.success());
    let trimmed = format!("P7\nWIDTH {w}\nHEIGHT {h}\n");
    assert!(r.stdout.starts_with(trimmed.as_bytes()));
    assert!(String::from_utf8_lossy(&r.stderr).contains("\"ink_pixels\""), "report on stderr when output is stdout");

    // --mask: PGM of the alpha; options reach the engine
    let mask = tmp("mask.pgm");
    let r = bin()
        .args([input.to_str().unwrap(), mask.to_str().unwrap(), "--mask", "--ink", "#c81e28", "--softness", "0"])
        .args(["--threshold", "140", "--min-speck", "0", "--no-flatten", "--recolor", "000000"])
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let opts = inkmask::Options {
        ink: inkmask::Ink::Rgb([0xc8, 0x1e, 0x28]),
        threshold: Some(140),
        softness: 0,
        flatten: false,
        min_speck: Some(0),
        recolor: Some([0, 0, 0]),
    };
    let o = inkmask::extract(s.w as u32, s.h as u32, &s.rgba, &opts).unwrap();
    let pgm = std::fs::read(&mask).unwrap();
    let head = format!("P5\n{} {}\n255\n", s.w, s.h);
    let alpha: Vec<u8> = o.rgba.chunks_exact(4).map(|p| p[3]).collect();
    assert_eq!(&pgm[head.len()..], &alpha[..]);

    // grey PGM in
    let mut pgm_in = format!("P5\n{} {}\n255\n", s.w, s.h).into_bytes();
    pgm_in.extend(s.rgba.chunks_exact(4).map(|p| p[1]));
    let g = tmp("grey.pgm");
    std::fs::write(&g, pgm_in).unwrap();
    assert!(bin().args([g.to_str().unwrap(), tmp("g.pam").to_str().unwrap()]).status().unwrap().success());
    println!("cli: PPM, PAM and PGM in; PAM, PGM mask, trim and JSON out; output equals the library's");
}

#[test]
fn exit_codes() {
    let code = |args: &[&str]| bin().args(args).output().unwrap().status.code();
    assert_eq!(code(&["--help"]), Some(0));
    assert_eq!(code(&["--version"]), Some(0));
    // No arguments reads standard input, here empty: not a picture.
    assert_eq!(code(&[]), Some(1));
    // A file that cannot be opened is an I/O error.
    assert_eq!(code(&["a"]), Some(2));
    assert_eq!(code(&["--bogus", "a", "b"]), Some(2));
    assert_eq!(code(&["--softness", "101", "a", "b"]), Some(2));
    assert_eq!(code(&["--ink", "purple", "a", "b"]), Some(2));
    assert_eq!(code(&["--threshold"]), Some(2));
    let missing = tmp("nope.ppm");
    assert_eq!(code(&[missing.to_str().unwrap(), "-"]), Some(2));
    assert_eq!(code(&["--", missing.to_str().unwrap()]), Some(2));
    for (name, data) in [
        ("empty", &b""[..]),
        ("png", &b"\x89PNG\r\n\x1a\n"[..]),
        ("short", &b"P6\n4 4\n255\n\x00\x00"[..]),
        ("16bit", &b"P6\n1 1\n65535\n\x00\x00\x00\x00\x00\x00"[..]),
        ("zero", &b"P6\n0 4\n255\n"[..]),
        ("huge", &b"P6\n100000 100000\n255\n"[..]),
        ("pam", &b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 9\nMAXVAL 255\nENDHDR\n"[..]),
        ("pamnoend", &b"P7\nWIDTH 1\nHEIGHT 1\n"[..]),
    ] {
        let p = tmp(name);
        std::fs::write(&p, data).unwrap();
        assert_eq!(code(&[p.to_str().unwrap(), "-"]), Some(1), "{name}");
    }
    println!("cli: exit 0 done, 1 not a picture inkmask reads, 2 bad usage or I/O error");
}
