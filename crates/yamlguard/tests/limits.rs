//! Resource limits: alias bombs, recursive aliases, nesting depth, and very
//! deep documents that must not overflow the stack.

use std::time::Instant;

use yamlguard::{ErrorKind, Limits, NodeKind, json, load, load_with_limits, parse_events, to_json};

fn billion_laughs() -> String {
    let mut s = String::from("a: &a [\"lol\",\"lol\",\"lol\",\"lol\",\"lol\",\"lol\",\"lol\",\"lol\",\"lol\",\"lol\"]\n");
    let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
    for w in names.windows(2) {
        let refs = vec![format!("*{}", w[0]); 10].join(",");
        s.push_str(&format!("{}: &{} [{}]\n", w[1], w[1], refs));
    }
    s
}

#[test]
fn billion_laughs_is_refused_without_expanding() {
    let doc = billion_laughs();
    let t = Instant::now();
    let docs = load(&doc).unwrap();
    // 1 + 10 + 10^2 + ... : the "i" list alone expands to 111,111,111 nodes
    let n = docs[0].expanded_size().unwrap();
    assert!(n > 111_111_111, "{n}");
    let e = to_json(&doc, 0, &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Limit);
    assert!(e.message.contains("alias bomb"), "{}", e.message);
    let ms = t.elapsed().as_millis();
    assert!(ms < 1000, "took {ms} ms");
    println!("limits: billion laughs ({} bytes) expands to {n} nodes, refused in {ms} ms", doc.len());

    // exponentially many nodes: 2^64 saturates instead of overflowing
    let mut s = String::from("a0: &a0 x\n");
    for i in 1..80 {
        s.push_str(&format!("a{i}: &a{i} [*a{}, *a{}]\n", i - 1, i - 1));
    }
    assert_eq!(load(&s).unwrap()[0].expanded_size(), Some(u64::MAX));
    assert_eq!(to_json(&s, 0, &Limits::default()).unwrap_err().kind, ErrorKind::Limit);

    // under the limit the same structure converts
    let small = "a: &a [1, 2]\nb: [*a, *a]\n";
    assert_eq!(to_json(small, 0, &Limits::default()).unwrap(), vec![r#"{"a":[1,2],"b":[[1,2],[1,2]]}"#.to_string()]);
    let tight = Limits { max_alias_expansion: 8, ..Limits::default() };
    assert_eq!(to_json(small, 0, &tight).unwrap_err().kind, ErrorKind::Limit);
}

#[test]
fn recursive_alias() {
    let docs = load("&a [1, *a]\n").unwrap();
    let d = &docs[0];
    assert_eq!(d.expanded_size(), None);
    let NodeKind::Sequence { items, .. } = &d.node(d.root).kind else { panic!() };
    assert_eq!(d.resolve(items[1]), d.root);
    let e = json::to_json(d, 0, &Limits::default()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Limit);
    assert!(e.message.contains("recursive"));
    // a recursive mapping value
    assert_eq!(load("&m {a: *m}").unwrap()[0].expanded_size(), None);
}

#[test]
fn unknown_and_redefined_anchors() {
    let e = load("a: *nope\n").unwrap_err();
    assert_eq!(e.kind, ErrorKind::UnknownAnchor);
    assert_eq!((e.mark.line, e.mark.column), (0, 3));
    // an alias may not refer forward, nor into another document
    assert_eq!(load("- *a\n- &a x\n").unwrap_err().kind, ErrorKind::UnknownAnchor);
    assert_eq!(load("--- &a x\n--- *a\n").unwrap_err().kind, ErrorKind::UnknownAnchor);
    // the latest definition wins
    let out = to_json("[&a 1, *a, &a 2, *a]", 0, &Limits::default()).unwrap();
    assert_eq!(out, vec!["[1,1,2,2]".to_string()]);
}

#[test]
fn nesting_depth_limit() {
    for (what, text) in [
        ("flow", "[".repeat(600) + &"]".repeat(600)),
        ("flow mapping", "{a: ".repeat(600) + &"}".repeat(600)),
        ("block", "- ".repeat(600) + "x\n"),
        ("block mapping", (0..600).map(|i| format!("{}k:\n", " ".repeat(i))).collect::<String>()),
    ] {
        let e = parse_events(&text).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Limit, "{what}: {e}");
        let ok = "[".repeat(500) + &"]".repeat(500);
        assert!(parse_events(&ok).is_ok());
    }
}

#[test]
fn very_deep_documents_do_not_overflow_the_stack() {
    let deep = 200_000;
    let limits = Limits { max_depth: deep + 10, max_alias_expansion: 10_000_000, ..Limits::default() };
    let t = Instant::now();
    let text = "[".repeat(deep) + "x" + &"]".repeat(deep);
    let docs = load_with_limits(&text, &limits).unwrap();
    let out = json::to_json(&docs[0], 0, &limits).unwrap();
    assert_eq!(out.len(), 2 * deep + 3);
    // aliases that each add a level: expansion depth beyond the parse depth
    let mut s = String::from("a0: &a0 [x]\n");
    for i in 1..2000 {
        s.push_str(&format!("a{i}: &a{i} [*a{}]\n", i - 1));
    }
    let docs = load_with_limits(&s, &limits).unwrap();
    assert!(json::to_json(&docs[0], 0, &limits).is_ok());
    println!("limits: {deep}-deep flow nesting and a 2000-level alias chain converted in {} ms", t.elapsed().as_millis());
}

#[test]
fn libyaml_indentation_mode() {
    let go = Limits { libyaml_indentation: true, ..Limits::default() };
    let scalar = |docs: &[yamlguard::Document], key: &str| -> String {
        let root = &docs[0].nodes[docs[0].root];
        let NodeKind::Mapping { entries, .. } = &root.kind else { panic!("mapping") };
        for (k, v) in entries {
            if let NodeKind::Scalar { value, .. } = &docs[0].nodes[*k].kind {
                if value == key {
                    if let NodeKind::Scalar { value, .. } = &docs[0].nodes[*v].kind {
                        return value.clone();
                    }
                }
            }
        }
        panic!("no {key}")
    };
    // YAML 1.2 rejects these; libyaml (go-yaml, PyYAML) reads them
    for text in ["a:\n  b: \"x\ny\"\n", "a:\n  b: [\n1]\n", "a:\n  b: 'x\n y'\n"] {
        assert!(load(text).is_err(), "{text:?} is invalid YAML 1.2");
        assert!(load_with_limits(text, &go).is_ok(), "{text:?} is read by libyaml");
    }
    let docs = load_with_limits("k: \"x\ny\"\n", &go).unwrap();
    assert_eq!(scalar(&docs, "k"), "x y");
    // go-yaml v4: an implicit key on an earlier line is reported where it is dropped
    let e = load_with_limits("a: 1\nb\nc: 2\n", &go).unwrap_err();
    assert_eq!((e.mark.line, e.message.as_str()), (2, "could not find expected ':' after this implicit key"));
    let e = load("a: 1\nb\nc: 2\n").unwrap_err();
    assert_eq!(e.mark.line, 1);
    // a flow ':' no deeper than the block, and unknown directives
    assert_eq!(load_with_limits("a:\n  b: {\nx: 1}\n", &go).unwrap_err().message, "mapping values are not allowed in this context");
    assert_eq!(load_with_limits("%FOO bar\n---\na: 1\n", &go).unwrap_err().message, "found unknown directive name");
    assert!(load("%FOO bar\n---\na: 1\n").is_ok());
}
