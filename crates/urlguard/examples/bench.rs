//! Throughput on the recorded differential inputs (30,785 URLs).
//! usage: cargo run --release -p urlguard --example bench -- tests/data/oracle-record.tsv
use std::hint::black_box;
use std::time::Instant;

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                it.next();
                let h: String = it.by_ref().take_while(|&d| d != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn run(name: &str, inputs: &[String], f: impl Fn(&str) -> bool) {
    let reps = 20;
    let t = Instant::now();
    let mut n = 0u64;
    for _ in 0..reps {
        for s in inputs {
            n += black_box(f(black_box(s))) as u64;
        }
    }
    let secs = t.elapsed().as_secs_f64();
    let total = (inputs.len() * reps) as f64;
    println!("{name:28} {:>8.2} M URLs/s  ({:.0} ns/URL, {n} ok)", total / secs / 1e6, secs / total * 1e9);
}

fn main() {
    let path = std::env::args().nth(1).expect("record path");
    let text = std::fs::read_to_string(path).unwrap();
    let all: Vec<String> = text.lines().filter(|l| !l.starts_with('#')).map(|l| unesc(l.split('\t').next().unwrap())).collect();
    let canonical: Vec<String> = text.lines().filter(|l| l.ends_with("\tcanonical")).map(|l| unesc(l.split('\t').next().unwrap())).collect();
    println!("{} recorded inputs, {} canonical", all.len(), canonical.len());
    run("Url::parse (all)", &all, |s| urlguard::Url::parse(s).is_ok());
    run("Url::parse (canonical)", &canonical, |s| urlguard::Url::parse(s).is_ok());
    run("analyze (all, 3 parsers)", &all, |s| urlguard::analyze(s).verdict() == urlguard::Verdict::Consistent);
    run("check (all)", &all, |s| urlguard::check(s, urlguard::HTTP_SCHEMES).is_ok());
    run("check (canonical)", &canonical, |s| urlguard::check(s, urlguard::HTTP_SCHEMES).is_ok());
}
