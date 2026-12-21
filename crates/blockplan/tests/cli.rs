//! The command line: import, bound, solve, check, xlsx and wcnf on a made-up school, with
//! the exit codes CLI.md asks for.

mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

use blockmodel::json::{self, Value};
use common::*;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_blockplan"))
}

fn run(args: &[&str]) -> Output {
    bin().args(args).output().unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("blockplan-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn line(o: &Output) -> Value {
    let text = out(o);
    assert_eq!(text.lines().count(), 1, "{text}");
    json::parse(text.trim()).unwrap()
}

#[test]
fn cli() {
    let d = dir("flow");
    let p = |n: &str| d.join(n).to_string_lossy().into_owned();
    let kids = kids(41, 240, 5);
    std::fs::write(p("신청.csv"), cp949(&csv(&marks_rows(&kids, "O")))).unwrap();

    let o = run(&[
        "import",
        &p("신청.csv"),
        "--blocks",
        "6",
        "--rooms",
        "10",
        "--max",
        "28",
        "--min",
        "5",
        "-o",
        &p("p.json"),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("학생 240명"), "{}", out(&o));
    let o = run(&["import", &p("신청.csv"), "--json"]);
    assert_eq!(o.status.code(), Some(0));
    let j = line(&o);
    assert_eq!(j.get("ok"), Some(&Value::Bool(true)));
    assert_eq!(j.get("registration").and_then(|r| r.get("students")), Some(&Value::Int(240)));

    let o = run(&["bound", &p("p.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));

    let o = run(&["solve", &p("p.json"), "--polls", "40000", "-o", &p("plan.json")]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("조정이 필요한 선택이 없어요"), "{}", out(&o));
    let o = run(&["check", &p("p.json"), &p("plan.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0));
    let j = line(&o);
    assert_eq!(j.get("findings"), Some(&Value::Arr(vec![])));

    let o = run(&["xlsx", &p("p.json"), &p("plan.json"), "-o", &p("편성.xlsx"), "--title", "2학년"]);
    assert_eq!(o.status.code(), Some(0));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("편성.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets[0].1[0][0], "2학년");

    let o = run(&["wcnf", &p("p.json"), "-o", &p("p.wcnf")]);
    assert_eq!(o.status.code(), Some(0));
    assert!(std::fs::metadata(p("p.wcnf")).unwrap().len() > 1000);

    // Too few blocks: choices left out (exit 1), each a finding; no time at all: exit 3.
    let o = run(&["import", &p("신청.csv"), "--blocks", "4", "-o", &p("four.json")]);
    assert!(o.status.success());
    let o = run(&["bound", &p("four.json")]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let o = run(&["solve", &p("four.json"), "--polls", "2000", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let j = line(&o);
    let Some(Value::Arr(fs)) = j.get("findings") else { panic!() };
    assert!(fs.len() >= 240, "every student has five choices and four blocks: {}", fs.len());
    assert!(fs.iter().all(|f| f.get("rule") == Some(&json::s("blockplan/left-out"))));
    let o = run(&["solve", &p("four.json"), "--polls", "1"]);
    assert_eq!(o.status.code(), Some(3));

    // Input and usage errors.
    std::fs::write(p("bad.json"), "{").unwrap();
    let o = run(&["solve", &p("bad.json"), "--json"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(line(&o).get("error").is_some());
    assert_eq!(run(&["solve", &p("p.json"), "--max", "3"]).status.code(), Some(2));
    assert_eq!(run(&["frobnicate", &p("p.json")]).status.code(), Some(2));
    assert_eq!(run(&["solve", "/nonexistent/p.json"]).status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&d);
}
