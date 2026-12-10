//! The `textmeasure` command line: conventions (help, version, usage errors,
//! exit codes, JSON Lines) and each command.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&[u8]>) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_textmeasure"));
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn help_and_version() {
    for flag in ["-h", "--help"] {
        let (code, out, err) = run(&[flag], None);
        assert_eq!(code, 0);
        assert!(out.starts_with("textmeasure: count text"), "{out}");
        assert!(err.is_empty());
    }
    let (code, out, _) = run(&["scan", "--help"], None);
    assert_eq!((code, out.contains("usage:")), (0, true));
    let (code, out, _) = run(&["-V"], None);
    assert_eq!((code, out.as_str()), (0, concat!("textmeasure ", env!("CARGO_PKG_VERSION"), "\n")));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["--no-such-option"][..],
        &["fit", "x"],
        &["--unit", "utf16", "x"],
        &["--max", "3", "x"],
        &["--unit", "furlongs", "--max", "1", "x"],
        &["--max", "-1", "--unit", "utf8", "x"],
        &["scan", "--unit", "utf8", "--max", "1", "x"],
        &["-f"],
    ] {
        let (code, out, err) = run(args, None);
        assert_eq!(code, 2, "{args:?}");
        assert!(out.is_empty());
        assert!(err.starts_with("textmeasure: "), "{err}");
        assert!(err.ends_with("Try 'textmeasure --help'.\n"), "{err}");
    }
    let (code, _, err) = run(&["-f", "/no/such/file"], None);
    assert_eq!(code, 2);
    assert!(err.starts_with("textmeasure: /no/such/file: "), "{err}");
}

#[test]
fn count_human() {
    let (code, out, _) = run(&["👨‍👩‍👧 가족"], None);
    assert_eq!(code, 0);
    let rows: Vec<&str> = out.lines().map(|l| l.split_whitespace().take(2).last().unwrap()).collect();
    assert_eq!(rows, ["\"👨‍👩‍👧", "25", "11", "8", "4", "7"]);
    let (_, out, _) = run(&["count", "a\tb\u{200B}"], None);
    assert!(out.contains("width        -     has control characters; 2 cells without them"), "{out}");
    assert!(out.contains("hidden       1 "), "{out}");
    assert!(out.contains("\"a\\tb\\u{200B}\""), "{out}");
}

#[test]
fn count_json_and_limit() {
    let (code, out, _) = run(&["--json", "--unit", "js", "--max", "2", "ab", "abc"], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"ab\",\"ok\":true,\"utf8\":2,\"utf16\":2,"), "{}", lines[0]);
    assert!(
        lines[0].ends_with("\"limit\":{\"unit\":\"utf16\",\"max\":2,\"length\":2},\"findings\":[]}"),
        "{}",
        lines[0]
    );
    assert!(lines[1].contains("\"ok\":false"));
    assert!(lines[1].contains("\"rule\":\"textmeasure/over-limit\""));
    assert!(lines[1].contains("\"message\":\"utf16 3 is over 2 by 1\""));
    let (code, out, _) = run(&["--unit", "width", "--max", "4", "안녕"], None);
    assert_eq!(code, 0);
    assert!(out.contains("limit        ok    width 4 <= 4"), "{out}");
    let (code, out, _) = run(&["--unit", "width", "--max", "4", "a\nb"], None);
    assert_eq!(code, 1);
    assert!(out.contains("cannot be measured"), "{out}");
}

#[test]
fn json_escapes_every_line_break() {
    let (code, out, _) = run(&["--json", "--", "a\"\\\n\r\t\u{1}\u{7f}\u{2028}\u{2029}"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1);
    assert!(out.starts_with("{\"input\":\"a\\\"\\\\\\n\\r\\t\\u0001\\u007f\\u2028\\u2029\""), "{out}");
}

#[test]
fn stdin_is_one_text_or_lines() {
    let (code, out, _) = run(&["--json"], Some("hi\n".as_bytes()));
    assert_eq!(code, 0);
    assert!(out.contains("\"utf8\":3,"), "{out}");
    assert!(out.contains("\"line_breaks\":1,"), "{out}");
    let (code, out, _) = run(&["--json", "--lines"], Some("hi\r\n\n  \n안녕\n".as_bytes()));
    assert_eq!(code, 0);
    let utf8: Vec<&str> =
        out.lines().map(|l| l.split("\"utf8\":").nth(1).unwrap().split(',').next().unwrap()).collect();
    assert_eq!(utf8, ["2", "6"]);
    let (code, out, _) = run(&["--json"], None); // </dev/null: one empty text
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"input\":\"\",\"ok\":true,\"utf8\":0,"), "{out}");
    let (code, _, err) = run(&[], Some(&[0x61, 0xFF, 0x62]));
    assert_eq!(code, 2);
    assert!(err.contains("not UTF-8 (first invalid byte at offset 1)"), "{err}");
}

