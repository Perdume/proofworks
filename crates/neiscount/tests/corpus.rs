//! The example corpus (tests/data/examples.tsv): per category, positive sentences must be
//! found with that category, negative ones (similar but allowed) must give no finding at all.
//! Recall and false alarms per category are pinned in tests/data/rates.tsv, so any change
//! to the rules shows up as a deliberate edit of that file.

use neiscount::{Level, RuleSet, check_area};
use std::collections::BTreeMap;

struct Row {
    year: u16,
    level: Level,
    area: Option<String>,
    positive: bool,
    category: String,
    text: String,
}

fn rows(src: &str) -> Vec<Row> {
    let mut out = Vec::new();
    for (n, line) in src.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 6, "examples.tsv line {}: {line:?}", n + 1);
        out.push(Row {
            year: f[0].parse().unwrap(),
            level: Level::parse(f[1]).unwrap(),
            area: (f[2] != "-").then(|| f[2].to_string()),
            positive: f[3] == "+",
            category: f[4].to_string(),
            text: f[5].to_string(),
        });
    }
    out
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
struct Tally {
    pos: usize,
    found: usize,
    neg: usize,
    alarms: usize,
}

fn evaluate(src: &str, verbose: bool) -> BTreeMap<String, Tally> {
    let mut sets: BTreeMap<(u16, Level), RuleSet> = BTreeMap::new();
    let mut t: BTreeMap<String, Tally> = BTreeMap::new();
    for r in rows(src) {
        let set = sets.entry((r.year, r.level)).or_insert_with(|| RuleSet::builtin(r.year, r.level).unwrap());
        let found = check_area(&r.text, set, r.area.as_deref());
        let e = t.entry(r.category.clone()).or_default();
        if r.positive {
            e.pos += 1;
            let hit = found.iter().any(|f| f.category == r.category);
            if hit {
                e.found += 1;
            } else if verbose {
                println!("MISS {} [{}]: {}", r.category, r.area.as_deref().unwrap_or("-"), r.text);
            }
        } else {
            e.neg += 1;
            if !found.is_empty() {
                e.alarms += 1;
                if verbose {
                    let what: Vec<String> =
                        found.iter().map(|f| format!("{}:{:?}", f.category, &r.text[f.span.clone()])).collect();
                    println!(
                        "ALARM {} [{}]: {} -> {}",
                        r.category,
                        r.area.as_deref().unwrap_or("-"),
                        r.text,
                        what.join(", ")
                    );
                }
            }
        }
    }
    t
}

fn table(t: &BTreeMap<String, Tally>) -> (String, [usize; 4]) {
    let mut table = String::from("# category\tpositives\tfound\tnegatives\tfalse_alarms\n");
    let mut sum = [0; 4];
    for (c, x) in t {
        table.push_str(&format!("{c}\t{}\t{}\t{}\t{}\n", x.pos, x.found, x.neg, x.alarms));
        for (k, v) in [x.pos, x.found, x.neg, x.alarms].into_iter().enumerate() {
            sum[k] += v;
        }
    }
    (table, sum)
}

/// Sentences written after the rules were tuned, never used to tune them: the honest
/// estimate. Misses are recorded, not fixed by special cases.
#[test]
fn holdout_rates_are_pinned() {
    let verbose = std::env::var("NEISCOUNT_VERBOSE").is_ok();
    let t = evaluate(include_str!("data/holdout.tsv"), verbose);
    let (table, [p, f, n, a]) = table(&t);
    println!(
        "holdout: recall {f}/{p} ({:.1}%), false alarms {a}/{n} ({:.1}%)",
        100.0 * f as f64 / p as f64,
        100.0 * a as f64 / n as f64
    );
    if std::env::var("NEISCOUNT_BLESS").is_ok() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/rates-holdout.tsv"), &table).unwrap();
        return;
    }
    assert_eq!(
        table,
        include_str!("data/rates-holdout.tsv"),
        "holdout rates changed; if intended, rerun with NEISCOUNT_BLESS=1"
    );
}

#[test]
fn corpus_rates_are_pinned() {
    let verbose = std::env::var("NEISCOUNT_VERBOSE").is_ok();
    let t = evaluate(include_str!("data/examples.tsv"), verbose);
    let mut table = String::from("# category\tpositives\tfound\tnegatives\tfalse_alarms\n");
    let (mut p, mut f, mut n, mut a) = (0, 0, 0, 0);
    for (c, x) in &t {
        table.push_str(&format!("{c}\t{}\t{}\t{}\t{}\n", x.pos, x.found, x.neg, x.alarms));
        p += x.pos;
        f += x.found;
        n += x.neg;
        a += x.alarms;
        assert!(x.pos >= 20 && x.neg >= 20, "{c}: needs at least 20 positive and 20 negative examples");
    }
    println!(
        "corpus: {} categories, recall {f}/{p} ({:.1}%), false alarms {a}/{n} ({:.1}%)",
        t.len(),
        100.0 * f as f64 / p as f64,
        100.0 * a as f64 / n as f64
    );
    let pinned = include_str!("data/rates.tsv");
    if std::env::var("NEISCOUNT_BLESS").is_ok() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/rates.tsv"), &table).unwrap();
        return;
    }
    assert_eq!(table, pinned, "recall or false alarms changed; if intended, rerun with NEISCOUNT_BLESS=1");
    // Floors, whatever is pinned.
    for (c, x) in &t {
        assert!(x.found * 10 >= x.pos * 9, "{c}: recall below 90%");
        assert!(x.alarms * 10 <= x.neg, "{c}: false alarms above 10%");
    }
}
