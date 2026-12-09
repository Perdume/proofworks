//! Writes the generated request sets for the oracle run (research/multiguard/oracles/run.py).
//!
//!   cargo run --release -p multiguard --example corpus -- export FILE [R_COUNT] [R_START]
//!
//! Lines: `<set><index> \t <case id> \t <content-type hex> \t <body hex>`.
#[path = "../tests/common/cases.rs"]
mod cases;
#[path = "../tests/common/view.rs"]
mod view;

use std::io::Write;

fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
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
                writeln!(
                    f,
                    "{}\t-\t{}\t{}\t{}",
                    c[0],
                    soft.join(","),
                    view::l_view(&form, &body),
                    view::m_view(&form, &body)
                )
                .unwrap()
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
            writeln!(
                f,
                "x{i}\t{}\t{}\t{}",
                cases::case_id(&ct, &body),
                hex(&ct),
                hex(&body)
            )
            .unwrap();
            n += 1;
        }
    }
    for i in rs..rs + rn {
        let (ct, body) = cases::r_case(i).render();
        writeln!(
            f,
            "r{i}\t{}\t{}\t{}",
            cases::case_id(&ct, &body),
            hex(&ct),
            hex(&body)
        )
        .unwrap();
        n += 1;
    }
    eprintln!("{n} cases written to {}", a[2]);
}
