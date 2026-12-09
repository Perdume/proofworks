//! Differential gate: every recorded document must produce exactly the line
//! the hashicorp/hcl v2.25.0 oracle printed for it (lexer tokens, the
//! canonical syntax tree or rejection, and the evaluated attribute values),
//! compared through the FNV-1a 64 hash stored in `tests/data/<family>.labels`.
//!
//! The documents and labels are recorded by `research/hclguard/record.py`
//! with the Go oracle in `research/hclguard/oracle/`; `make verify-full`
//! re-records them with a freshly built oracle and checks for drift.

use std::fs;
use std::path::PathBuf;

fn data(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn docs(family: &str) -> Vec<Vec<u8>> {
    let raw = data(&format!("{family}.docs"));
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let n = u32::from_le_bytes(raw[i..i + 4].try_into().unwrap()) as usize;
        out.push(raw[i + 4..i + 4 + n].to_vec());
        i += 4 + n;
    }
    out
}

struct Label {
    parse: u8,
    eval: u8,
    hash: u64,
}

fn labels(family: &str) -> Vec<Label> {
    String::from_utf8(data(&format!("{family}.labels")))
        .unwrap()
        .lines()
        .map(|l| {
            let b = l.as_bytes();
            Label {
                parse: b[0],
                eval: b[1],
                hash: u64::from_str_radix(&l[3..], 16).unwrap(),
            }
        })
        .collect()
}

fn fnv(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &c in b {
        h = (h ^ c as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn check(family: &str) {
    let docs = docs(family);
    let labels = labels(family);
    assert_eq!(
        docs.len(),
        labels.len(),
        "{family}: document and label counts differ"
    );
    let (mut ok, mut acc, mut rej, mut val, mut err) = (0, 0, 0, 0, 0);
    let mut bad = Vec::new();
    for (i, (d, l)) in docs.iter().zip(&labels).enumerate() {
        let line = hclguard::canon::oracle_line(d);
        if fnv(line.as_bytes()) == l.hash {
            ok += 1;
        } else if bad.len() < 5 {
            bad.push(format!(
                "  #{i}: doc {:?}\n      ours {line}",
                String::from_utf8_lossy(d)
            ));
        }
        match l.parse {
            b'A' => acc += 1,
            _ => rej += 1,
        }
        match l.eval {
            b'V' => val += 1,
            _ => err += 1,
        }
    }
    println!(
        "differential {family}: {ok}/{} identical to hashicorp/hcl v2.25.0 \
         ({acc} accepted, {rej} rejected; {val} evaluated, {err} eval errors)",
        docs.len()
    );
    assert!(
        bad.is_empty(),
        "{family}: {} mismatches\n{}",
        docs.len() - ok,
        bad.join("\n")
    );
}

#[test]
fn c1500() {
    check("c1500");
}

#[test]
fn regress() {
    check("regress");
}

#[test]
fn heredoc() {
    check("heredoc");
}

#[test]
fn parse() {
    check("parse");
}

#[test]
fn eval() {
    check("eval");
}
