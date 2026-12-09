//! Invariants over every accepted record of the labeled corpora:
//! round trip, canonical fixed point, exact total order, and lint consistency.
use k8squantity::Quantity;
use k8squantity::harness::unesc;
use k8squantity::lint::{self, Finding};
use std::cmp::Ordering;
use std::fs;
use std::path::PathBuf;

fn accepted() -> Vec<(String, Quantity)> {
    let mut out = Vec::new();
    for name in ["realistic.tsv", "random-r4.tsv", "exhaustive4.tsv", "boundary.tsv", "fuzz.tsv"] {
        let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "data", name].iter().collect();
        let text = fs::read_to_string(&p).unwrap();
        for line in text.lines() {
            let mut cols = line.split('\t');
            let input = cols.next().unwrap();
            if cols.next() != Some("OK") {
                continue;
            }
            let raw = unesc(input);
            let Ok(s) = String::from_utf8(raw.clone()) else { continue };
            out.push((s, Quantity::parse_bytes(&raw).unwrap()));
        }
    }
    out
}

/// Independent exact comparison on (negative, digits, exp10) strings.
fn cmp_parts(a: &(bool, String, i64), b: &(bool, String, i64)) -> Ordering {
    let za = a.1 == "0";
    let zb = b.1 == "0";
    let sa = if za {
        0
    } else if a.0 {
        -1
    } else {
        1
    };
    let sb = if zb {
        0
    } else if b.0 {
        -1
    } else {
        1
    };
    if sa != sb || sa == 0 {
        return sa.cmp(&sb);
    }
    let ma = a.1.len() as i128 + a.2 as i128;
    let mb = b.1.len() as i128 + b.2 as i128;
    let mag = if ma != mb {
        ma.cmp(&mb)
    } else {
        let w = a.1.len().max(b.1.len());
        let pa = format!("{:0<w$}", a.1);
        let pb = format!("{:0<w$}", b.1);
        pa.cmp(&pb)
    };
    if sa < 0 { mag.reverse() } else { mag }
}

#[test]
fn round_trip_and_fixed_point() {
    let all = accepted();
    let mut changed = 0usize;
    for (input, q) in &all {
        let s = q.to_string();
        let q2 = Quantity::parse(&s).unwrap_or_else(|e| panic!("{input:?} -> {s:?} does not re-parse: {e}"));
        let flagged = lint::check(input).iter().any(|f| matches!(f, Finding::RoundTripChangesValue { .. }));
        let same_value = q2.cmp_value(q) == Ordering::Equal;
        assert_eq!(!same_value, flagged, "{input:?}: lint and round trip disagree");
        if same_value {
            // The canonical form is a fixed point.
            assert_eq!(q2.canonical(), q.canonical(), "{input:?}");
            let q3 = Quantity::parse(&q2.to_string()).unwrap();
            assert_eq!(q3.to_string(), q2.to_string(), "{input:?}");
        } else {
            changed += 1;
        }
    }
    println!("round trip: {} accepted records, {} change value on re-parse (all flagged by lint)", all.len(), changed);
}

#[test]
fn total_order_is_exact() {
    let all = accepted();
    let mut v: Vec<&Quantity> = all.iter().map(|(_, q)| q).collect();
    v.sort();
    for w in v.windows(2) {
        let (a, b) = (w[0].decimal_parts(), w[1].decimal_parts());
        assert_ne!(cmp_parts(&a, &b), Ordering::Greater, "{} > {}", w[0], w[1]);
    }
    // A deterministic sample of pairs against the independent comparator.
    let n = all.len();
    let mut x: u64 = 0x9E3779B97F4A7C15;
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let (i, j) = ((x % n as u64) as usize, ((x >> 32) % n as u64) as usize);
        let (a, b) = (&all[i].1, &all[j].1);
        assert_eq!(a.cmp_value(b), cmp_parts(&a.decimal_parts(), &b.decimal_parts()), "{} vs {}", all[i].0, all[j].0);
        assert_eq!(a.cmp_value(b), b.cmp_value(a).reverse());
    }
    println!("total order: {} sorted values, 200000 sampled pairs agree", v.len());
}

#[test]
fn display_matches_json() {
    for (_, q) in accepted().iter().take(20_000) {
        assert_eq!(q.to_json(), format!("\"{q}\""));
        let back = Quantity::from_json(q.to_json().as_bytes()).unwrap();
        assert_eq!(back.to_string(), Quantity::parse(&q.to_string()).unwrap().to_string());
    }
}
