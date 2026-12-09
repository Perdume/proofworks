//! `lint --format json|github`: the same findings as the text format, in
//! forms a program reads (one JSON object per line) or GitHub Actions turns
//! into annotations on the lines.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_gitconfig");

#[derive(Debug, PartialEq)]
enum Value {
    Str(String),
    Num(u64),
    Null,
}

/// A strict reader for the flat objects lint prints: string keys, string,
/// number or null values, no raw control characters in strings.
fn parse_object(s: &str) -> Vec<(String, Value)> {
    let b = s.as_bytes();
    let mut i = 0;
    let expect = |i: &mut usize, c: u8| {
        assert_eq!(b.get(*i), Some(&c), "{s}: at {i}");
        *i += 1;
    };
    let string = |i: &mut usize| -> String {
        assert_eq!(b[*i], b'"', "{s}");
        *i += 1;
        let mut out = Vec::new();
        loop {
            let c = b[*i];
            *i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = b[*i];
                    *i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let hex = std::str::from_utf8(&b[*i..*i + 4]).unwrap();
                            *i += 4;
                            let c = char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap();
                            let mut buf = [0; 4];
                            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => panic!("{s}: escape \\{}", e as char),
                    }
                }
                c if c < 0x20 => panic!("{s}: raw control character {c}"),
                c => out.push(c),
            }
        }
        String::from_utf8(out).unwrap()
    };
    expect(&mut i, b'{');
    let mut fields = Vec::new();
    loop {
        let key = string(&mut i);
        expect(&mut i, b':');
        let value = match b[i] {
            b'"' => Value::Str(string(&mut i)),
            b'n' => {
                assert!(s[i..].starts_with("null"), "{s}");
                i += 4;
                Value::Null
            }
            _ => {
                let start = i;
                while b[i].is_ascii_digit() {
                    i += 1;
                }
                Value::Num(s[start..i].parse().unwrap())
            }
        };
        fields.push((key, value));
        match b[i] {
            b',' => i += 1,
            b'}' => {
                i += 1;
                break;
            }
            c => panic!("{s}: {}", c as char),
        }
    }
    assert_eq!(i, b.len(), "{s}: trailing bytes");
    fields
}

fn field<'a>(o: &'a [(String, Value)], k: &str) -> &'a Value {
    &o.iter()
        .find(|(x, _)| x == k)
        .unwrap_or_else(|| panic!("{k}"))
        .1
}

fn str_field<'a>(o: &'a [(String, Value)], k: &str) -> &'a str {
    match field(o, k) {
        Value::Str(s) => s,
        v => panic!("{k}: {v:?}"),
    }
}

/// Undo the toolkit's escaping of a workflow command's message.
fn github_undata(s: &str) -> String {
    s.replace("%0A", "\n")
        .replace("%0D", "\r")
        .replace("%25", "%")
}

fn github_unproperty(s: &str) -> String {
    github_undata(&s.replace("%3A", ":").replace("%2C", ","))
}

fn lint(format: &[&str], files: &[&std::path::Path]) -> (String, i32) {
    let out = Command::new(BIN)
        .arg("lint")
        .args(format)
        .args(files)
        .output()
        .unwrap();
    (
        String::from_utf8(out.stdout).unwrap(),
        out.status.code().unwrap(),
    )
}

/// A file with findings of every severity, messages with quotes,
/// backslashes and `%`, and a file name with `,` and `:`.
const CONFIG: &str = "[user]\n\
    \tmail = me@example.com\n\
    [core]\n\
    \tautocrlf = \"tr\\\\u\\\"e\\t\"\n\
    \teditor = \"vim\"\" -f\"\n\
    [color \"diff\"]\n\
    \tmeta = #abc\n\
    [remote \"origin\"]\n\
    \turl = https://user:hunter2@example.com/r.git\n\
    [http \"example.com\"]\n\
    \tsslVerify = false\n\
    [section.Sub]\n\
    \tkey = 1\n\
    [alias]\n\
    \tlg = --no-pager log --format=\\\\t%h\n";

