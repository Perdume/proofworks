//! The `unorm` command line: exit codes, help, and each command on the
//! examples the README uses.
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const HAN_NFD: &str = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}";

fn unorm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_unorm"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn unorm_stdin(args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_unorm"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

#[test]
fn help_version_and_usage_errors() {
    let o = unorm(&["--help"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("unorm: Unicode normalization"));
    let o = unorm(&["check", "--help"]);
    assert_eq!(o.status.code(), Some(0));
    let o = unorm(&["--version"]);
    assert_eq!(out(&o), format!("unorm {}\n", env!("CARGO_PKG_VERSION")));
    let o = unorm(&["nfc", "--", "-x", "--json"]);
    assert_eq!(out(&o), "-x\n--json\n");
    let o = unorm(&["check", "--no-such-option"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "unorm: unknown option '--no-such-option'\nTry 'unorm --help'.\n"
    );
    let o = unorm(&["frobnicate"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "unorm: unknown command 'frobnicate'\nTry 'unorm --help'.\n"
    );
    let o = unorm(&["check", "-f", "nfx", "a"]);
    assert_eq!(o.status.code(), Some(2));
    // No arguments and no terminal: a usage error, not a hang.
    let o = unorm(&[]);
    assert_eq!(o.status.code(), Some(2));
    let o = unorm(&["compare", "a"]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn normalize_commands() {
    let o = unorm(&["nfc", HAN_NFD]);
    assert_eq!(out(&o), "한글\n");
    let o = unorm(&["nfd", "-u", "한"]);
    assert_eq!(out(&o), "U+1112 U+1161 U+11AB\n");
    let o = unorm(&["nfkc", "㈜ＡＢＣ①"]);
    assert_eq!(out(&o), "(주)ABC1\n");
    // Standard input is normalized as a whole, newlines and all.
    let o = unorm_stdin(&["nfc"], &format!("{HAN_NFD}.txt\nabc\n"));
    assert_eq!(out(&o), "한글.txt\nabc\n");
    let o = unorm_stdin(&["nfc"], "\u{FF}\u{FE}");
    assert_eq!(out(&o), "\u{FF}\u{FE}");
}

#[test]
fn check_and_compare() {
    let o = unorm(&["check", "한글"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("ok "));
    let o = unorm(&["check", "한글", HAN_NFD]);
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(
        text.lines().nth(1).unwrap().starts_with("not-NFC"),
        "{text}"
    );
    assert!(text.contains("-> NFC: U+D55C U+AE00"), "{text}");
    let o = unorm(&["check", "-f", "nfd", HAN_NFD]);
    assert_eq!(o.status.code(), Some(0));
    let o = unorm(&["check", "--json", HAN_NFD]);
    let j = out(&o);
    assert!(j.starts_with("{\"input\":"), "{j}");
    assert!(
        j.contains("\"nfc\":false,\"nfd\":true,\"nfkc\":false,\"nfkd\":true"),
        "{j}"
    );
    assert!(j.contains("\"normalized\":\"한글\""), "{j}");
    assert_eq!(j.lines().count(), 1);

    let o = unorm(&["compare", "한글", HAN_NFD]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("canonical:"));
    let o = unorm(&["compare", "ﬁle", "file"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).starts_with("compatibility:"));
    let o = unorm(&["compare", "a", "a"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("identical:"));
    let o = unorm(&["compare", "--json", "a", "b"]);
    let j = out(&o);
    assert!(
        j.starts_with("{\"input\":[\"a\",\"b\"],\"ok\":false,\"verdict\":\"different\""),
        "{j}"
    );
}

#[test]
fn explain_command() {
    let o = unorm(&["explain", "-f", "nfkc", "㈜"]);
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(text.contains("U+321C  ccc 0   compat"), "{text}");
    assert!(
        text.contains("NFKC: bytes 0..3 U+321C -> U+0028 U+C8FC U+0029 (decomposes)"),
        "{text}"
    );
    let o = unorm(&["explain", "a"]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).ends_with("NFC: already in NFC\n"));
    let o = unorm(&["explain", "--json", HAN_NFD]);
    let j = out(&o);
    assert!(j.contains("\"ok\":false"), "{j}");
    assert!(j.contains("\"rule\":\"unorm/composes\""), "{j}");
    let o = unorm(&["nfkc", "--json", "ﬁ", "a"]);
    assert_eq!(o.status.code(), Some(0));
    let j = out(&o);
    assert!(
        j.starts_with(
            "{\"input\":\"ﬁ\",\"ok\":true,\"form\":\"NFKC\",\"changed\":true,\"normalized\":\"fi\""
        ),
        "{j}"
    );
    assert_eq!(j.lines().count(), 2);
}

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn names_report_and_fix() {
    let d = scratch("unorm-names");
    std::fs::write(d.join(format!("{HAN_NFD}.txt")), "mac").unwrap();
    std::fs::write(d.join("ok.txt"), "").unwrap();
    std::fs::create_dir(d.join("sub")).unwrap();
    std::fs::write(d.join("sub").join("카페.txt"), "nfc").unwrap();
    std::fs::write(
        d.join("sub").join(format!("{}.txt", unorm::nfd("카페"))),
        "nfd",
    )
    .unwrap();

    let o = unorm(&["names", d.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(text.contains("not NFC (U+1112 U+1161 U+11AB"), "{text}");
    assert!(!text.contains("카페"), "not recursive: {text}");
    assert!(
        text.ends_with("names: 3 checked, 1 not NFC, 0 collisions\n"),
        "{text}"
    );

    let o = unorm(&["names", "-r", "--fix", d.to_str().unwrap()]);
    let text = out(&o);
    assert!(text.contains("same name as '카페.txt' after NFC"), "{text}");
    assert!(
        text.ends_with("names: 5 checked, 2 not NFC, 1 collisions, 1 renamed, 1 skipped\n"),
        "{text}"
    );
    assert_eq!(o.status.code(), Some(1), "the collision is still there");
    assert_eq!(std::fs::read_to_string(d.join("한글.txt")).unwrap(), "mac");
    // The colliding NFD name was left alone, and the NFC one kept its content.
    assert_eq!(
        std::fs::read_to_string(d.join("sub").join("카페.txt")).unwrap(),
        "nfc"
    );

    let o = unorm(&["names", "--json", d.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(out(&o), "");
}

#[test]
fn batch_and_conformance() {
    let o = unorm_stdin(&["batch"], "1112 1161 11AB\n212B\n");
    assert_eq!(
        out(&o),
        "D55C;1112 1161 11AB;D55C;1112 1161 11AB\n00C5;0041 030A;00C5;0041 030A\n"
    );
    let o = unorm_stdin(&["batch"], "ZZZ\n");
    assert_eq!(o.status.code(), Some(1));
    let o = unorm(&[
        "conformance",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/NormalizationTest.txt"
        ),
    ]);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("NormalizationTest 18.0.0: 20171 lines"));
}
