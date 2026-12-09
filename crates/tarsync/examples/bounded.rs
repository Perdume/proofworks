//! The bounded space B of `tests/common/bounded.rs`, for the real readers.
//!
//! `bounded write DIR [START COUNT]`: write every archive of B that tarsync
//! accepts (ambiguity rules) to `DIR/b<index>.tar`, printing `b INDEX PATH`.
//! `bounded models`: read archive paths on stdin, print each reader model's
//! digest (`-` if the model fails), in record order `g p o r 7 8`.
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/models/mod.rs"]
mod models;

use std::io::{BufRead, Write};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    match a.first().map(String::as_str) {
        Some("write") => {
            let dir = &a[1];
            let start: u64 = a.get(2).map_or(0, |s| s.parse().unwrap());
            let count: u64 = a.get(3).map_or(u64::MAX, |s| s.parse().unwrap());
            std::fs::create_dir_all(dir).unwrap();
            for i in start..start.saturating_add(count).min(common::bounded::count()) {
                let (_, ar) = common::bounded::generate(i);
                if tarsync::verify_with(&ar, tarsync::Policy::AMBIGUITY_ONLY).is_ok() {
                    let p = format!("{dir}/b{i}.tar");
                    std::fs::write(&p, &ar).unwrap();
                    writeln!(out, "b {i} {p}").unwrap();
                }
            }
        }
        Some("models") => {
            for line in std::io::stdin().lock().lines() {
                let p = line.unwrap();
                let ar = std::fs::read(&p).unwrap();
                let d: Vec<String> = models::run_all(&ar).iter().map(|l| models::digest(l).unwrap_or("-".into())).collect();
                writeln!(out, "{p} {}", d.join(" ")).unwrap();
            }
        }
        _ => panic!("usage: bounded write DIR [START COUNT] | bounded models"),
    }
}
