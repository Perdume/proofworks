//! The conformance gate: every example of SPEC.md and every case of
//! spec/cases/*.txt, whose expected values came from git, must come out
//! the same, path by path, including the deciding pattern.

use ignorespec::case::Case;
use std::path::Path;

fn spec_examples() -> Vec<Case> {
    let text =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("SPEC.md")).unwrap();
    let mut out = Vec::new();
    let mut lines = text.split_inclusive('\n');
    let mut n = 0;
    let mut lineno = 0;
    while let Some(l) = lines.next() {
        lineno += 1;
        if l.trim_end() == "```case" {
            n += 1;
            let start = lineno;
            let mut body = String::new();
            for l in lines.by_ref() {
                lineno += 1;
                if l.trim_end() == "```" {
                    break;
                }
                body.push_str(l);
            }
            out.push(Case::parse(&format!("SPEC.md example {n} (line {start})"), &body).unwrap());
        }
    }
    out
}

#[test]
fn spec_md_examples() {
    let cases = spec_examples();
    assert!(cases.len() >= 30, "only {} examples", cases.len());
    let mut errs = Vec::new();
    for c in &cases {
        assert!(
            c.expect.is_some(),
            "{}: no expect section (run spec_fill.py)",
            c.id
        );
        errs.extend(c.check());
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    println!(
        "conformance: SPEC.md {} examples, 0 mismatches",
        cases.len()
    );
}

#[test]
fn spec_cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/cases");
    let mut files: Vec<_> = Vec::new();
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p)
            } else {
                files.push(p)
            }
        }
    }
    files.sort();
    let (mut cases, mut paths, mut matched) = (0, 0, 0);
    let mut errs = Vec::new();
    for f in &files {
        if f.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        for c in Case::parse_many(&text).unwrap() {
            cases += 1;
            paths += c.universe().len();
            matched += c.expect.as_ref().map_or(0, Vec::len);
            assert!(c.expect.is_some(), "{}: no expect section", c.id);
            errs.extend(c.check());
        }
    }
    assert!(
        errs.is_empty(),
        "{} mismatches:\n{}",
        errs.len(),
        errs[..errs.len().min(40)].join("\n")
    );
    assert!(cases >= 2500, "only {cases} cases");
    println!(
        "conformance: spec/cases {cases} cases, {paths} paths ({matched} matched by a pattern), 0 mismatches"
    );
}
