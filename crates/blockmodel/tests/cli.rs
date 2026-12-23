//! The command line tool end to end: encode (WCNF and CNF, file and standard input),
//! solve (satkit library), decode both solution formats, check a good and a hand-broken
//! plan in text and JSON, bound, stats, and the errors.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use blockmodel::{Model, decode, encode};
use common::*;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_blockmodel"))
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("blockmodel-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn text(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap()
}

#[test]
fn cli() {
    // 240 students, 5 choices, 6 blocks: every choice fits, proven in a second or two.
    let m = school(1, 240, 6, 5);
    let model = tmp("model.json");
    std::fs::write(&model, m.to_json()).unwrap();
    let model = model.to_str().unwrap();
    // encode: WCNF on stdout matches the library's text, sizes on stderr; --cnf -o FILE.
    let (w, dec) = encode(&m).unwrap();
    let out = bin().args(["encode", model]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(text(&out.stdout), w.to_dimacs());
    assert!(text(&out.stderr).contains(&format!("{} variables", w.num_vars)));
    let cnf = tmp("model.cnf");
    assert!(bin().args(["encode", "--cnf", "-o", cnf.to_str().unwrap(), model]).status().unwrap().success());
    assert!(std::fs::read_to_string(&cnf).unwrap().starts_with(&format!("p cnf {} {}\n", w.num_vars, w.hard.len())));
    // The model on standard input.
    let mut child = bin().args(["encode", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(m.to_json().as_bytes()).unwrap();
    assert_eq!(text(&child.wait_with_output().unwrap().stdout), w.to_dimacs());

    // Solve in-process, hand the answer to `decode` in both formats, then `check` it.
    let res = solve(&w, &[], None);
    assert_eq!(res.cost, Some(0));
    let plan = decode(&dec, &res.model).unwrap();
    let bits: String = res.model.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let lits: Vec<String> =
        res.model.iter().enumerate().map(|(i, &b)| format!("{}{}", if b { "" } else { "-" }, i + 1)).collect();
    for (name, sol) in [
        ("bits.sol", format!("o 0\ns OPTIMUM FOUND\nv {bits}\n")),
        ("lits.sol", format!("s SATISFIABLE\nv {} 0\n", lits.join(" "))),
    ] {
        let path = tmp(name);
        std::fs::write(&path, sol).unwrap();
        let out = bin().args(["decode", model, path.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(text(&out.stdout).trim(), plan.to_json(&m));
        let pj = tmp(&format!("{name}.json"));
        std::fs::write(&pj, &out.stdout).unwrap();
        let out = bin().args(["check", model, pj.to_str().unwrap()]).output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(text(&out.stdout), "쓸 수 있는 편성표: 반드시 지킬 규칙 위반 0건, 넣지 못한 선택 0개\n");
    }

    // A hand-broken plan: the first student of the first section is taken out of it.
    let mut broken = plan.clone();
    let gone = broken.sections[0].students.remove(0);
    let course = &m.courses[broken.sections[0].course].id;
    let pj = tmp("broken.json");
    std::fs::write(&pj, broken.to_json(&m)).unwrap();
    let out = bin().args(["check", model, pj.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let t = text(&out.stdout);
    assert!(
        t.contains(&format!("[반드시] {}: {course}", m.students[gone].id)) && t.contains("어느 반에도 없음"),
        "{t}"
    );
    assert!(t.ends_with("쓸 수 없는 편성표: 반드시 지킬 규칙 위반 1건, 넣지 못한 선택 0개\n"), "{t}");
    let out = bin().args(["check", "--json", model, pj.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let t = text(&out.stdout);
    assert!(
        t.starts_with("{\"input\":")
            && t.contains("\"ok\":false,\"findings\":[{\"rule\":\"blockmodel/missing\",\"severity\":\"high\""),
        "{t}"
    );
    assert!(t.contains("\"hard\":true,\"cost\":0}") && t.contains("\"feasible\":false"), "{t}");
    assert_eq!(t.lines().count(), 1);

    // bound: nothing found on the school; three single-section courses in two blocks.
    let out = bin().args(["bound", model]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "미리 찾은 걸림돌 없음 (풀어 봐야 압니다)\n");
    let tight = tmp("tight.json");
    std::fs::write(
        &tight,
        r#"{"blocks": ["A", "B"], "courses": ["물리학", "화학", "경제"],
            "students": [{"id": "1", "courses": ["물리학", "화학"]}, {"id": "2", "courses": ["화학", "경제"]},
                         {"id": "3", "courses": ["물리학", "경제"]}]}"#,
    )
    .unwrap();
    let out = bin().args(["bound", tight.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let t = text(&out.stdout);
    assert!(
        t.starts_with("과목 3개(물리학, 화학, 경제)") && t.ends_with("어떤 편성이든 선택을 최소 1개 넣지 못합니다\n"),
        "{t}"
    );
    let out = bin().args(["bound", "--json", tight.to_str().unwrap()]).output().unwrap();
    let t = text(&out.stdout);
    assert!(t.contains("\"rule\":\"blockmodel/must-drop\"") && t.contains("\"drops\":1"), "{t}");

    // stats.
    let out = bin().args(["stats", model]).output().unwrap();
    assert!(out.status.success());
    let t = text(&out.stdout);
    assert!(t.starts_with("{\"blocks\":6,\"courses\":20,") && t.contains("\"students\":240,\"choices\":1200,"), "{t}");
    assert!(t.contains(&format!("\"variables\":{},", w.num_vars)), "{t}");
    println!("cli: encode (file, -o, stdin), decode (bits and literals), check (good, broken, --json), bound, stats");
}

#[test]
fn cli_errors() {
    let m = Model::from_json(
        r#"{"blocks": ["A"], "courses": ["물리학"], "students": [{"id": "1", "courses": ["물리학"]}]}"#,
    )
    .unwrap();
    let model = tmp("small.json");
    std::fs::write(&model, m.to_json()).unwrap();
    let model = model.to_str().unwrap();
    let bad = tmp("bad.json");
    std::fs::write(&bad, r#"{"blocks": [], "courses": [], "students": []}"#).unwrap();
    let unsat = tmp("unsat.sol");
    std::fs::write(&unsat, "s UNSATISFIABLE\n").unwrap();
    let wrong = tmp("wrong-plan.json");
    std::fs::write(&wrong, r#"{"sections": [{"course": "화학", "block": "A", "students": ["1"]}]}"#).unwrap();
    for (args, want) in [
        (vec!["encode", "/no/such/file.json"], "/no/such/file.json"),
        (vec!["encode", bad.to_str().unwrap()], "블록이 하나 이상 있어야 합니다"),
        (vec!["encode", "--json", model], "unknown option --json"),
        (vec!["check", "-o", "x", model, model], "-o is only for encode"),
        (vec!["check", model], "check needs 2 file name(s)"),
        (vec!["decode", model, unsat.to_str().unwrap()], "found no plan"),
        (vec!["check", model, wrong.to_str().unwrap()], "없는 과목 '화학'"),
        (vec!["frobnicate", model], "unknown command 'frobnicate'"),
    ] {
        let out = bin().args(&args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(text(&out.stderr).contains(want), "{args:?}: {}", text(&out.stderr));
    }
}
