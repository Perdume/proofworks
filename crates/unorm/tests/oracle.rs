//! Recorded oracles: Node's `String.prototype.normalize` (ICU, Unicode 17.0)
//! and CPython's `unicodedata.normalize` (Unicode 15.1) over the 24,592 inputs
//! of `data/oracle-cases.txt` (research/unorm/oracle; `make oracle-drift.unorm`
//! re-records them and requires byte-identical files).
//!
//! The normalization stability policy says an assigned character normalizes
//! the same way in every later version. So wherever every code point of the
//! input is assigned in the oracle's (older) Unicode version, unorm (18.0.0)
//! must give exactly the oracle's answer. Inputs with a code point the oracle
//! does not know yet (it treats it as unassigned: no decomposition, class 0)
//! may differ; those differences are counted and pinned here, and listed in
//! FINDINGS.md.
use unorm::Form;

fn parse_hex(s: &str) -> String {
    s.split_whitespace()
        .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
        .collect()
}

struct Tally {
    cases: usize,
    assigned: usize,
    unassigned: usize,
    unassigned_differ: usize,
}

fn run(oracle: &str, version_line: &str) -> Tally {
    let cases: Vec<String> = include_str!("data/oracle-cases.txt")
        .lines()
        .map(parse_hex)
        .collect();
    let mut lines = oracle.lines();
    assert_eq!(lines.next(), Some(version_line));
    let mut t = Tally {
        cases: 0,
        assigned: 0,
        unassigned: 0,
        unassigned_differ: 0,
    };
    for (input, line) in cases.iter().zip(lines.by_ref()) {
        let f: Vec<&str> = line.split(';').collect();
        assert_eq!(f.len(), 5, "{line}");
        let mut want: Vec<String> = Vec::with_capacity(4);
        for (i, field) in f[1..].iter().enumerate() {
            let w = match *field {
                "" => input.clone(),
                "c" if i == 2 => want[0].clone(),
                "d" if i == 3 => want[1].clone(),
                "k" if i == 3 => want[2].clone(),
                hex => parse_hex(hex),
            };
            want.push(w);
        }
        let got: Vec<String> = Form::ALL
            .iter()
            .map(|&form| unorm::normalize(form, input))
            .collect();
        t.cases += 1;
        match f[0] {
            "A" => {
                t.assigned += 1;
                for (i, form) in Form::ALL.iter().enumerate() {
                    assert_eq!(
                        got[i],
                        want[i],
                        "{form} of {:X?} ({version_line})",
                        input.chars().map(|c| c as u32).collect::<Vec<_>>()
                    );
                }
            }
            "U" => {
                t.unassigned += 1;
                if got != want {
                    t.unassigned_differ += 1;
                }
            }
            other => panic!("bad flag {other:?} in {line}"),
        }
    }
    assert!(
        lines.next().is_none(),
        "oracle file longer than oracle-cases.txt"
    );
    assert_eq!(t.cases, cases.len());
    t
}

#[test]
fn node_icu_unicode_17() {
    let t = run(
        include_str!("data/oracle-node.txt"),
        "# String.prototype.normalize, ICU Unicode 17.0",
    );
    eprintln!(
        "Node/ICU 17.0: {} cases, {} exact matches required and found, {} with a code point unassigned in 17.0 ({} of them differ: version difference)",
        t.cases, t.assigned, t.unassigned, t.unassigned_differ
    );
    assert_eq!(t.cases, 24_592);
    assert_eq!((t.unassigned, t.unassigned_differ), (194, 120));
}

#[test]
fn python_unicodedata_15_1() {
    let t = run(
        include_str!("data/oracle-python.txt"),
        "# unicodedata.normalize, Unicode 15.1.0",
    );
    eprintln!(
        "CPython unicodedata 15.1: {} cases, {} exact matches required and found, {} with a code point unassigned in 15.1 ({} of them differ: version difference)",
        t.cases, t.assigned, t.unassigned, t.unassigned_differ
    );
    assert_eq!(t.cases, 24_592);
    assert_eq!((t.unassigned, t.unassigned_differ), (1104, 238));
}
