//! The demo page's operations: `check` gives exactly what `pwko check --json`
//! gives (findings and report), decode/encode/rules/about, errors as metadata,
//! the result frame, and apps/pwko/tests/golden.json (what the page's engine
//! must give, checked again in node by apps/pwko/tests/dist.test.js) is what
//! this engine gives today. `PWKO_GOLDEN_WRITE=1` rewrites it.
use pwko::{Profile, Pwko};
use pwko_demo::{frame, run};

const PASSWORDS: &[&str] = &[
    "dkssud1234",
    "tkfkdgo",
    "qlalfqjsgh",
    "gkswlsdk",
    "rlaalstn950315",
    "Tkfkdgo1!",
    "ㅂㅈㄷㄱ1234",
    "ㅁㄴㅇㄹ",
    "사랑해1004",
    "saranghae",
    "대한민국만세",
    "kimminsu0315",
    "minsukim",
    "leeminho",
    "parkjisung7",
    "881225",
    "19881225",
    "1988.12.25",
    "88년12월25일",
    "생일0315",
    "01012345678",
    "010-1234-5678",
    "02-123-4567",
    "9503151234567",
    "1q2w3e4r",
    "qwer1234",
    "1qaz2wsx",
    "qwerasdfzxcv",
    "!@#$qwer",
    "가나다라마바사",
    "ㅋㅋㅋㅋ",
    "gkgkgk",
    "iloveyou1",
    "Password123!",
    "비번1234!",
    "P@ssw0rd",
    "abcd1234",
    "hong1988",
    "samsung2024",
    "O'Connor1987",
    "검은 고양이가 2시에 우산을 샀다",
    "correct horse battery staple",
    "Wkdakcl#2024gksmf",
    "Tr0ub4dour&3",
    "",
    "a\"b\\c\u{1}\u{1f}\u{7f}\t\u{e9}\u{2028}z",
];

