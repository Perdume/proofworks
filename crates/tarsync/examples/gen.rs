//! Write generated archives: `gen SET START COUNT OUTDIR` (SET = x | r).
//! Prints one line per archive: `SET INDEX PATH`.
#[path = "../tests/common/mod.rs"]
mod common;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (set, start, count, dir) = (&a[0], a[1].parse::<u64>().unwrap(), a[2].parse::<u64>().unwrap(), &a[3]);
    std::fs::create_dir_all(dir).unwrap();
    let total = if set == "x" { common::archgen::EXHAUSTIVE } else { u64::MAX };
    for i in start..(start + count).min(total) {
        let p = format!("{dir}/{set}{i}.tar");
        std::fs::write(&p, common::generate(set, i)).unwrap();
        println!("{set} {i} {p}");
    }
}
