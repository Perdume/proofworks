//! The recorded oracle corpus (research/globdiff/gen.py): every dialect
//! gives the answer the real program gave, for every recorded path.

use globdiff::{Dialect, Options, PatternError, matches};
use std::collections::BTreeMap;

struct Group {
    pattern: String,
    opts: Options,
    paths: Vec<String>,
    results: Vec<(String, String)>,
}

fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => o.push('\\'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let mut h = String::new();
                for d in it.by_ref() {
                    if d == '}' {
                        break;
                    }
                    h.push(d);
                }
                o.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
            }
            x => panic!("bad escape {x:?}"),
        }
    }
    o
}

fn parse(text: &str) -> Vec<Group> {
    let mut out = Vec::new();
    let mut cur: Option<Group> = None;
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        if line.is_empty() {
            if let Some(g) = cur.take() {
                out.push(g);
            }
            continue;
        }
        let (tag, rest) = line.split_at(2);
        match tag {
            "P " => cur = Some(Group { pattern: unesc(rest), opts: Options::default(), paths: vec![], results: vec![] }),
            "O " => {
                let g = cur.as_mut().unwrap();
                g.opts.dot = rest.contains('d');
                g.opts.nocase = rest.contains('n');
                g.opts.match_base = rest.contains('b');
            }
            "F " => cur.as_mut().unwrap().paths = rest.split('\t').map(unesc).collect(),
            "R " => {
                let (d, r) = rest.split_once(' ').unwrap();
                cur.as_mut().unwrap().results.push((d.to_string(), r.to_string()));
            }
            _ => panic!("bad line {line:?}"),
        }
    }
    if let Some(g) = cur.take() {
        out.push(g);
    }
    out
}

/// Directories of the laid-out tree: a path with a trailing `/`, or a
/// prefix of another path of the group (`ab` is a directory when `ab/` is
/// also recorded).
fn is_dir(path: &str, all: &[String]) -> bool {
    if path.ends_with('/') {
        return true;
    }
    all.iter().any(|q| q.len() > path.len() && q.starts_with(path) && q.as_bytes()[path.len()] == b'/')
}

fn check(name: &str, text: &str) {
    let groups = parse(text);
    let mut stats: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut shown = 0;
    let only = std::env::var("GLOBDIFF_ONLY").ok();
    for g in &groups {
        for (d, r) in &g.results {
            if only.as_ref().is_some_and(|o| !o.split(',').any(|x| x == d)) {
                continue;
            }
            let dialect = Dialect::from_id(d).unwrap_or_else(|| panic!("unknown dialect {d}"));
            for (path, want) in g.paths.iter().zip(r.chars()) {
                if want == '-' {
                    continue;
                }
                if want == 'E' && d == "editorconfig" {
                    // The EditorConfig Python core raises re.error for this
                    // section name (FINDINGS.md); globdiff gives ecfg's answer.
                    stats.entry("editorconfig-raises".into()).or_default().0 += 1;
                    continue;
                }
                let opts = Options { is_dir: is_dir(path, &g.paths), ..g.opts };
                let got = matches(dialect, &g.pattern, path, &opts);
                if d == "editorconfig" && matches!(got, Err(PatternError::Unsupported(_))) {
                    // A bracket expression whose meaning core-py leaves to
                    // Python's `re` (FINDINGS.md); globdiff does not answer.
                    stats.entry("editorconfig-python-class".into()).or_default().0 += 1;
                    continue;
                }
                let ok = match (want, &got) {
                    ('1', Ok(true)) | ('0', Ok(false)) | ('E', Err(PatternError::Rejected(_))) => true,
                    _ => false,
                };
                if dialect == Dialect::Minimatch11 {
                    // minimatch 11 answers from its path prefilter unless the
                    // previous call used the same path; both must agree.
                    if let Ok(Some((pre, full))) = globdiff::dialect::minimatch11::paths_agree(&g.pattern, path, &opts) {
                        let e = stats.entry("minimatch11-prefilter".into()).or_default();
                        e.0 += 1;
                        if pre != full {
                            e.1 += 1;
                            println!("PREFILTER {:?} {:?} opts={:?}: prefilter {pre}, full {full}", g.pattern, path, g.opts);
                        }
                    }
                }
                let e = stats.entry(d.clone()).or_default();
                e.0 += 1;
                if !ok {
                    e.1 += 1;
                    if shown < std::env::var("GLOBDIFF_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(40) {
                        shown += 1;
                        println!("MISMATCH {d} {:?} {:?} opts={:?}: want {want}, got {got:?}", g.pattern, path, g.opts);
                    }
                }
            }
        }
    }
    let total: usize = stats.values().map(|s| s.0).sum();
    let bad: usize = stats.values().map(|s| s.1).sum();
    let per: Vec<String> = stats.iter().map(|(d, (n, b))| format!("{d} {n}/{b}")).collect();
    println!("conformance {name}: {} groups, {total} answers, {bad} mismatches ({})", groups.len(), per.join(", "));
    assert_eq!(bad, 0, "{name}: {bad} answers differ from the recorded oracle");
}

#[test]
fn random() {
    check("random", include_str!("corpus/random.txt"));
}

#[test]
fn suites() {
    check("suites", include_str!("corpus/suites.txt"));
}

#[test]
fn findings() {
    check("findings", include_str!("corpus/findings.txt"));
}
