//! The command line tool end to end: encode, solve (satkit library), decode both solution
//! formats, check, capacity, stats, and errors.

mod common;

use std::process::Command;

use common::*;
use rostermodel::{Model, encode};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rostermodel"))
}

fn data(name: &str) -> String {
    format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rostermodel-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn cli() {
    let model = data("p13.json");
    let m = Model::from_json(&std::fs::read_to_string(&model).unwrap()).unwrap();
    // encode: WCNF on stdout matches the library's text; --cnf is the hard part.
    let out = bin().args(["encode", &model]).output().unwrap();
    assert!(out.status.success());
    let (w, dec) = encode(&m).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), w.to_dimacs());
    assert!(String::from_utf8_lossy(&out.stderr).contains("13262 variables"));
    let cnf = tmp("p13.cnf");
    assert!(bin().args(["encode", "--cnf", "-o", cnf.to_str().unwrap(), &model]).status().unwrap().success());
    assert!(std::fs::read_to_string(&cnf).unwrap().starts_with(&format!("p cnf {} {}\n", w.num_vars, w.hard.len())));
    // Solve in-process, hand the answer to `decode` in both formats, then `check` it.
    let res = solve(&w, &[], None);
    let bits: String = res.model.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let lits: Vec<String> = res
        .model
        .iter()
        .enumerate()
        .map(|(i, &b)| if b { format!("{}", i + 1) } else { format!("-{}", i + 1) })
        .collect();
    for (name, text) in [
        ("bits.sol", format!("o 0\ns OPTIMUM FOUND\nv {bits}\n")),
        ("lits.sol", format!("s SATISFIABLE\nv {} 0\n", lits.join(" "))),
    ] {
        let sol = tmp(name);
        std::fs::write(&sol, text).unwrap();
        let out = bin().args(["decode", &model, sol.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let roster = tmp(&format!("{name}.json"));
        std::fs::write(&roster, &out.stdout).unwrap();
        let r = rostermodel::decode(&dec, &res.model).unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), r.to_json(&m));
        let out = bin().args(["check", &model, roster.to_str().unwrap()]).output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(String::from_utf8(out.stdout).unwrap().contains("쓸 수 있는 근무표: 반드시 지킬 규칙 위반 0건"));
    }
    // A hand-edited roster: one nurse's day 1 changed to N after the previous day... check reports it.
    let r = rostermodel::decode(&dec, &res.model).unwrap();
    let mut edited = r.clone();
    let nurse = (0..25).find(|&p| r.get(p, 1) == 0).unwrap(); // works D on day 2
    edited.set(nurse, 0, 2); // N on day 1, so N→D
    let ej = tmp("edited.json");
    std::fs::write(&ej, edited.to_json(&m)).unwrap();
    let out = bin().args(["check", "--json", &model, ej.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("{\"input\":") && text.contains("\"ok\":false,\"findings\":[{\"rule\":\"rostermodel/"), "{text}");
    assert!(text.contains("\"feasible\":false"), "{text}");
    assert!(text.contains("금지된 순서 N→D"), "{text}");
    // capacity and stats.
    let out = bin().args(["capacity", &data("p13-understaffed.json")]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stdout).unwrap().contains("최소 45칸 부족"));
    let out = bin().args(["capacity", "--json", &model]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8(out.stdout).unwrap().contains("\"bound\":0"));
    let out = bin().args(["stats", &model]).output().unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().starts_with("{\"variables\":13262,\"cell_variables\":3100,"));
    // Errors: exit 2 with a message.
    let bad = tmp("bad.json");
    std::fs::write(&bad, r#"{"days": 3, "shifts": ["D"], "rules": [{"type": "cover", "shift": "Q", "min": 1}]}"#)
        .unwrap();
    let out = bin().args(["encode", bad.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("rules[0].shift: 알 수 없는 근무 'Q'"));
    let unsat = tmp("unsat.sol");
    std::fs::write(&unsat, "s UNSATISFIABLE\n").unwrap();
    assert_eq!(bin().args(["decode", &model, unsat.to_str().unwrap()]).output().unwrap().status.code(), Some(2));
    assert_eq!(bin().args(["encode", "--nope", &model]).output().unwrap().status.code(), Some(2));
    assert_eq!(bin().output().unwrap().status.code(), Some(2));
    let _ = std::fs::remove_dir_all(cnf.parent().unwrap());
    println!(
        "cli: encode (WCNF and CNF), decode (bit string and literal lines), check (text and JSON, edited roster caught), capacity, stats, errors"
    );
}
