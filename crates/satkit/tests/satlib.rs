//! SATLIB uniform random 3-SAT: the committed sample in the quick gate, the whole sets in
//! `make verify-full` (research/satkit/satlib_full.sh, which also runs drat-trim).

use std::time::Instant;

use satkit::{DratFormat, Solver, Status, check_drat, check_model, dimacs};

#[test]
fn committed_satlib_sample() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/satlib");
    let mut names: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names.len(), 28);
    let (mut sat, mut unsat, mut lemmas) = (0, 0, 0u64);
    let t0 = Instant::now();
    for name in &names {
        let cnf = dimacs::parse_cnf(&std::fs::read(format!("{dir}/{name}")).unwrap()).unwrap();
        let mut s = Solver::new();
        s.record_proof(DratFormat::Binary);
        cnf.load_into(&mut s);
        match s.solve() {
            Status::Sat => {
                assert!(name.starts_with("uf"), "{name}: SAT but in an unsatisfiable set");
                assert_eq!(check_model(&cnf, s.model()), Ok(()), "{name}");
                sat += 1;
            }
            Status::Unsat => {
                assert!(name.starts_with("uuf"), "{name}: UNSAT but in a satisfiable set");
                let r = check_drat(&cnf, &s.take_proof().unwrap().bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
                lemmas += r.lemmas;
                unsat += 1;
            }
            Status::Unknown => unreachable!(),
        }
    }
    println!(
        "satlib sample: {sat} uf50/100/250 SAT with models checked, {unsat} uuf50/100/250 UNSAT with DRAT proofs checked ({lemmas} lemmas), {:.1} s",
        t0.elapsed().as_secs_f64()
    );
}

/// `SATKIT_SATLIB_OUT=dir`: solve every `*.cnf` under `SATKIT_SATLIB_IN` and write
/// `<name>.model` or `<name>.drat` (binary) next to an answer list, for the external
/// checkers in verify-full.
#[test]
fn dump_for_external_checkers() {
    let (Ok(inp), Ok(out)) = (std::env::var("SATKIT_SATLIB_IN"), std::env::var("SATKIT_SATLIB_OUT")) else { return };
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(&inp)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "cnf") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut answers = String::new();
    for p in &files {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        let cnf = dimacs::parse_cnf(&std::fs::read(p).unwrap()).unwrap();
        let mut s = Solver::new();
        s.record_proof(DratFormat::Binary);
        cnf.load_into(&mut s);
        let t0 = Instant::now();
        let st = s.solve();
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        match st {
            Status::Sat => {
                std::fs::write(format!("{out}/{name}.model"), dimacs::write_model(s.model())).unwrap();
                answers += &format!("{}\tSAT\t{ms:.1}\n", p.display());
            }
            Status::Unsat => {
                std::fs::write(format!("{out}/{name}.drat"), s.take_proof().unwrap().bytes).unwrap();
                answers += &format!("{}\tUNSAT\t{ms:.1}\n", p.display());
            }
            Status::Unknown => unreachable!(),
        }
    }
    std::fs::write(format!("{out}/answers.tsv"), answers).unwrap();
    println!("satlib dump: {} instances", files.len());
}
