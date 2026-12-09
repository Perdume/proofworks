//! Parser differentials on the oracle corpus: for every pair of decoders, the strings both
//! accept but read as different bytes, with the shortest example. Feeds FINDINGS.md.
#[path = "../tests/common/corpus.rs"]
mod corpus;

use b64strict::model::Model;

fn show(b: &[u8]) -> String {
    b.iter()
        .map(|&c| match c {
            b'\n' => "\\n".to_string(),
            b'\r' => "\\r".to_string(),
            b'\t' => "\\t".to_string(),
            0x20..=0x7e => (c as char).to_string(),
            _ => format!("\\x{c:02x}"),
        })
        .collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let cases = corpus::corpus();
    let ms = Model::ALL;
    let results: Vec<Vec<Option<Vec<u8>>>> = ms.iter().map(|m| cases.iter().map(|s| m.decode(s)).collect()).collect();
    // How many strings are accepted by at least one decoder, and read 2+ ways among acceptors.
    let mut multi = 0;
    let mut accepted_any = 0;
    let mut max_ways = (0, 0usize);
    for (i, s) in cases.iter().enumerate() {
        let mut distinct: Vec<&Vec<u8>> = Vec::new();
        for r in &results {
            if let Some(b) = &r[i] {
                if !distinct.contains(&b) {
                    distinct.push(b);
                }
            }
        }
        if !distinct.is_empty() {
            accepted_any += 1;
        }
        if distinct.len() >= 2 {
            multi += 1;
        }
        if distinct.len() > max_ways.0 || (distinct.len() == max_ways.0 && s.len() < cases[max_ways.1].len()) {
            max_ways = (distinct.len(), i);
        }
    }
    println!(
        "corpus: {} strings; {} accepted by some decoder; {} read as 2+ different byte strings by the decoders that accept them",
        cases.len(),
        accepted_any,
        multi
    );
    let (w, i) = max_ways;
    println!("most readings: {w} different byte strings from {:?}", show(&cases[i]));
    for (k, m) in ms.iter().enumerate() {
        if let Some(b) = &results[k][i] {
            println!("    {:<18} {}", m.name(), hex(b));
        }
    }
    println!();
    println!("pairs (a, b): strings both accept but read differently [shortest example]");
    for a in 0..ms.len() {
        for b in a + 1..ms.len() {
            let mut n = 0;
            let mut best: Option<usize> = None;
            for i in 0..cases.len() {
                if let (Some(x), Some(y)) = (&results[a][i], &results[b][i]) {
                    if x != y {
                        n += 1;
                        if best.is_none_or(|j| cases[i].len() < cases[j].len()) {
                            best = Some(i);
                        }
                    }
                }
            }
            if let Some(j) = best {
                println!(
                    "{:<17} {:<17} {:>7}  {:?}: {} vs {}",
                    ms[a].name(),
                    ms[b].name(),
                    n,
                    show(&cases[j]),
                    hex(results[a][j].as_ref().unwrap()),
                    hex(results[b][j].as_ref().unwrap())
                );
            }
        }
    }
}
