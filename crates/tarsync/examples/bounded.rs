//! The bounded space B of `tests/common/bounded.rs`, for the real readers.
//!
//! `bounded write DIR [START COUNT]`: write every archive of B that tarsync
//! accepts (ambiguity rules) to `DIR/b<index>.tar`, printing `b INDEX PATH`.
//! `bounded models`: read archive paths on stdin, print each reader model's
//! digest (`-` if the model fails), in record order `g p o r 7 8`.
//! `bounded random START COUNT [DUMP]`: model check of the random generator
//! (`archgen::random`, the `r` set of `record.py`) over seeds
//! START..START+COUNT: every archive tarsync accepts must be listed exactly
//! by the six reader models. Prints a summary; counterexamples go to
//! `DUMP/r<seed>.tar` for the real readers.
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
        Some("random") => {
            let start: u64 = a[1].parse().unwrap();
            let count: u64 = a[2].parse().unwrap();
            let dump = a.get(3).cloned();
            let threads = std::thread::available_parallelism().map_or(4, |p| p.get()) as u64;
            let t0 = std::time::Instant::now();
            let parts: Vec<(u64, Vec<String>)> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..threads)
                    .map(|k| {
                        let dump = dump.clone();
                        s.spawn(move || {
                            let (mut acc, mut cex) = (0u64, Vec::new());
                            let mut seed = start + k;
                            while seed < start + count {
                                let ar = common::generate("r", seed);
                                if let Ok(c) = tarsync::verify_with(&ar, tarsync::Policy::AMBIGUITY_ONLY) {
                                    acc += 1;
                                    let want = common::listing_text(&ar, &c);
                                    for ((letter, _), l) in models::READERS.iter().zip(&models::run_all(&ar)) {
                                        let why = match &l.err {
                                            Some(e) => format!("fails: {e}"),
                                            None if models::listing_text(l) != want => "lists other members".into(),
                                            None => continue,
                                        };
                                        cex.push(format!("r{seed}: {letter} {why}"));
                                        if let Some(d) = &dump {
                                            std::fs::create_dir_all(d).unwrap();
                                            std::fs::write(format!("{d}/r{seed}.tar"), &ar).unwrap();
                                        }
                                    }
                                }
                                seed += threads;
                            }
                            (acc, cex)
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let acc: u64 = parts.iter().map(|p| p.0).sum();
            let cex: Vec<&String> = parts.iter().flat_map(|p| &p.1).collect();
            for c in cex.iter().take(40) {
                writeln!(out, "  {c}").unwrap();
            }
            writeln!(
                out,
                "random model check: seeds {start}..{}, {count} archives, {acc} accepted, {} counterexamples against six reader models ({:.0} s)",
                start + count,
                cex.len(),
                t0.elapsed().as_secs_f64()
            )
            .unwrap();
            out.flush().unwrap();
            if !cex.is_empty() {
                std::process::exit(1);
            }
        }
        _ => panic!("usage: bounded write DIR [START COUNT] | bounded models | bounded random START COUNT [DUMP]"),
    }
}
