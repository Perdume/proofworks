//! Differential replay: every record labeled by the Go oracle
//! (k8s.io/apimachinery v0.37.3, research/k8squantity/oracle) must come out
//! byte-identical from this crate.
use k8squantity::harness;
use std::fs;
use std::path::PathBuf;

fn data(name: &str) -> String {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "data", name].iter().collect();
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Replays one label file; `inputs` is the number of leading input columns.
fn replay(name: &str, mode: &str, inputs: usize) {
    let text = data(name);
    let mut n = 0usize;
    let mut bad = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.splitn(inputs + 1, '\t').collect();
        assert_eq!(cols.len(), inputs + 1, "{name}: malformed line {line:?}");
        let input = cols[..inputs].join("\t");
        let got = harness::run(mode, &(input.clone() + "\n"));
        let got = got.trim_end_matches('\n');
        n += 1;
        if got != line {
            bad.push(format!("  go:   {line}\n  rust: {got}"));
        }
    }
    println!("oracle {name}: {n} records, {} mismatches", bad.len());
    if !bad.is_empty() {
        panic!(
            "{name}: {} of {n} records differ from apimachinery:\n{}",
            bad.len(),
            bad[..bad.len().min(20)].join("\n")
        );
    }
    assert!(n > 0, "{name} is empty");
}

#[test]
fn realistic() {
    replay("realistic.tsv", "parse", 1);
}

#[test]
fn random_r4() {
    replay("random-r4.tsv", "parse", 1);
}

#[test]
fn exhaustive4() {
    replay("exhaustive4.tsv", "parse", 1);
}

#[test]
fn boundary() {
    replay("boundary.tsv", "parse", 1);
}

#[test]
fn fuzz() {
    replay("fuzz.tsv", "parse", 1);
}

#[test]
fn pairs() {
    replay("pairs.tsv", "pairs", 2);
}

#[test]
fn mul() {
    replay("mul.tsv", "mul", 2);
}

#[test]
fn json() {
    replay("json.tsv", "json", 1);
}
