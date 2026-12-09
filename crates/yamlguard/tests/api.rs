//! Library behaviour outside the suite: the 1.2 core schema, JSON keys,
//! encodings, error kinds and positions, node trees.

use yamlguard::json::{CoreValue, resolve_scalar};
use yamlguard::{ErrorKind, EventKind, Limits, NodeKind, ScalarStyle, load, parse_events, parse_events_bytes, to_json, to_test_events};

fn core(s: &str) -> CoreValue {
    resolve_scalar(s, ScalarStyle::Plain, None).unwrap()
}

fn int(s: &str) -> CoreValue {
    CoreValue::Int(s.to_string())
}

fn str_(s: &str) -> CoreValue {
    CoreValue::Str(s.to_string())
}

#[test]
fn core_schema_plain_scalars() {
    for s in ["", "~", "null", "Null", "NULL"] {
        assert_eq!(core(s), CoreValue::Null, "{s:?}");
    }
    for s in ["true", "True", "TRUE"] {
        assert_eq!(core(s), CoreValue::Bool(true));
    }
    // YAML 1.1 booleans, sexagesimal, 0b, underscores: strings in 1.2
    for s in ["yes", "No", "on", "OFF", "y", "n", "1:30", "0b101", "1_000", "nULL", "tRUE", "0x", "0o", "+0x1", "-0o7", "0X1F", "0O17"] {
        assert_eq!(core(s), str_(s), "{s:?}");
    }
    assert_eq!(core("0"), int("0"));
    assert_eq!(core("-0"), int("0"));
    assert_eq!(core("+12"), int("12"));
    assert_eq!(core("012"), int("12")); // decimal in 1.2 (octal 10 in 1.1)
    assert_eq!(core("0o17"), int("15"));
    assert_eq!(core("0x1F"), int("31"));
    assert_eq!(core("0xFFFFFFFFFFFFFFFFFFFFFFFF"), int("79228162514264337593543950335"));
    assert_eq!(core("123456789012345678901234567890"), int("123456789012345678901234567890"));
    assert_eq!(core(".5"), CoreValue::Float("0.5".into()));
    assert_eq!(core("-1."), CoreValue::Float("-1".into()));
    assert_eq!(core("1e3"), CoreValue::Float("1e3".into()));
    assert_eq!(core("+1.5E-2"), CoreValue::Float("1.5e-2".into()));
    assert_eq!(core("1.10"), CoreValue::Float("1.10".into()));
    assert_eq!(core("-.inf"), CoreValue::Inf { negative: true });
    assert_eq!(core(".NaN"), CoreValue::NaN);
    for s in [".", "1e", "e3", "1.2.3", "..5", "+", "-", "1e+", ".nan.", "inf"] {
        assert_eq!(core(s), str_(s), "{s:?}");
    }
    // only plain scalars are resolved
    assert_eq!(resolve_scalar("true", ScalarStyle::DoubleQuoted, None).unwrap(), str_("true"));
    assert_eq!(resolve_scalar("12", ScalarStyle::Plain, Some("!")).unwrap(), str_("12"));
}

#[test]
fn core_schema_explicit_tags() {
    let t = |v: &str, tag: &str| resolve_scalar(v, ScalarStyle::DoubleQuoted, Some(tag));
    assert_eq!(t("12", "tag:yaml.org,2002:int").unwrap(), int("12"));
    assert_eq!(t("1.5", "tag:yaml.org,2002:float").unwrap(), CoreValue::Float("1.5".into()));
    assert_eq!(t("3", "tag:yaml.org,2002:float").unwrap(), CoreValue::Float("3".into()));
    assert_eq!(t("", "tag:yaml.org,2002:null").unwrap(), CoreValue::Null);
    assert_eq!(t("TRUE", "tag:yaml.org,2002:bool").unwrap(), CoreValue::Bool(true));
    assert!(t("x", "tag:yaml.org,2002:int").is_err());
    assert!(t("yes", "tag:yaml.org,2002:bool").is_err());
    assert!(t("0", "tag:yaml.org,2002:null").is_err());
    assert_eq!(t("x", "!custom").unwrap(), str_("x"));
}

