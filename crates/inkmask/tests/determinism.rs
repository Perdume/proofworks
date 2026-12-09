//! The same bytes every time and everywhere.
//!
//! - `golden`: a hash of every output for 48 scenes x 4 option sets must equal
//!   `tests/data/digest.txt` (re-record after a deliberate change with
//!   `INKMASK_BLESS=1`). The scenes use only basic float operations, `sqrt`
//!   and `floor`, so they are the same on every platform.
//! - `wasm_cases`: with `INKMASK_WASM_DIR` set, write those inputs and the
//!   native hashes for `research/inkmask/wasmcheck`, which runs the
//!   wasm32-unknown-unknown build in Node and compares.
mod common;
use common::*;
use inkmask::{Ink, Options, extract};
use std::fmt::Write as _;

fn option_sets() -> Vec<Options> {
    vec![
        Options::default(),
        Options { ink: Ink::Red, softness: 0, min_speck: Some(0), ..Options::default() },
        Options { ink: Ink::Black, threshold: Some(150), softness: 100, flatten: false, ..Options::default() },
        Options {
            ink: Ink::Rgb([60, 70, 150]),
            recolor: Some([10, 20, 30]),
            min_speck: Some(40),
            ..Options::default()
        },
    ]
}

fn cases() -> Vec<(String, Scene, Options)> {
    let mut v = Vec::new();
    for &kind in &KINDS {
        for i in 0..8u64 {
            let seed = 70_000 + i * 16 + kind as u64;
            for (j, o) in option_sets().into_iter().enumerate() {
                v.push((format!("{}-{i}-{j}", kind.name()), scene(kind, seed), o));
            }
        }
    }
    v
}

#[test]
fn golden() {
    let mut text = String::new();
    let mut all = Vec::new();
    for (name, s, o) in cases() {
        let out = extract(s.w as u32, s.h as u32, &s.rgba, &o).unwrap();
        let again = extract(s.w as u32, s.h as u32, &s.rgba, &o).unwrap();
        assert!(out == again, "{name}: two runs differ");
        let d = digest(&out);
        all.extend_from_slice(&d.to_le_bytes());
        writeln!(text, "{name}\t{:016x}\t{}", fnv(&s.rgba), format_args!("{d:016x}")).unwrap();
    }
    writeln!(text, "all\t-\t{:016x}", fnv(&all)).unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/digest.txt");
    if std::env::var_os("INKMASK_BLESS").is_some() {
        std::fs::write(&path, &text).unwrap();
        println!("determinism: recorded {}", path.display());
        return;
    }
    let want = std::fs::read_to_string(&path).expect("tests/data/digest.txt (record with INKMASK_BLESS=1)");
    for (a, b) in want.lines().zip(text.lines()) {
        let (na, nb) = (a.split('\t').nth(1), b.split('\t').nth(1));
        assert_eq!(na, nb, "the synthetic input changed (generator not deterministic here?): {a} / {b}");
        assert_eq!(a, b, "output changed; INKMASK_BLESS=1 re-records after a deliberate change");
    }
    assert_eq!(want.lines().count(), text.lines().count());
    println!("determinism: 192 outputs (48 scenes x 4 option sets) equal the recorded hashes, each run twice");
}

#[test]
fn wasm_cases() {
    let Some(dir) = std::env::var_os("INKMASK_WASM_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut tsv = String::new();
    for (name, s, o) in cases() {
        let file = format!("{name}.rgba");
        std::fs::write(dir.join(&file), &s.rgba).unwrap();
        let d = digest(&extract(s.w as u32, s.h as u32, &s.rgba, &o).unwrap());
        writeln!(tsv, "{file}\t{}\t{}\t{}\t{d:016x}", s.w, s.h, opts_tsv(&o)).unwrap();
    }
    std::fs::write(dir.join("cases.tsv"), tsv).unwrap();
    println!("determinism: wrote 192 cases for the wasm check to {}", dir.display());
}
