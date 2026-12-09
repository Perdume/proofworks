//! Differential tooling (not part of the library):
//!
//!   difftool gen KIND START COUNT OUT.frames              generate documents
//!   difftool corpus OUT.frames NAMES.txt                  the checked-in corpus as frames + names
//!   difftool hash-lines IN.txt                            hash32 of each line (recorded labels)
//!   difftool dump IN.frames                               canonical lines
//!   difftool hashes IN.frames                             FNV-1a of each canonical line
//!   difftool diff IN.frames ORACLE.txt [MAX]              compare with oracle lines
//!   difftool users IN.frames IMAGE_ORACLE.txt [MAX]        final USER vs dockerfile2llb
use std::io::{BufRead, Read, Write};

#[path = "../tests/common/corpus.rs"]
mod corpus;
#[path = "../tests/common/generate.rs"]
mod generator;

fn read_frames(p: &str) -> Vec<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(p)
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    corpus::read_frames_bytes(&data)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    match a.first().map(String::as_str) {
        Some("gen") => {
            let (kind, start, count) = (
                &a[1],
                a[2].parse::<u64>().unwrap(),
                a[3].parse::<u64>().unwrap(),
            );
            let seeds = if kind == "mutate" {
                corpus::seeds()
            } else {
                Vec::new()
            };
            let mut f = std::io::BufWriter::new(std::fs::File::create(&a[4]).unwrap());
            for i in start..start + count {
                let d = generator::doc(kind, i, &seeds);
                f.write_all(&(d.len() as u32).to_le_bytes()).unwrap();
                f.write_all(&d).unwrap();
            }
        }
        Some("corpus") => {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&a[1]).unwrap());
            let mut names = std::io::BufWriter::new(std::fs::File::create(&a[2]).unwrap());
            for (name, d) in corpus::load_corpus() {
                f.write_all(&(d.len() as u32).to_le_bytes()).unwrap();
                f.write_all(&d).unwrap();
                writeln!(names, "{name}").unwrap();
            }
        }
        Some("label-corpus") => {
            // NAMES ORACLE: full canonical lines for our own small corpora,
            // `H:hash32` for third-party documents and long lines.
            let names: Vec<String> = std::io::BufReader::new(std::fs::File::open(&a[1]).unwrap())
                .lines()
                .map(|l| l.unwrap())
                .collect();
            let lines: Vec<Vec<u8>> = std::io::BufReader::new(std::fs::File::open(&a[2]).unwrap())
                .split(b'\n')
                .map(|l| l.unwrap())
                .collect();
            assert_eq!(names.len(), lines.len());
            for (n, l) in names.iter().zip(&lines) {
                out.write_all(n.as_bytes()).unwrap();
                out.write_all(b"\t").unwrap();
                if n.starts_with("buildkit/") || l.len() > 2000 {
                    writeln!(out, "H:{}", corpus::hash32(l)).unwrap();
                } else {
                    out.write_all(l).unwrap();
                    out.write_all(b"\n").unwrap();
                }
            }
        }
        Some("hash-lines") => {
            for l in std::io::BufReader::new(std::fs::File::open(&a[1]).unwrap()).split(b'\n') {
                writeln!(out, "{}", corpus::hash32(&l.unwrap())).unwrap();
            }
        }
        Some("dump") | Some("hashes") => {
            for d in read_frames(&a[1]) {
                let line = dockerguard::dump::canonical(&dockerguard::parse(&d));
                if a[0] == "dump" {
                    out.write_all(&line).unwrap();
                    out.write_all(b"\n").unwrap();
                } else {
                    writeln!(out, "{}", corpus::hash32(&line)).unwrap();
                }
            }
        }
        Some("diff") => {
            let docs = read_frames(&a[1]);
            let oracle: Vec<Vec<u8>> = std::io::BufReader::new(std::fs::File::open(&a[2]).unwrap())
                .split(b'\n')
                .map(|l| l.unwrap())
                .collect();
            assert_eq!(docs.len(), oracle.len(), "frame/oracle count mismatch");
            let max: usize = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(3);
            let mut bad = 0;
            for (i, (d, o)) in docs.iter().zip(&oracle).enumerate() {
                let mine = dockerguard::dump::canonical(&dockerguard::parse(d));
                if &mine != o {
                    bad += 1;
                    if bad <= max {
                        let mut q = Vec::new();
                        dockerguard::dump::esc(&mut q, d);
                        writeln!(out, "--- doc {i}: {}", String::from_utf8_lossy(&q)).unwrap();
                        writeln!(out, "go: {}", String::from_utf8_lossy(o)).unwrap();
                        writeln!(out, "rs: {}", String::from_utf8_lossy(&mine)).unwrap();
                    }
                }
            }
            writeln!(out, "{} documents, {} mismatches", docs.len(), bad).unwrap();
            if bad > 0 {
                out.flush().unwrap();
                std::process::exit(1);
            }
        }
        Some("users") => {
            let docs = read_frames(&a[1]);
            let oracle: Vec<String> = std::io::BufReader::new(std::fs::File::open(&a[2]).unwrap())
                .lines()
                .map(|l| l.unwrap())
                .collect();
            assert_eq!(docs.len(), oracle.len(), "frame/oracle count mismatch");
            let max: usize = a.get(3).map(|s| s.parse().unwrap()).unwrap_or(3);
            let (mut checked, mut skipped, mut bad) = (0, 0, 0);
            for (i, (d, o)) in docs.iter().zip(&oracle).enumerate() {
                match corpus::predicted_user(d) {
                    Some(p) if corpus::oracle_user(o).is_some() => {
                        let got = corpus::oracle_user(o).unwrap();
                        checked += 1;
                        if p != got {
                            bad += 1;
                            if bad <= max {
                                let mut q = Vec::new();
                                dockerguard::dump::esc(&mut q, d);
                                writeln!(out, "--- doc {i}: {}", String::from_utf8_lossy(&q))
                                    .unwrap();
                                writeln!(out, "buildkit user={got} dockerguard user={p}").unwrap();
                            }
                        }
                    }
                    _ => skipped += 1,
                }
            }
            writeln!(out, "{} documents: {checked} compared, {skipped} skipped (build error or dynamic), {bad} mismatches", docs.len())
                .unwrap();
            if bad > 0 {
                out.flush().unwrap();
                std::process::exit(1);
            }
        }
        Some("lintstats") => {
            let docs = read_frames(&a[1]);
            let mut counts: std::collections::BTreeMap<(&str, &str), (usize, usize)> =
                Default::default();
            for d in &docs {
                let rep = dockerguard::lint(d);
                let mut seen = std::collections::BTreeSet::new();
                for f in &rep.findings {
                    let e = counts
                        .entry((f.rule.code, f.severity.as_str()))
                        .or_default();
                    e.0 += 1;
                    if seen.insert((f.rule.code, f.severity.as_str())) {
                        e.1 += 1;
                    }
                }
            }
            writeln!(out, "{} documents", docs.len()).unwrap();
            for ((code, sev), (n, files)) in counts {
                writeln!(out, "{code} {sev:7} {n:6} findings in {files:5} files").unwrap();
            }
        }
        _ => {
            eprintln!("usage: difftool gen|dump|hashes|diff|users|lintstats ...");
            std::process::exit(2);
        }
    }
}
