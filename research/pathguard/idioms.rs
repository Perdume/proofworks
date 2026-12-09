// Replay oracle for the Rust checks in crates/pathguard/src/idiom.rs, run
// with std::path on this (Unix) host:
//   rustc -O -o idioms_rs idioms.rs && ./idioms_rs
// writes ../../crates/pathguard/tests/data/idioms-rust.tsv.
use std::fs;
use std::path::{Component, Path};

fn join_starts_with(base: &Path, p: &str) -> Option<String> {
    let full = base.join(p);
    if !full.starts_with(base) {
        return None;
    }
    Some(full.to_str().unwrap().to_string())
}

fn components_normal(base: &Path, p: &str) -> Option<String> {
    if !Path::new(p).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    let full = base.join(p);
    Some(full.to_str().unwrap().to_string())
}

fn main() {
    let cases = fs::read_to_string("idiom_cases.tsv").unwrap();
    let base = Path::new("/srv/app");
    let checks: [(&str, fn(&Path, &str) -> Option<String>); 2] =
        [("rust.join-starts-with", join_starts_with), ("rust.components-normal", components_normal)];
    let mut out = String::new();
    let mut n = 0;
    for (id, f) in checks {
        for line in cases.split_terminator('\n') {
            let (os, p) = line.split_once('\t').unwrap();
            if os != "posix" {
                continue;
            }
            let o = match f(base, p) {
                Some(full) => format!("opens:{full}"),
                None => "blocked".to_string(),
            };
            out.push_str(&format!("{id}\t{p}\t{o}\n"));
            n += 1;
        }
    }
    fs::write("../../crates/pathguard/tests/data/idioms-rust.tsv", out).unwrap();
    eprintln!("idioms-rust.tsv: {n} rows");
}