#[test]
fn json_conversion() {
    let j = |s: &str| to_json(s, 0, &Limits::default()).map(|v| v.join("\n"));
    assert_eq!(j("a: 1\nb: [true, ~, 0x10, '0x10', 1.5]\n").unwrap(), r#"{"a":1,"b":[true,null,16,"0x10",1.5]}"#);
    assert_eq!(j("? null\n: 1\n? 2\n: 3\ntrue: 4\n").unwrap(), r#"{"null":1,"2":3,"true":4}"#);
    assert_eq!(j("--- 1\n--- two\n...\n").unwrap(), "1\n\"two\"");
    assert_eq!(j("s: \"tab\\tquote\\\"nul\\0\"").unwrap(), r#"{"s":"tab\tquote\"nul\u0000"}"#);
    assert_eq!(j("empty: []\no: {}\n").unwrap(), r#"{"empty":[],"o":{}}"#);
    let e = |s: &str| to_json(s, 0, &Limits::default()).unwrap_err().kind;
    assert_eq!(e("a: 1\na: 2\n"), ErrorKind::NotJson); // duplicate key
    assert_eq!(e("1: a\n'1': b\n"), ErrorKind::NotJson); // same JSON key
    assert_eq!(e("[a]: 1\n"), ErrorKind::NotJson);
    assert_eq!(e("x: .inf\n"), ErrorKind::NotJson);
    assert_eq!(e("x: !!int foo\n"), ErrorKind::NotJson);
    let pretty = to_json("a: [1, {b: c}]\n", 2, &Limits::default()).unwrap();
    assert_eq!(pretty[0], "{\n  \"a\": [\n    1,\n    {\n      \"b\": \"c\"\n    }\n  ]\n}");
}

#[test]
fn encodings() {
    let text = "a: [1, \"é\"]\n";
    let want = to_test_events(&parse_events(text).unwrap());
    let mut forms: Vec<Vec<u8>> = vec![[b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat()];
    let u16s: Vec<u16> = text.encode_utf16().collect();
    forms.push(u16s.iter().flat_map(|u| u.to_le_bytes()).collect());
    forms.push(u16s.iter().flat_map(|u| u.to_be_bytes()).collect());
    forms.push([&[0xFF, 0xFE][..], &u16s.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>()].concat());
    forms.push(text.chars().flat_map(|c| (c as u32).to_le_bytes()).collect());
    forms.push(text.chars().flat_map(|c| (c as u32).to_be_bytes()).collect());
    for (i, f) in forms.iter().enumerate() {
        assert_eq!(to_test_events(&parse_events_bytes(f).unwrap()), want, "form {i}");
    }
    assert_eq!(parse_events_bytes(b"a: \xFF\n").unwrap_err().kind, ErrorKind::Encoding);
    assert_eq!(parse_events_bytes(&[0x61, 0x00, 0x00, 0xD8]).unwrap_err().kind, ErrorKind::Encoding);
}

#[test]
fn character_set() {
    // C0 controls are never allowed; C1 controls and DEL only inside quotes
    assert_eq!(parse_events("a: \u{1}\n").unwrap_err().kind, ErrorKind::Encoding);
    assert_eq!(parse_events("a: b\u{7F}\n").unwrap_err().kind, ErrorKind::Encoding);
    assert_eq!(
        parse_events("a: b\u{85}c\n").unwrap()[4].kind,
        EventKind::Scalar { anchor: None, tag: None, value: "b\u{85}c".into(), style: ScalarStyle::Plain }
    );
    assert!(parse_events("a: \"b\u{7F}\u{90}\"\n").is_ok());
    assert!(parse_events("a: '\u{FFFE}'\n").is_ok());
    assert_eq!(parse_events("a: \u{FFFE}\n").unwrap_err().kind, ErrorKind::Encoding);
}

#[test]
fn error_kinds_and_positions() {
    let e = parse_events("a:\n  b: 1\n c: 2\n").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Syntax);
    assert_eq!(e.to_string(), "3:2: did not find expected key in a block mapping (found the start of a block mapping)");
    let e = parse_events("a:\n\tb: 1\n").unwrap_err();
    assert_eq!((e.kind, e.mark.line, e.mark.column), (ErrorKind::Tab, 1, 1));
    let e = parse_events("%YAML 2.0\n---\na\n").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Directive);
    let e = parse_events("!e!x a\n").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Directive);
    assert_eq!(e.code_and_offset(), ("directive", 0));
}

trait CodeOffset {
    fn code_and_offset(&self) -> (&'static str, usize);
}
impl CodeOffset for yamlguard::Error {
    fn code_and_offset(&self) -> (&'static str, usize) {
        (self.kind.code(), self.mark.index)
    }
}

#[test]
fn node_tree() {
    let docs = load("%TAG !e! tag:example.com,2000:\n--- !e!point &p {x: 1, y: [a, *p2]}\n").unwrap_err();
    assert_eq!(docs.kind, ErrorKind::UnknownAnchor);
    let docs = load("base: &b {x: 1}\nuse: *b\nlist: !!seq [a, 'b']\n").unwrap();
    assert_eq!(docs.len(), 1);
    let d = &docs[0];
    let base = d.get(d.root, "base").unwrap();
    let used = d.get(d.root, "use").unwrap();
    assert_eq!(d.resolve(used), base);
    assert_eq!(d.node(base).anchor.as_deref(), Some("b"));
    assert_eq!(d.scalar(d.get(used, "x").unwrap()), Some("1"));
    let list = d.get(d.root, "list").unwrap();
    assert_eq!(d.node(list).tag.as_deref(), Some("tag:yaml.org,2002:seq"));
    let NodeKind::Sequence { items, flow: true } = &d.node(list).kind else { panic!() };
    assert!(matches!(d.node(items[1]).kind, NodeKind::Scalar { style: ScalarStyle::SingleQuoted, .. }));
    assert_eq!((d.node(list).start.line, d.node(list).start.column), (2, 6));
    let docs = load("%YAML 1.2\n%TAG !e! tag:example.com,2000:\n--- !e!x 1\n...\n").unwrap();
    assert_eq!(docs[0].version, Some((1, 2)));
    assert_eq!(docs[0].tag_directives, vec![("!e!".to_string(), "tag:example.com,2000:".to_string())]);
    assert!(docs[0].explicit_start && docs[0].explicit_end);
    assert_eq!(docs[0].node(docs[0].root).tag.as_deref(), Some("tag:example.com,2000:x"));
}

/// The example at the top of README.md.
#[test]
fn readme_example() -> Result<(), yamlguard::Error> {
    let events = yamlguard::parse_events("a: [1, &x b]\nc: *x\n")?;
    assert_eq!(yamlguard::to_test_events(&events), "+STR\n+DOC\n+MAP\n=VAL :a\n+SEQ []\n=VAL :1\n=VAL &x :b\n-SEQ\n=VAL :c\n=ALI *x\n-MAP\n-DOC\n-STR\n");
    let docs = yamlguard::load("a: &x {k: v}\nb: *x\n")?;
    let d = &docs[0];
    let b = d.get(d.root, "b").unwrap();
    assert_eq!(d.resolve(b), d.get(d.root, "a").unwrap());
    let json = yamlguard::to_json("n: 0x1F\nf: .5\nt: true\nz: ~\n", 0, &yamlguard::Limits::default())?;
    assert_eq!(json, vec![r#"{"n":31,"f":0.5,"t":true,"z":null}"#.to_string()]);
    Ok(())
}
