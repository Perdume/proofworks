//! Writes the generated request sets for the oracle run (research/multiguard/oracles/run.py).
//!
//!   cargo run --release -p multiguard --example corpus -- export FILE [R_COUNT] [R_START]
//!     (R_COUNT random requests of the r set and 3/10 as many of the c set)
//!
//! Lines: `<set><index> \t <case id> \t <content-type hex> \t <body hex>`.
#[path = "../tests/common/mod.rs"]
mod common;
use common::{cases, view};

use std::io::Write;

fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// `diag IN OUT`: per case `id \t framing rule or - \t semantic rules \t L view \t M view`.
fn diag(input: &str, out: &str) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
    for line in std::fs::read_to_string(input).unwrap().lines() {
        let c: Vec<&str> = line.split('\t').collect();
        let (ct, body) = (unhex(c[c.len() - 2]), unhex(c[c.len() - 1]));
        let d = multiguard::diagnose(&ct, &body);
        match d.form {
            Err(r) => writeln!(f, "{}\t{}\t\t\t", c[0], r.rule.code()).unwrap(),
            Ok(form) => {
                let mut soft: Vec<&str> = d.findings.iter().map(|r| r.rule.code()).collect();
                soft.sort();
                soft.dedup();
                writeln!(f, "{}\t-\t{}\t{}\t{}", c[0], soft.join(","), view::l_view(&form, &body), view::m_view(&form, &body)).unwrap()
            }
        }
    }
}

/// Escapes bytes for a TSV cell: printable ASCII as is, `\\`, `\r`, `\n`, `\t`, `\xNN`.
fn esc(b: &[u8]) -> String {
    let mut o = String::new();
    for &c in b {
        match c {
            b'\\' => o.push_str("\\\\"),
            b'\r' => o.push_str("\\r"),
            b'\n' => o.push_str("\\n"),
            b'\t' => o.push_str("\\t"),
            0x20..=0x7e => o.push(c as char),
            _ => o.push_str(&format!("\\x{c:02x}")),
        }
    }
    o
}