#[test]
fn files() {
    let dir = std::env::temp_dir().join(format!("textmeasure-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("t.txt");
    std::fs::write(&p, "한글\n").unwrap();
    let ps = p.to_str().unwrap();
    let (code, out, _) = run(&["--json", "-f", ps], None);
    assert_eq!(code, 0);
    // The path as a JSON string: a Windows path's backslashes are escaped.
    let ps_json = ps.replace('\\', "\\\\");
    assert!(out.starts_with(&format!("{{\"input\":\"{ps_json}\",\"ok\":true,\"utf8\":7,")), "{out}");
    let (code, out, _) = run(&["fit", "--unit", "utf8", "--max", "4", "--lines", "-f", ps], None);
    assert_eq!((code, out.as_str()), (1, "한\n"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn graphemes_cmd() {
    let (code, out, _) = run(&["graphemes", "e\u{301}👍🏽"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 2);
    assert!(out.lines().nth(1).unwrap().ends_with("w2   U+1F44D U+1F3FD"), "{out}");
    let (_, out, _) = run(&["graphemes", "--json", "가👍🏽"], None);
    assert_eq!(
        out,
        "{\"input\":\"가👍🏽\",\"ok\":true,\"graphemes\":[{\"text\":\"가\",\"code_points\":[\"U+AC00\"],\"byte\":0,\"utf16\":0,\"width\":2},{\"text\":\"👍🏽\",\"code_points\":[\"U+1F44D\",\"U+1F3FD\"],\"byte\":3,\"utf16\":1,\"width\":2}],\"findings\":[]}\n"
    );
}

#[test]
fn scan_cmd() {
    let (code, out, _) = run(&["scan", "clean 👨‍👩‍👧"], None);
    assert_eq!(code, 0);
    assert!(out.ends_with("nothing hidden\n"), "{out}");
    let (code, out, _) = run(&["scan", "pay\u{200B}pal\u{202E}"], None);
    assert_eq!(code, 1);
    assert!(
        out.starts_with("invisible          U+200B ZERO WIDTH SPACE: invisible character (index 3, utf16 3, byte 3)\n"),
        "{out}"
    );
    let (code, out, _) = run(&["scan", "--json", "x\u{E0068}\u{E0069}"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"ok\":false,\"hidden_tag_text\":\"hi\""), "{out}");
    assert!(out.contains("{\"rule\":\"textmeasure/tag\",\"severity\":\"high\",\"message\":\"U+E0068 TAG LATIN SMALL LETTER H: tag character: invisible ASCII\",\"code_point\":\"U+E0068\",\"index\":1,\"utf16\":1,\"byte\":1}"), "{out}");
}

#[test]
fn fit_cmd() {
    let (code, out, _) = run(&["fit", "--unit", "utf16", "--max", "5", "가나다👍🏽라"], None);
    assert_eq!((code, out.as_str()), (1, "가나다\n"));
    let (code, out, _) = run(&["fit", "--unit", "graphemes", "--max", "9", "가나다"], None);
    assert_eq!((code, out.as_str()), (0, "가나다\n"));
    let (code, out, _) = run(&["fit", "--json", "--unit", "width", "--max", "3", "가나다"], None);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "{\"input\":\"가나다\",\"ok\":false,\"unit\":\"width\",\"max\":3,\"kept\":\"가\",\"length\":2,\"end_byte\":3,\"end_utf16\":1,\"end_index\":1,\"dropped_graphemes\":2,\"stopped_at_control\":false,\"stopped_at\":null,\"findings\":[]}\n"
    );
    let (code, out, _) = run(&["fit", "--json", "--unit", "cp949", "--max", "10", "가나😀다"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"kept\":\"가나\",\"length\":4,"), "{out}");
    assert!(out.contains("\"stopped_at\":{\"byte\":6,\"code_point\":\"U+1F600\"}"), "{out}");
    // X: a URL is kept whole (23) or not at all; --max defaults to 280.
    let (code, out, _) =
        run(&["fit", "--unit", "x", "--max", "27", "see https://example.com/a/very/long/path ok"], None);
    assert_eq!((code, out.as_str()), (1, "see https://example.com/a/very/long/path\n"));
    let long = "가".repeat(200);
    let (code, out, _) = run(&["fit", "--unit", "x", &long], None);
    assert_eq!((code, out.trim_end().chars().count()), (1, 140));
    let (code, out, _) = run(&["fit", "--unit", "sms", &"a".repeat(200)], None);
    assert_eq!((code, out.trim_end().len()), (1, 160));
}

#[test]
fn platform_units_in_count() {
    // X: 280 by default, URLs 23.
    let (code, out, _) = run(&["--json", "--unit", "x", "Hi http://test.co"], None);
    assert_eq!(code, 0);
    assert!(
        out.contains("\"limit\":{\"unit\":\"x\",\"max\":280,\"length\":26},\"x\":{\"weighted_length\":26,"),
        "{out}"
    );
    let (code, out, _) = run(&["--unit", "x", &"가".repeat(141)], None);
    assert_eq!(code, 1);
    assert!(out.contains("limit        OVER  x 282 is over 280 by 2"), "{out}");
    let (code, out, _) = run(&["--json", "--unit", "x", "a\u{FFFE}"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"rule\":\"textmeasure/x-invalid-character\""), "{out}");
    // SMS: one message by default; one emoji switches to UCS-2 (70).
    let (code, out, _) = run(&["--json", "--unit", "sms", &("a".repeat(69) + "😀")], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"sms\":{\"encoding\":\"UCS-2\",\"units\":71,\"segments\":2,"), "{out}");
    assert!(out.contains("\"message\":\"sms 2 messages is over 1 by 1\""), "{out}");
    // CP949 and EUC-KR bytes, and the characters they lack.
    let (code, out, _) = run(&["--unit", "cp949", "--max", "6", "똠양꿍"], None);
    assert_eq!(code, 0, "{out}");
    let (code, out, _) = run(&["--json", "--unit", "euc_kr", "--max", "6", "똠양꿍"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"rule\":\"textmeasure/not-in-euc-kr\""), "{out}");
    assert!(out.contains("CP949 has it"), "{out}");
    // Columns: what the INSERT does.
    let (code, out, _) = run(&["--unit", "sqlserver_nvarchar", "--max", "3", "😀😀"], None);
    assert_eq!(code, 1);
    assert!(out.contains("Msg 2628"), "{out}");
    let (code, _, _) = run(&["--unit", "postgres", "--max", "3", "😀😀"], None);
    assert_eq!(code, 0);
    let (code, out, _) = run(&["--json", "--unit", "postgres", "--max", "3", "abc   "], None);
    assert_eq!(code, 0);
    assert!(out.contains("\"rule\":\"textmeasure/column-drops-trailing-blanks\",\"severity\":\"low\""), "{out}");
    let (code, out, _) = run(&["--json", "--unit", "mysql_utf8mb3", "--max", "3", "a😀"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"rule\":\"textmeasure/column-cannot-store\""), "{out}");
    let (code, out, _) = run(&["--unit", "oracle_char", "--max", "4000", &"가".repeat(1400)], None);
    assert_eq!(code, 1);
    assert!(out.contains("4200 bytes is over Oracle's 4000 bytes"), "{out}");
    // A column needs its declared length.
    let (code, _, err) = run(&["--unit", "postgres", "x"], None);
    assert_eq!(code, 2);
    assert!(err.starts_with("textmeasure: --unit postgres needs --max N\n"), "{err}");
}

#[test]
fn platforms_cmd() {
    let (code, out, _) = run(&["platforms", "Hi 😀 https://example.com 똠"], None);
    assert_eq!(code, 0);
    for want in [
        "x                      32 weighted of 280 (1 URL at 23, 1 emoji at 2)",
        "sms                    UCS-2 ",
        "cp949                  - lacks U+1F600",
        "euc_kr                 - lacks U+1F600, U+B620",
        "mysql_utf8mb3          ",
        "cannot store U+1F600",
        "oracle_nvarchar2       ",
    ] {
        assert!(out.contains(want), "{want:?} in\n{out}");
    }
    let (code, out, _) = run(&["platforms", "--json", "가나 €", "a"], None);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"가나 €\",\"ok\":true,\"x\":{\"weighted_length\":7,"), "{}", lines[0]);
    assert!(lines[0].contains("\"cp949\":{\"bytes\":7,\"missing\":[],\"form_bytes\":7}"), "{}", lines[0]);
    assert!(
        lines[0].contains("\"oracle_byte\":{\"unit\":\"bytes\",\"length\":10,\"storable\":true,\"problem\":null}"),
        "{}",
        lines[0]
    );
    assert!(lines[0].ends_with(",\"findings\":[]}"), "{}", lines[0]);
    let (code, _, err) = run(&["platforms", "--unit", "x", "a"], None);
    assert_eq!(code, 2);
    assert!(err.contains("--unit and --max go with count or fit"), "{err}");
}

#[test]
fn double_dash_and_subcommand_words() {
    let (code, out, _) = run(&["--json", "--", "-x", "scan"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 2);
    assert!(out.contains("{\"input\":\"scan\""));
}
