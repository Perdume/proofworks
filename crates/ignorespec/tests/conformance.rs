//! The conformance gate: every example of SPEC.md and every case of
//! spec/cases/*.txt, whose expected values came from git, must come out
//! the same, path by path, including the deciding pattern.

use ignorespec::case::Case;
use ignorespec::glob;
use std::collections::BTreeSet;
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

/// spec/glob/*.txt: bash's own expansions (see `GlobCase`).
#[test]
#[allow(clippy::type_complexity)]
fn glob_cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/glob");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let (mut cases, mut words, mut pattern_checks) = (0, 0, 0);
    let mut errs = Vec::new();
    for f in &files {
        if f.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        for c in ignorespec::case::GlobCase::parse_many(&text).unwrap() {
            cases += 1;
            let want = c
                .expect
                .as_ref()
                .unwrap_or_else(|| panic!("{}: no expect section", c.id));
            words += want.len();
            errs.extend(c.check());
            // the per-path matcher agrees with the expansion
            let tree = c.mem_tree();
            let universe = c.universe();
            for w in glob::shell_words(&c.word) {
                let glob::Word::Pattern(p) = w else { continue };
                if p.split(|&b| b == b'/').any(|s| glob::dequote(s) == b"..") {
                    continue;
                }
                let expanded: BTreeSet<Vec<u8>> = glob::glob_pattern(&p, c.opts, &tree)
                    .iter()
                    .map(|o| {
                        o.split(|&b| b == b'/')
                            .filter(|s| !s.is_empty() && *s != b".")
                            .collect::<Vec<_>>()
                            .join(&b'/')
                    })
                    .filter(|o| !o.is_empty())
                    .collect();
                let g = glob::Glob::new(&p, c.opts);
                let matched: BTreeSet<Vec<u8>> = universe
                    .iter()
                    .filter(|(path, d)| g.matches(path, *d))
                    .map(|(path, _)| path.clone())
                    .collect();
                pattern_checks += 1;
                if expanded != matched {
                    errs.push(format!(
                        "{}: Glob::matches for {:?}: expansion {:?}, matcher {:?}",
                        c.id,
                        String::from_utf8_lossy(&p),
                        expanded
                            .iter()
                            .map(|x| String::from_utf8_lossy(x).into_owned())
                            .collect::<Vec<_>>(),
                        matched
                            .iter()
                            .map(|x| String::from_utf8_lossy(x).into_owned())
                            .collect::<Vec<_>>()
                    ));
                }
            }
        }
    }
    assert!(
        errs.is_empty(),
        "{} mismatches:\n{}",
        errs.len(),
        errs[..errs.len().min(60)].join("\n")
    );
    println!(
        "conformance: spec/glob {cases} cases, {words} words, 0 mismatches; Glob::matches agrees on {pattern_checks} patterns"
    );
}
