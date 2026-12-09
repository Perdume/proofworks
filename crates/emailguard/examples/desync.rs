//! Summarize desync verdicts over a hex corpus: counts per verdict, per pair of
//! models that read different domains, and the shortest example of each pair.
//!
//!     cargo run --release -p emailguard --example desync -- corpus.hex
use std::collections::BTreeMap;

use emailguard::desync::{Verdict, analyze};

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    String::from_utf8(b).unwrap()
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: desync <corpus.hex>");
    let mut verdicts: BTreeMap<Verdict, usize> = BTreeMap::new();
    let mut pairs: BTreeMap<(String, String, &str), (usize, String)> = BTreeMap::new();
    let mut unstable: BTreeMap<&str, (usize, String)> = BTreeMap::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let s = unhex(line);
        let a = analyze(&s);
        let v = a.verdict();
        *verdicts.entry(v).or_default() += 1;
        for m in a.unstable() {
            let e = unstable.entry(m.id()).or_insert((0, s.clone()));
            e.0 += 1;
            if s.len() < e.1.len() {
                e.1 = s.clone();
            }
        }
        let acc: Vec<_> = a.accepting().collect();
        for x in &acc {
            for y in &acc {
                if x.model >= y.model {
                    continue;
                }
                let kind = if x.domain != y.domain {
                    "domain"
                } else if x.local != y.local {
                    "local"
                } else {
                    continue;
                };
                let e = pairs.entry((x.model.id().into(), y.model.id().into(), kind)).or_insert((0, s.clone()));
                e.0 += 1;
                if s.len() < e.1.len() {
                    e.1 = s.clone();
                }
            }
        }
    }
    for (v, n) in &verdicts {
        println!("{:<13}{n}", v.name());
    }
    println!();
    for ((a, b, k), (n, ex)) in &pairs {
        println!("{k:<7}{a:<17}{b:<17}{n:>6}  {ex:?}");
    }
    println!();
    for (m, (n, ex)) in &unstable {
        println!("unstable {m:<17}{n:>6}  {ex:?}");
    }
}
