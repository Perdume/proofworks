//! Drift benchmark driver.
//!
//!   cargo run --release --example bench -- export DIR
//!       Write every case to DIR/<set>-<id>/ (base, new, drifted, expected
//!       when defined, plain.patch, unique.patch, unique1.patch) and
//!       DIR/index.tsv, for the oracle harness research/patchguard/oracles.py.
//!   cargo run --release --example bench -- summary
//!       patchguard and the git model on every set and patch kind.
//!   cargo run --release --example bench -- show SET KIND
//!       Print the cases where patchguard applied KIND wrongly in SET.

#[path = "../tests/common/drift.rs"]
mod drift;

use patchguard::{ApplyOptions, Selection, apply_hunks, parse};

fn run(patch: &[u8], target: &str, sel: Selection) -> Option<Vec<u8>> {
    let p = parse(patch).ok()?;
    apply_hunks(target.as_bytes(), &p.files[0].hunks, &ApplyOptions { selection: sel, unidiff_zero: false }).ok().map(|a| a.content)
}

fn class(out: &Option<Vec<u8>>, c: &drift::Case) -> char {
    match (out, &c.expected) {
        (None, _) => 'r',
        (Some(o), Some(e)) if o == e.as_bytes() => 'c',
        _ => 'w',
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cases = drift::cases();
    match args.first().map(String::as_str) {
        Some("export") => {
            let dir = std::path::PathBuf::from(args.get(1).expect("export DIR"));
            std::fs::create_dir_all(&dir).unwrap();
            let mut index = String::from("set\tid\tfamily\tops\tfingerprint\n");
            for c in &cases {
                let d = dir.join(format!("{}-{}", c.set, c.id));
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("base"), &c.base).unwrap();
                std::fs::write(d.join("new"), &c.new).unwrap();
                std::fs::write(d.join("drifted"), &c.drifted).unwrap();
                match &c.expected {
                    Some(e) => std::fs::write(d.join("expected"), e).unwrap(),
                    None => {
                        let _ = std::fs::remove_file(d.join("expected"));
                    }
                }
                for (kind, p) in drift::patches(c) {
                    std::fs::write(d.join(format!("{kind}.patch")), &p).unwrap();
                }
                let ops = if c.ops.is_empty() { String::from("none") } else { c.ops.join("+") };
                index.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", c.set, c.id, c.family, ops, drift::fingerprint(c)));
            }
            std::fs::write(dir.join("index.tsv"), index).unwrap();
            eprintln!("exported {} cases to {}", cases.len(), dir.display());
        }
        Some("summary") | None => {
            for set in ["probe", "mixed", "hostile"] {
                for k in 0..3 {
                    for sel in [Selection::Unique, Selection::GitNearest] {
                        let mut n = [0usize; 3];
                        for c in cases.iter().filter(|c| c.set == set) {
                            let ps = drift::patches(c);
                            let cl = class(&run(&ps[k].1, &c.drifted, sel), c);
                            n["crw".find(cl).unwrap()] += 1;
                        }
                        let kind = ["plain", "unique", "unique1"][k];
                        println!("{set:8} {kind:8} {sel:12?} correct {:5} refused {:5} wrong {:5}", n[0], n[1], n[2]);
                    }
                }
            }
        }
        Some("show") => {
            let set = args.get(1).expect("show SET KIND");
            let kind = args.get(2).expect("show SET KIND");
            for c in cases.iter().filter(|c| c.set == set) {
                let ps = drift::patches(c);
                let p = &ps.iter().find(|(k, _)| k == kind).expect("kind").1;
                let out = run(p, &c.drifted, Selection::Unique);
                if class(&out, c) == 'w' {
                    println!("== {} {} {} ops={:?}", c.set, c.id, c.family, c.ops);
                    println!("--- patch\n{}--- drifted\n{}", String::from_utf8_lossy(p), c.drifted);
                    match &c.expected {
                        Some(e) => println!("--- expected\n{e}"),
                        None => println!("--- expected: refuse"),
                    }
                    println!("--- got\n{}", String::from_utf8_lossy(out.as_ref().unwrap()));
                }
            }
        }
        Some(x) => panic!("unknown command {x}"),
    }
}
