//! The command line tool end to end: solve with a proof, check it, check a model, MaxSAT.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_satkit"))
}

fn tmp(name: &str, body: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("satkit-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn cli() {
    // Pigeonhole 4 into 3: unsatisfiable, proof checked by `satkit check`.
    let mut php = String::from("p cnf 12 22\n");
    let v = |p: usize, h: usize| p * 3 + h + 1;
    for p in 0..4 {
        php += &format!("{} {} {} 0\n", v(p, 0), v(p, 1), v(p, 2));
    }
    for h in 0..3 {
        for a in 0..4 {
            for b in a + 1..4 {
                php += &format!("-{} -{} 0\n", v(a, h), v(b, h));
            }
        }
    }
    let cnf = tmp("php.cnf", php.as_bytes());
    for (flag, name) in [("", "php.drat"), ("--binary-proof", "php.bdrat")] {
        let proof = tmp(name, b"");
        let mut c = bin();
        c.args(["solve", "--proof", &proof]);
        if !flag.is_empty() {
            c.arg(flag);
        }
        let o = c.arg(&cnf).output().unwrap();
        assert_eq!(o.status.code(), Some(20));
        assert!(String::from_utf8_lossy(&o.stdout).contains("s UNSATISFIABLE"));
        let o = bin().args(["check", &cnf, &proof]).output().unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
        assert!(String::from_utf8_lossy(&o.stdout).contains("s VERIFIED"));
    }
    // A wrong proof is rejected.
    let bad = tmp("bad.drat", b"1 0\n0\n");
    let o = bin().args(["check", &cnf, &bad]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));

    // Satisfiable: model printed and confirmed by `satkit model`.
    let sat = tmp("sat.cnf", b"p cnf 3 3\n1 2 0\n-1 3 0\n-3 -2 0\n");
    let o = bin().args(["solve", &sat]).output().unwrap();
    assert_eq!(o.status.code(), Some(10));
    let out = tmp("sat.out", &o.stdout);
    let o = bin().args(["model", &sat, &out]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let wrong = tmp("wrong.out", b"v -1 -2 -3 0\n");
    let o = bin().args(["model", &sat, &wrong]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));

    // Assumptions: the failed ones are printed.
    let o = bin().args(["solve", "--assume", "1 2", &sat]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(20), "{text}");
    assert!(text.contains("c failed"), "{text}");

    // MaxSAT, 2022 format.
    let w = tmp("w.wcnf", b"h 1 2 0\n4 -1 0\n2 -2 0\n1 1 0\n");
    let o = bin().args(["maxsat", &w]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(30), "{text}");
    assert!(text.contains("s OPTIMUM FOUND") && text.contains("\no 3\n"), "{text}");
    assert!(text.contains("\nv 01\n"), "{text}");

    // Errors: exit 2.
    let junk = tmp("junk.cnf", b"p cnf 1 1\n2 0\n");
    assert_eq!(bin().args(["solve", &junk]).output().unwrap().status.code(), Some(2));
    assert_eq!(bin().arg("nonsense").output().unwrap().status.code(), Some(2));
    println!("cli: solve (text and binary DRAT), check, model, assumptions, maxsat, errors");
}
