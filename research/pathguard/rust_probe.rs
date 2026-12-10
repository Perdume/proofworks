// Rust oracle: std::path on a Unix target. Build and run next to cases.txt:
//   rustc -O -o rust_probe rust_probe.rs && ./rust_probe
// writes ../../crates/pathguard/tests/data/rust.tsv.
use std::fs;
use std::path::{Component, Path};

const B: &str = "/srv/app";

fn comps(p: &Path) -> String {
    let v: Vec<String> = p
        .components()
        .map(|c| match c {
            Component::RootDir => "R".to_string(),
            Component::CurDir => "C".to_string(),
            Component::ParentDir => "P".to_string(),
            Component::Normal(s) => format!("N:{}", s.to_str().unwrap()),
            Component::Prefix(_) => unreachable!("no prefixes on unix"),
        })
        .collect();
    v.join("|")
}

fn main() {
    let cases = fs::read_to_string("cases.txt").unwrap();
    let base = Path::new(B);
    let mut out = String::from("# input\tjoin\tjoin.starts_with\tcomponents\tjoin.components\n");
    for p in cases.split_terminator('\n') {
        let j = base.join(p);
        let row = [
            j.to_str().unwrap().to_string(),
            (if j.starts_with(base) { "T" } else { "F" }).to_string(),
            comps(Path::new(p)),
            comps(&j),
        ];
        out.push_str(p);
        for v in &row {
            assert!(!v.contains('\t') && !v.contains('\n'));
            out.push('\t');
            out.push_str(v);
        }
        out.push('\n');
    }
    fs::write("../../crates/pathguard/tests/data/rust.tsv", out).unwrap();
    eprintln!("rust.tsv: {} rows", cases.split_terminator('\n').count());
}
