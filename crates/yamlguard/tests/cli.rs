//! The command-line tool, end to end.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &[u8]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_yamlguard")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    // the tool may exit (usage error) before reading its input
    let _ = c.stdin.take().unwrap().write_all(stdin);
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn help_and_version() {
    for a in ["--help", "-h"] {
        let (code, out, err) = run(&[a], b"");
        assert_eq!(code, 0);
        assert!(out.starts_with("yamlguard - YAML 1.2 parser"), "{out}");
        assert!(err.is_empty());
    }
    assert_eq!(run(&["check", "--help"], b"").0, 0);
    assert_eq!(run(&["no-such-command", "--help"], b"").0, 0);
    let (code, out, _) = run(&["--version"], b"");
    assert_eq!(code, 0);
    assert_eq!(out, format!("yamlguard {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn usage_errors_exit_2() {
    for args in [&["frobnicate"][..], &["check", "--bogus"], &["check", "--max-depth"], &["check", "--max-depth", "x"], &["json", "a", "b"], &["help"], &[]] {
        let (code, out, err) = run(args, b"a: 1\n");
        assert_eq!(code, 2, "{args:?}");
        assert!(out.is_empty(), "{args:?}: {out}");
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(lines.len(), 2, "{args:?}: {err}");
        assert!(lines[0].starts_with("yamlguard: "), "{err}");
        assert_eq!(lines[1], "Try 'yamlguard --help'.");
    }
    let (code, _, err) = run(&["check", "/nonexistent/x.yaml"], b"");
    assert_eq!(code, 2);
    assert!(err.starts_with("yamlguard: /nonexistent/x.yaml: "), "{err}");
    let (code, _, err) = run(&["check", "--no-such-option"], b"");
    assert_eq!((code, err.as_str()), (2, "yamlguard: unknown option '--no-such-option'\nTry 'yamlguard --help'.\n"));
}

#[test]
fn check_reports_the_first_error() {
    assert_eq!(run(&["check"], b"a: [1, 2]\nb: {c: d}\n"), (0, String::new(), String::new()));
    let (code, out, _) = run(&["check"], b"a: 1\n\tb: 2\n");
    assert_eq!(code, 1);
    assert_eq!(out, "-:2:2: tab character used as indentation\n");
    // an alias to an anchor that is not defined
    let (code, out, _) = run(&["check"], b"a: *x\n");
    assert_eq!(code, 1);
    assert!(out.contains("1:4: ") && out.contains("x"), "{out}");
    // UTF-16 input
    let mut b = vec![0xFF, 0xFE];
    for u in "k: v\n".encode_utf16() {
        b.extend(u.to_le_bytes());
    }
    assert_eq!(run(&["check"], &b).0, 0);
}

#[test]
fn check_json_prints_one_line_per_file() {
    let dir = std::env::temp_dir().join(format!("yamlguard-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.yaml");
    let bad = dir.join("bad.yaml");
    std::fs::write(&good, "a: 1\n").unwrap();
    std::fs::write(&bad, "a: \"x\n").unwrap();
    let (code, out, _) = run(&["check", "--json", good.to_str().unwrap(), bad.to_str().unwrap()], b"");
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    // Paths as JSON strings: a Windows path's backslashes are escaped.
    let json = |p: &std::path::Path| p.display().to_string().replace('\\', "\\\\");
    assert_eq!(lines[0], format!("{{\"input\":\"{}\",\"ok\":true,\"findings\":[],\"documents\":1}}", json(&good)));
    assert!(lines[1].starts_with(&format!("{{\"input\":\"{}\",\"ok\":false,\"findings\":[],\"error\":\"", json(&bad))), "{}", lines[1]);
    assert!(lines[1].contains("\"kind\":\"syntax\",\"line\":"), "{}", lines[1]);
    let (code, out, _) = run(&["check", "--json"], b"x: \x01\n");
    assert_eq!(code, 1);
    assert!(out.starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[],\"error\":\"control character U+0001 is not allowed in YAML\","), "{out}");
    assert!(out.ends_with("\"kind\":\"encoding\",\"line\":1,\"column\":4,\"offset\":3}\n"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn events_use_the_test_suite_format() {
    let (code, out, _) = run(&["events"], b"--- !!map\n&a k: [*a, 'q']\n");
    assert_eq!(code, 0);
    assert_eq!(out, "+STR\n+DOC ---\n+MAP <tag:yaml.org,2002:map>\n=VAL &a :k\n+SEQ []\n=ALI *a\n=VAL 'q\n-SEQ\n-MAP\n-DOC\n-STR\n");
    let (code, out, err) = run(&["events"], b"[a\n");
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(err.starts_with("-:"), "{err}");
}

#[test]
fn json_converts_each_document() {
    let (code, out, _) = run(&["json"], b"a: 0x1F\nb: [yes, true, ~, 1e3, .5]\n--- text\n");
    assert_eq!(code, 0);
    assert_eq!(out, "{\"a\":31,\"b\":[\"yes\",true,null,1e3,0.5]}\n\"text\"\n");
    let (code, out, _) = run(&["json", "--pretty"], b"a: [1]\n");
    assert_eq!(code, 0);
    assert_eq!(out, "{\n  \"a\": [\n    1\n  ]\n}\n");
    // a key that JSON cannot hold
    assert_eq!(run(&["json"], b"[1]: x\n").0, 1);
}

#[test]
fn alias_bombs_are_refused() {
    let mut s = String::from("a: &a [x, x, x, x, x, x, x, x, x, x]\n");
    for w in ["a", "b", "c", "d", "e", "f", "g", "h", "i"].windows(2) {
        s.push_str(&format!("{}: &{} [{}]\n", w[1], w[1], vec![format!("*{}", w[0]); 10].join(", ")));
    }
    let (code, out, err) = run(&["json"], s.as_bytes());
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(err.contains("alias bomb"), "{err}");
    // still valid YAML
    assert_eq!(run(&["check"], s.as_bytes()).0, 0);
    // a lower limit refuses a small expansion, a higher one allows it
    assert_eq!(run(&["json", "--max-alias-expansion", "3"], b"a: &a [1, 2]\nb: *a\n").0, 1);
    assert_eq!(run(&["json", "--max-alias-expansion", "100"], b"a: &a [1, 2]\nb: *a\n").0, 0);
    assert_eq!(run(&["check", "--max-depth", "2"], b"[[[1]]]\n").0, 1);
    assert_eq!(run(&["check", "--max-depth", "3"], b"[[[1]]]\n").0, 0);
}

#[test]
fn readers_reports_where_readers_disagree() {
    let (code, out, err) = run(&["readers"], b"country: no\nname: web\n");
    assert_eq!(code, 1, "{err}");
    let first = out.lines().next().unwrap();
    assert_eq!(first, "-:1:10: yaml11-bool [high] country = `no`");
    assert!(out.contains("    false (bool)   pyyaml, psych, snakeyaml, goyaml-v2, k8s\n"), "{out}");
    assert!(out.ends_with("-: 1 place where the 13 readers disagree\n"), "{out}");
    let (code, out, _) = run(&["readers"], b"name: web\nreplicas: 3\n");
    assert_eq!((code, out.as_str()), (0, "-: the 13 readers read it the same way\n"));
    // only the readers asked for
    let (code, out, _) = run(&["readers", "--readers", "ruamel,js-yaml-5"], b"country: no\n");
    assert_eq!((code, out.as_str()), (0, "-: the 2 readers read it the same way\n"));
    let (code, _, err) = run(&["readers", "--readers", "pyyaml,nope"], b"");
    assert_eq!(code, 2);
    assert!(err.contains("unknown reader 'nope'"), "{err}");
    // not YAML at all
    let (code, out, _) = run(&["readers"], b"a: [\n");
    assert_eq!(code, 1);
    assert!(out.starts_with("-:"), "{out}");
}

#[test]
fn readers_json_lines() {
    let (code, out, _) = run(&["readers", "--json"], b"on:\n  push: {}\nmode: 0644\n");
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 1);
    let line = out.lines().next().unwrap();
    assert!(line.starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"yamlguard/yaml11-bool\",\"severity\":\"high\""), "{line}");
    assert!(line.contains("\"line\":1,\"column\":1,\"document\":0,\"path\":\"on\",\"source\":\"on\",\"key\":true"), "{line}");
    assert!(line.contains("{\"rule\":\"yamlguard/octal\",\"severity\":\"high\""), "{line}");
    assert!(
        line.contains(
            "{\"readers\":[\"ruamel\",\"js-yaml-4.1\",\"js-yaml-4.3\",\"js-yaml-5\",\"yaml\",\"actions\"],\"value\":{\"int\":\"644\"},\"text\":\"644 (int)\"}"
        ),
        "{line}"
    );
    assert!(line.ends_with(",\"documents\":1,\"readers\":[\"pyyaml\",\"ruamel\",\"psych\",\"snakeyaml\",\"goyaml-v2\",\"goyaml-v3\",\"k8s\",\"compose\",\"js-yaml-4.1\",\"js-yaml-4.3\",\"js-yaml-5\",\"yaml\",\"actions\"]}"), "{line}");
}

#[test]
fn scalar_and_load() {
    let (code, out, _) = run(&["scalar", "010"], b"");
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "010 (octal)\n    8 (int)   pyyaml, psych, snakeyaml, goyaml-v2, goyaml-v3, k8s, compose\n    10 (int)  ruamel, js-yaml-4.1, js-yaml-4.3, js-yaml-5, yaml, actions\n"
    );
    let (code, out, _) = run(&["scalar", "hello"], b"");
    assert_eq!(code, 0);
    assert!(out.starts_with("hello\n    \"hello\" (string)  pyyaml,"), "{out}");
    // one value per line of standard input
    let (code, out, _) = run(&["scalar", "--json", "--readers", "pyyaml,yaml"], b"3.10\nok\n");
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"3.10\",\"ok\":false,\"findings\":[{\"rule\":\"yamlguard/version-float\""), "{}", lines[0]);
    assert_eq!(
        lines[1],
        "{\"input\":\"ok\",\"ok\":true,\"findings\":[],\"readings\":[{\"readers\":[\"pyyaml\",\"yaml\"],\"value\":\"ok\",\"text\":\"\\\"ok\\\" (string)\"}]}"
    );
    let (code, out, _) = run(&["load", "--reader", "pyyaml"], b"a: yes\nb: 010\n---\n- 1:30\n");
    assert_eq!((code, out.as_str()), (0, "{\"map\":[[\"a\",true],[\"b\",{\"int\":\"8\"}]]}\n[{\"int\":\"90\"}]\n"));
    let (code, _, err) = run(&["load", "--reader", "js-yaml-4.1"], b"a: 1\na: 2\n");
    assert_eq!(code, 1);
    assert_eq!(err, "-:2:1: js-yaml-4.1 refuses the file (duplicate-key): a key appears twice in one mapping\n");
    assert_eq!(run(&["load"], b"a: 1\n").0, 2);
    let (code, out, _) = run(&["readers", "--list"], b"");
    assert_eq!(code, 0);
    assert!(out.contains("\nk8s           1.1   kubectl: sigs.k8s.io/yaml 1.6.0 YAMLToJSON"), "{out}");
}