/// (op, input, options JSON) of every golden entry.
fn cases() -> Vec<(&'static str, String, String)> {
    let mut v = Vec::new();
    for p in PASSWORDS {
        v.push(("check", p.to_string(), "{}".to_string()));
    }
    for (p, o) in [
        ("dkssud1234", r#"{"min_score":1}"#),
        ("dkssud1234", r#"{"profile":"zxcvbn"}"#),
        ("rlaalstn950315", r#"{"min_score":0,"profile":"zxcvbn"}"#),
        ("Wkdakcl#2024gksmf", r#"{"min_score":4}"#),
        ("x", r#"{"min_score":7}"#),
        ("x", r#"{"profile":"english"}"#),
        ("x", r#"[1]"#),
    ] {
        v.push(("check", p.to_string(), o.to_string()));
    }
    for t in ["dkssud", "tkfkdgo", "rt", "Rhcl1", "gksrmf!", "qnpfr"] {
        v.push(("decode", t.to_string(), "{}".to_string()));
    }
    for t in ["안녕", "ㅂㅈㄷㄱ쇼", "한글 a1"] {
        v.push(("encode", t.to_string(), "{}".to_string()));
    }
    v.push(("rules", String::new(), "{}".to_string()));
    v.push(("about", String::new(), "{}".to_string()));
    v.push(("fly", String::new(), "{}".to_string()));
    v
}

fn golden_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/pwko/tests/golden.json")
}

fn golden_text() -> String {
    let mut lines = Vec::new();
    for (op, input, opts) in cases() {
        let (meta, data) = run(op, input.as_bytes(), opts.as_bytes());
        assert!(data.is_empty());
        assert!(json_ok(&meta), "{op} {input:?}: {meta}");
        lines.push(format!(
            "{{\"op\":{},\"input\":{},\"opts\":{opts},\"meta\":{meta}}}",
            pwko::json::json_str(op),
            pwko::json::json_str(&input)
        ));
    }
    format!("[\n{}\n]\n", lines.join(",\n"))
}

#[test]
fn golden_is_what_the_engine_gives() {
    let text = golden_text();
    let path = golden_path();
    if std::env::var_os("PWKO_GOLDEN_WRITE").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(committed == text, "apps/pwko/tests/golden.json is stale: rerun with PWKO_GOLDEN_WRITE=1");
    println!("gate: apps/pwko/tests/golden.json holds {} requests, exactly what the engine gives", cases().len());
}

#[test]
fn check_is_the_cli_report() {
    let pw = Pwko::with_profile(Profile::Korean);
    for p in PASSWORDS {
        let (meta, _) = run("check", p.as_bytes(), b"{\"min_score\":3}");
        let r = pw.check(p);
        let fs: Vec<String> = r.findings(3).iter().map(pwko::json::finding).collect();
        let want = format!(
            "\"ok\":{},\"min_score\":3,\"profile\":\"korean\",\"findings\":[{}],\"report\":{},",
            r.score >= 3,
            fs.join(","),
            r.json()
        );
        assert!(meta.starts_with(&format!("{{{want}")), "{p}: {meta}");
        assert!(meta.contains(&format!("\"decoded\":{}", pwko::json::json_str(&pwko::beolsik::decode(p)))));
    }
    let (meta, _) = run("check", "dkssud".as_bytes(), b" { \"profile\" : \"zxcvbn\" , \"min_score\" : 0 } ");
    assert!(meta.starts_with("{\"ok\":true,\"min_score\":0,\"profile\":\"zxcvbn\""), "{meta}");
    assert!(meta.ends_with(",\"decoded\":\"안녕\",\"encoded\":\"dkssud\"}"), "{meta}");
}

#[test]
fn errors_are_metadata() {
    for (op, input, opts, want) in [
        ("check", &b"x"[..], &b"{\"min_score\":5}"[..], "min_score takes 0 to 4"),
        ("check", b"x", b"{\"profile\":\"english\"}", "profile is korean or zxcvbn"),
        ("check", b"\xff", b"{}", "not UTF-8"),
        ("check", b"x", b"{\"a\":1", "expected ',' or '}'"),
        ("check", b"x", b"[]", "must be a JSON object"),
        ("check", b"x", b"\xff", "options are not UTF-8"),
        ("decode", b"\xfe", b"", "not UTF-8"),
        ("nope", b"", b"", "unknown operation 'nope'"),
    ] {
        let (meta, data) = run(op, input, opts);
        assert!(meta.starts_with("{\"error\":") && meta.contains(want) && data.is_empty(), "{op}: {meta}");
        assert!(json_ok(&meta));
    }
}

#[test]
fn frame_layout() {
    let f = frame(&("{\"a\":1}".to_string(), vec![7, 8]));
    assert_eq!(f, [7, 0, 0, 0, b'{', b'"', b'a', b'"', b':', b'1', b'}', 7, 8]);
    let (meta, _) = run("about", b"", b"");
    assert!(
        meta.starts_with(
            "{\"version\":\"0.1.0\",\"limit\":100,\"lists\":[{\"name\":\"english_wikipedia\",\"words\":30000}"
        ),
        "{meta}"
    );
    let (meta, _) = run("rules", b"", b"{}");
    assert_eq!(meta.matches("\"rule\":").count(), pwko::RULES.len());
    let (meta, _) = run("decode", "dkssud\n1".as_bytes(), b"{}");
    assert_eq!(meta, "{\"text\":\"안녕\\n1\"}");
}

/// A small JSON checker: `s` is exactly one valid JSON value.
fn json_ok(s: &str) -> bool {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
            *i += 1;
        }
    }
    fn value(b: &[u8], i: &mut usize, depth: usize) -> bool {
        ws(b, i);
        if *i >= b.len() || depth > 64 {
            return false;
        }
        match b[*i] {
            b'{' | b'[' => {
                let (close, obj) = if b[*i] == b'{' { (b'}', true) } else { (b']', false) };
                *i += 1;
                ws(b, i);
                if *i < b.len() && b[*i] == close {
                    *i += 1;
                    return true;
                }
                loop {
                    if obj {
                        ws(b, i);
                        if !(*i < b.len() && b[*i] == b'"' && string(b, i)) {
                            return false;
                        }
                        ws(b, i);
                        if !(*i < b.len() && b[*i] == b':') {
                            return false;
                        }
                        *i += 1;
                    }
                    if !value(b, i, depth + 1) {
                        return false;
                    }
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(&c) if c == close => {
                            *i += 1;
                            return true;
                        }
                        _ => return false,
                    }
                }
            }
            b'"' => string(b, i),
            b't' | b'f' | b'n' => {
                for w in [&b"true"[..], b"false", b"null"] {
                    if b[*i..].starts_with(w) {
                        *i += w.len();
                        return true;
                    }
                }
                false
            }
            _ => {
                let start = *i;
                while *i < b.len() && matches!(b[*i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    *i += 1;
                }
                std::str::from_utf8(&b[start..*i]).ok().and_then(|t| t.parse::<f64>().ok()).is_some()
            }
        }
    }
    fn string(b: &[u8], i: &mut usize) -> bool {
        *i += 1;
        while *i < b.len() {
            match b[*i] {
                b'"' => {
                    *i += 1;
                    return true;
                }
                b'\\' => {
                    *i += 1;
                    match b.get(*i) {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => *i += 1,
                        Some(b'u') if b.len() >= *i + 5 && b[*i + 1..*i + 5].iter().all(u8::is_ascii_hexdigit) => {
                            *i += 5
                        }
                        _ => return false,
                    }
                }
                c if c < 0x20 => return false,
                _ => *i += 1,
            }
        }
        false
    }
    let b = s.as_bytes();
    let mut i = 0;
    value(b, &mut i, 0) && {
        ws(b, &mut i);
        i == b.len()
    }
}
