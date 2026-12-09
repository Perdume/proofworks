//! diff_keyed against pandas (research/tablediff/oracle.py): the committed 500-case corpus in
//! `make verify`, and a fresh 10,000-case corpus in `make verify-full` (TABLEDIFF_ORACLE).
use tablediff::{DiffOptions, Normalize, Table, diff_keyed};

#[derive(Default)]
struct Case {
    id: String,
    norm: Normalize,
    ignore_order: bool,
    key: Vec<usize>,
    ha: Vec<String>,
    ra: Vec<Vec<String>>,
    hb: Vec<String>,
    rb: Vec<Vec<String>>,
    added: Vec<usize>,
    removed: Vec<usize>,
    changes: Vec<[usize; 4]>,
    dupa: Vec<Vec<usize>>,
    dupb: Vec<Vec<usize>>,
    blanka: Vec<usize>,
    blankb: Vec<usize>,
    moved: usize,
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                other => panic!("bad escape {other:?}"),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn nums(rest: &str) -> Vec<usize> {
    rest.split_whitespace().map(|x| x.parse().unwrap()).collect()
}

fn parse(text: &str) -> Vec<Case> {
    let mut cases = Vec::new();
    let mut c = Case::default();
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let (tag, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
        let cells = || rest.split('\t').map(unesc).collect::<Vec<String>>();
        match tag {
            "case" => c = Case { id: rest.to_string(), ..Case::default() },
            "opts" => {
                for kv in rest.split_whitespace() {
                    let (k, v) = kv.split_once('=').unwrap();
                    let on = v == "1";
                    match k {
                        "spaces" => c.norm.spaces = on,
                        "ignore_case" => c.norm.ignore_case = on,
                        "numbers" => c.norm.numbers = on,
                        "width" => c.norm.width = on,
                        "ignore_order" => c.ignore_order = on,
                        _ => panic!("opt {k}"),
                    }
                }
            }
            "key" => c.key = nums(rest),
            "ha" => c.ha = cells(),
            "ra" => c.ra.push(cells()),
            "hb" => c.hb = cells(),
            "rb" => c.rb.push(cells()),
            "added" => c.added = nums(rest),
            "removed" => c.removed = nums(rest),
            "change" => {
                let v = nums(rest);
                c.changes.push([v[0], v[1], v[2], v[3]]);
            }
            "dupa" => c.dupa.push(nums(rest)),
            "dupb" => c.dupb.push(nums(rest)),
            "blanka" => c.blanka = nums(rest),
            "blankb" => c.blankb = nums(rest),
            "moved" => c.moved = rest.trim().parse().unwrap(),
            "end" => cases.push(std::mem::take(&mut c)),
            _ => panic!("unknown line {line:?}"),
        }
    }
    cases
}

fn check(path: &str) -> usize {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let cases = parse(&text);
    assert!(!cases.is_empty());
    let mut cells = 0;
    for c in &cases {
        let a = Table::new(c.ha.clone(), c.ra.clone());
        let b = Table::new(c.hb.clone(), c.rb.clone());
        let opts = DiffOptions { normalize: c.norm, ignore_order: c.ignore_order, ..DiffOptions::default() };
        let d = diff_keyed(&a, &b, &c.key, &opts).unwrap_or_else(|e| panic!("case {}: {e}", c.id));
        let at = |what: &str| format!("case {} ({what})", c.id);
        assert_eq!(d.added_rows, c.added, "{}", at("added"));
        assert_eq!(d.removed_rows, c.removed, "{}", at("removed"));
        let got: Vec<[usize; 4]> = d.changed.iter().map(|x| [x.row_a, x.row_b, x.col, x.col_b]).collect();
        assert_eq!(got, c.changes, "{}", at("changed cells"));
        let mut da: Vec<Vec<usize>> = d.dup_keys_a.iter().map(|k| k.rows.clone()).collect();
        let mut db: Vec<Vec<usize>> = d.dup_keys_b.iter().map(|k| k.rows.clone()).collect();
        da.sort();
        db.sort();
        assert_eq!((da, db), (c.dupa.clone(), c.dupb.clone()), "{}", at("duplicate keys"));
        assert_eq!((&d.blank_keys_a, &d.blank_keys_b), (&c.blanka, &c.blankb), "{}", at("blank keys"));
        assert_eq!(d.moved.len(), c.moved, "{}", at("moved count"));
        cells += got.len();
    }
    println!(
        "oracle: {} cases from {path} agree with pandas merge(indicator=True) ({cells} changed cells)",
        cases.len()
    );
    cases.len()
}

#[test]
fn committed_corpus() {
    check(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/oracle-500.txt"));
}

#[test]
fn fresh_corpus() {
    if let Ok(path) = std::env::var("TABLEDIFF_ORACLE") {
        check(&path);
    }
}