/// `witness OUT`: for every rule, the shortest recorded request that the rule
/// alone rejects and on which the parsers split (P01: on which it alone fires),
/// preferring requests one variant away from a plain body and real desyncs.
fn witness(out: &str) {
    use multiguard::{Rule, Target, diagnose};
    let rec = common::record();
    let xs = cases::x_set();
    let real = common::real();
    // rule -> (preference key, case name, content type, body, note)
    type Best = ((usize, usize, usize), String, Vec<u8>, Vec<u8>, String);
    let mut best: std::collections::BTreeMap<Rule, Best> = Default::default();
    let mut needed: std::collections::BTreeSet<(Rule, Target)> = Default::default();
    for e in &rec {
        let (ct, body) = match e.set {
            'x' => xs[e.index].render(),
            'r' => cases::r_case(e.index as u64).render(),
            'c' => cases::c_case(e.index as u64).render(),
            _ => (real[e.index].1.clone(), real[e.index].2.clone()),
        };
        let d = diagnose(&ct, &body);
        let groups = |pick: &dyn Fn(Target) -> bool| {
            let mut g: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
            for t in Target::ALL.into_iter().filter(|t| pick(*t)) {
                g.entry(e.get(t)).or_default().push(t.name());
            }
            g.into_iter().map(|(d, ts)| format!("{}{{{}}}", if d == "E" { "refuse" } else { "" }, ts.join(","))).collect::<Vec<_>>().join(" ")
        };
        let (rule, note) = match &d.form {
            Err(r) if e.split() => (r.rule, groups(&|_| true)),
            Err(_) => continue,
            Ok(form) => {
                let rules: std::collections::BTreeSet<Rule> = d.findings.iter().map(|f| f.rule).collect();
                let (l, m) = (view::digest(&view::l_view(form, &body)), view::digest(&view::m_view(form, &body)));
                let mut pick = None;
                for &r in rules.iter().filter(|r| **r != Rule::P01UnsafeFilename) {
                    // targets that read differently and that only this rule protects
                    let differ: Vec<Target> = r
                        .info()
                        .protects
                        .iter()
                        .filter(|t| e.get(*t) != if t.ordered() { &l } else { &m })
                        .filter(|t| !rules.iter().any(|o| *o != r && o.info().protects.contains(*t)))
                        .collect();
                    for t in &differ {
                        needed.insert((r, *t));
                    }
                    if !differ.is_empty() && pick.is_none() {
                        let names: Vec<&str> = differ.iter().map(|t| t.name()).collect();
                        pick = Some((r, format!("differ: {}", names.join(","))));
                    }
                }
                match pick {
                    Some(p) => p,
                    None if rules.len() == 1 && rules.contains(&Rule::P01UnsafeFilename) => (Rule::P01UnsafeFilename, "policy".to_string()),
                    None => continue,
                }
            }
        };
        // Prefer the x set (one variant away from a plain body), then two or more
        // distinct readings that are not refusals (a desync, not only a refusal), then the shortest.
        let readings = |ordered: bool| {
            let mut v: Vec<&str> = Target::ALL.iter().filter(|t| t.ordered() == ordered && e.get(**t) != "E").map(|t| e.get(*t)).collect();
            v.sort();
            v.dedup();
            v.len()
        };
        let distinct = readings(true).max(readings(false));
        let key = ((e.set != 'x') as usize, (distinct < 2) as usize, ct.len() + body.len());
        let name = format!("{}{}", e.set, e.index);
        if best.get(&rule).is_none_or(|b| key < b.0) {
            best.insert(rule, (key, name, ct, body, note));
        }
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
    writeln!(f, "# One minimal witness per rule, from the oracle record (`corpus witness`): rule, case, content type, body, parser split").unwrap();
    writeln!(f, "# (framing rules: the views each group of parsers produced; semantic rules: the protected parsers that read it differently)").unwrap();
    for r in Rule::ALL {
        match best.get(&r) {
            Some((_, name, ct, body, note)) => writeln!(f, "{}\t{name}\t{}\t{}\t{note}", r.code(), esc(ct), esc(body)).unwrap(),
            None => eprintln!("no witness for {r}"),
        }
        for t in r.info().protects.iter() {
            if !needed.contains(&(r, t)) {
                eprintln!("{r}: no recorded request where only it protects {} and {} reads differently", t.name(), t.name());
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() == 2 && a[1] == "rules" {
        for r in multiguard::Rule::ALL {
            let i = r.info();
            let t: Vec<&str> = i.protects.iter().map(|t| t.name()).collect();
            println!(
                "{}\t{}\t{}",
                i.code,
                if i.framing {
                    "framing"
                } else if i.split == "policy" {
                    "policy"
                } else {
                    "semantic"
                },
                t.join(",")
            );
        }
        return;
    }
    if a.len() == 3 && a[1] == "witness" {
        return witness(&a[2]);
    }
    if a.len() == 4 && a[1] == "diag" {
        return diag(&a[2], &a[3]);
    }
    if a.len() < 3 || a[1] != "export" {
        eprintln!("usage: corpus export FILE [R_COUNT] [R_START]");
        std::process::exit(2);
    }
    let rn: u64 = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(20_000);
    let rs: u64 = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(0);
    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[2]).unwrap());
    let mut n = 0;
    if rs == 0 {
        for (i, s) in cases::x_set().iter().enumerate() {
            let (ct, body) = s.render();
            writeln!(f, "x{i}\t{}\t{}\t{}", cases::case_id(&ct, &body), hex(&ct), hex(&body)).unwrap();
            n += 1;
        }
    }
    for i in rs..rs + rn {
        let (ct, body) = cases::r_case(i).render();
        writeln!(f, "r{i}\t{}\t{}\t{}", cases::case_id(&ct, &body), hex(&ct), hex(&body)).unwrap();
        n += 1;
    }
    for i in rs..rs + rn * 3 / 10 {
        let (ct, body) = cases::c_case(i).render();
        writeln!(f, "c{i}\t{}\t{}\t{}", cases::case_id(&ct, &body), hex(&ct), hex(&body)).unwrap();
        n += 1;
    }
    eprintln!("{n} cases written to {}", a[2]);
}