#[test]
fn formats_agree() {
    let dir = std::env::temp_dir().join(format!("gitconfig-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("odd,name:1.cfg");
    std::fs::write(&path, CONFIG).unwrap();
    let bad = dir.join("bad.cfg");
    std::fs::write(&bad, "[core]\n\teditor = vim\n[broken\n").unwrap();
    let files = [path.as_path(), bad.as_path()];
    let shown = path.to_str().unwrap();
    let (text, text_status) = lint(&[], &files);
    let (json, json_status) = lint(&["--format=json"], &files);
    let (github, github_status) = lint(&["--format", "github"], &files);
    assert_eq!(text_status, 2, "{text}");
    assert_eq!(json_status, 2);
    assert_eq!(github_status, 2);

    // (file, line, kind, message) from each format.
    let mut from_text = Vec::new();
    for l in text.lines() {
        let (file, rest) = if let Some(r) = l.strip_prefix(&format!("{shown}:")) {
            (shown.to_string(), r)
        } else {
            let (f, r) = l.split_once(':').unwrap();
            (f.to_string(), r)
        };
        let (line, text) = rest.split_once(": ").unwrap();
        let (kind, message) = match text.split_once(": ") {
            Some((k, m)) if !k.contains(' ') => (k.to_string(), m.to_string()),
            _ => ("GitRefuses".to_string(), text.to_string()),
        };
        from_text.push((file, line.parse::<usize>().unwrap(), kind, message));
    }
    let mut from_json = Vec::new();
    let mut severities = Vec::new();
    for l in json.lines() {
        let o = parse_object(l);
        let keys: Vec<&str> = o.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["file", "line", "kind", "severity", "message"]);
        let line = match field(&o, "line") {
            Value::Num(n) => *n as usize,
            v => panic!("{v:?}"),
        };
        let severity = str_field(&o, "severity").to_string();
        assert!(
            ["breaks", "silent", "secret", "portability"].contains(&severity.as_str()),
            "{l}"
        );
        severities.push((str_field(&o, "kind").to_string(), severity));
        from_json.push((
            str_field(&o, "file").to_string(),
            line,
            str_field(&o, "kind").to_string(),
            str_field(&o, "message").to_string(),
        ));
    }
    let mut from_github = Vec::new();
    for l in github.lines() {
        let rest = l.strip_prefix("::").unwrap();
        let (level, rest) = rest.split_once(' ').unwrap();
        let (props, message) = rest.split_once("::").unwrap();
        let mut file = None;
        let mut line = None;
        let mut title = None;
        for p in props.split(',') {
            let (k, v) = p.split_once('=').unwrap();
            match k {
                "file" => file = Some(github_unproperty(v)),
                "line" => line = Some(v.parse::<usize>().unwrap()),
                "title" => title = Some(github_unproperty(v)),
                _ => panic!("{l}"),
            }
        }
        let kind = title
            .unwrap()
            .strip_prefix("gitconfig ")
            .unwrap()
            .to_string();
        let severity = &severities[from_github.len()].1;
        let want = match severity.as_str() {
            "breaks" | "secret" => "error",
            "silent" => "warning",
            _ => "notice",
        };
        assert_eq!(level, want, "{l}");
        from_github.push((file.unwrap(), line.unwrap(), kind, github_undata(message)));
    }
    assert_eq!(from_json, from_text);
    assert_eq!(from_github, from_text);
    // Every severity, and the escapes, are exercised.
    for s in ["breaks", "silent", "secret", "portability"] {
        assert!(severities.iter().any(|(_, x)| x == s), "{s}: {json}");
    }
    assert!(json.contains("\\\""), "{json}");
    assert!(json.contains("\\\\"), "{json}");
    assert!(github.contains("odd%2Cname%3A1.cfg"), "{github}");
    assert!(github.contains("%25h"), "{github}");
    assert!(
        from_json
            .iter()
            .any(|(f, _, k, _)| f.ends_with("bad.cfg") && k == "GitRefuses")
    );
    println!(
        "report formats: {} findings alike in text, json and github ({} kinds)",
        from_text.len(),
        {
            let mut k: Vec<&str> = from_text.iter().map(|t| t.2.as_str()).collect();
            k.sort_unstable();
            k.dedup();
            k.len()
        }
    );

    // An unknown format, or none, is a usage error (exit 2, CLI.md).
    assert_eq!(lint(&["--format=sarif"], &files[..1]).1, 2);
    assert_eq!(lint(&[], &[]).1, 2);
    let out = Command::new(BIN)
        .args(["lint", "--format"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}
