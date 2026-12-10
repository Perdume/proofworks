//! The command line: solve → verify, edited results refused, names checked with line
//! numbers, the four-way comparison, score tables.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_choicealloc");

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("choicealloc-cli-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(BIN).args(args).current_dir(cwd).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn write(d: &Path, name: &str, body: &str) {
    std::fs::write(d.join(name), body).unwrap();
}

/// A small school: 40 students, 6 clubs, three grades, two students share a name.
fn school(d: &Path) {
    let clubs = ["코딩반", "축구부", "밴드, 보컬", "독서반", "\"요리\"반", "미술반"];
    let mut cap = String::from("동아리,정원\n");
    for (k, c) in clubs.iter().enumerate() {
        let q = if c.contains([',', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.to_string() };
        cap.push_str(&format!("{q},{}\n", if k == 0 { 5 } else { 7 }));
    }
    write(d, "cap.csv", &cap);
    let mut s: u64 = 12345;
    let mut next = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 33) as usize
    };
    let mut rows = String::from("\u{feff}번호,이름,1지망,2지망,3지망,학년\r\n");
    let mut names = Vec::new();
    for i in 0..40 {
        let mut c: Vec<usize> = Vec::new();
        while c.len() < 3 {
            let x = next() % 6;
            let x = if next() % 3 == 0 { 0 } else { x };
            if !c.contains(&x) {
                c.push(x);
            }
        }
        let q = |k: usize| {
            let c = clubs[k];
            if c.contains([',', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.to_string() }
        };
        let name = if i == 7 { "학생3".to_string() } else { format!("학생{i}") };
        rows.push_str(&format!("{},{name},{},{},{},{}\r\n", i + 1, q(c[0]), q(c[1]), q(c[2]), 1 + i % 3));
        names.push(name);
    }
    write(d, "in.csv", &rows);
    let mut order: Vec<String> = names.clone();
    for i in (1..order.len()).rev() {
        order.swap(i, next() % (i + 1));
    }
    write(d, "order.txt", &(order.join("\n") + "\n"));
}

#[test]
fn solve_then_verify_and_refuse_edits() {
    let d = dir("solve");
    school(&d);
    for extra in [&[][..], &["--policy", "rank-maximal"][..], &["--strict-lottery", "--priority", "학년=3,2"][..]] {
        let mut args =
            vec!["solve", "in.csv", "--cap", "cap.csv", "--seed-order", "order.txt", "--cert", "c.json", "-o", "r.csv"];
        args.extend_from_slice(extra);
        let o = run(&args, &d);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        assert!(text(&o.stderr).contains("1지망"));
        let result = std::fs::read_to_string(d.join("r.csv")).unwrap();
        assert!(result.starts_with("이름,배정,지망\n"));
        assert!(result.contains("\"밴드, 보컬\"") || result.contains("\"\"\"요리\"\"반\""));
        // again: the same bytes
        let o2 = run(&args, &d);
        assert_eq!(o2.status.code(), Some(0));
        assert_eq!(std::fs::read_to_string(d.join("r.csv")).unwrap(), result);
        let v = run(&["verify", "in.csv", "--cap", "cap.csv", "r.csv", "c.json"], &d);
        assert_eq!(v.status.code(), Some(0), "{}", text(&v.stderr));
        assert!(text(&v.stdout).starts_with("최선임이 확인됐어요"));
        // move one student to another club in the result
        let mut lines: Vec<String> = result.lines().map(String::from).collect();
        let (from, to) = if lines[1].contains(",코딩반,") { ("코딩반", "독서반") } else { ("", "코딩반") };
        let parts: Vec<&str> = lines[1].splitn(2, ',').collect();
        lines[1] = if from.is_empty() { format!("{},{to},", parts[0]) } else { lines[1].replacen(from, to, 1) };
        write(&d, "edited.csv", &(lines.join("\n") + "\n"));
        let e = run(&["verify", "in.csv", "--cap", "cap.csv", "edited.csv", "c.json"], &d);
        assert_eq!(e.status.code(), Some(1), "an edited result was accepted");
        assert!(text(&e.stderr).contains("거절"));
    }
}

#[test]
fn names_are_checked_with_line_numbers() {
    let d = dir("names");
    school(&d);
    let body = std::fs::read_to_string(d.join("in.csv")).unwrap().replacen("독서반", "독서 반", 1);
    write(&d, "typo.csv", &body);
    let o = run(&["solve", "typo.csv", "--cap", "cap.csv"], &d);
    assert_eq!(o.status.code(), Some(1));
    let err = text(&o.stderr);
    assert!(err.contains("typo.csv") && err.contains("줄") && err.contains("'독서 반'"), "{err}");
    // a seed order that misses someone, an ambiguous name in a fixed file
    write(&d, "short.txt", "학생0\n");
    let o = run(&["solve", "in.csv", "--cap", "cap.csv", "--seed-order", "short.txt"], &d);
    assert_eq!(o.status.code(), Some(1));
    write(&d, "fixed.csv", "이름,자리\n학생3,코딩반\n");
    let o = run(&["solve", "in.csv", "--cap", "cap.csv", "--fixed", "fixed.csv"], &d);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("여럿"));
    write(&d, "fixed.csv", "학생5,코딩반\n");
    write(&d, "forbid.csv", "이름,자리\n학생6,축구부\n");
    let o = run(
        &[
            "solve",
            "in.csv",
            "--cap",
            "cap.csv",
            "--fixed",
            "fixed.csv",
            "--forbid",
            "forbid.csv",
            "--cert",
            "c.json",
            "-o",
            "r.csv",
        ],
        &d,
    );
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let r = std::fs::read_to_string(d.join("r.csv")).unwrap();
    assert!(r.contains("학생5,코딩반,고정"));
    assert!(!r.contains("학생6,축구부"));
    let v = run(&["verify", "in.csv", "--cap", "cap.csv", "r.csv", "c.json"], &d);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v.stderr));
    // usage errors
    assert_eq!(run(&["solve", "in.csv"], &d).status.code(), Some(2));
    assert_eq!(run(&["solve", "missing.csv", "--cap", "cap.csv"], &d).status.code(), Some(2));
    assert_eq!(run(&["solve", "in.csv", "--cap", "cap.csv", "--policy", "best"], &d).status.code(), Some(2));
    assert_eq!(run(&["frobnicate"], &d).status.code(), Some(2));
}

#[test]
fn compare_lists_four_methods() {
    let d = dir("compare");
    school(&d);
    let o = run(&["compare", "in.csv", "--cap", "cap.csv", "--seed-order", "order.txt"], &d);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "방식,1지망,2지망,3지망,미배정");
    assert_eq!(lines.len(), 5);
    let unassigned: Vec<u32> = lines[1..].iter().map(|l| l.rsplit(',').next().unwrap().parse().unwrap()).collect();
    assert!(unassigned[0] <= unassigned[2] && unassigned[0] <= unassigned[3]);
}

#[test]
fn score_tables_and_their_certificates() {
    let d = dir("pairs");
    let reviewers = ["김", "이", "박", "최", "정"];
    write(
        &d,
        "cap.csv",
        &(String::from("위원,정원\n") + &reviewers.iter().map(|r| format!("{r},5\n")).collect::<String>()),
    );
    let mut t = String::from("이름,김,이,박,최,정\n");
    for i in 0..8 {
        let row: Vec<String> = (0..5)
            .map(|j| if (i + j) % 7 == 0 { "x".to_string() } else { ((i * 3 + j * 5) % 4).to_string() })
            .collect();
        t.push_str(&format!("지원자{i},{}\n", row.join(",")));
    }
    write(&d, "scores.csv", &t);
    let o = run(
        &["pairs", "scores.csv", "--cap", "cap.csv", "--per", "3", "--even", "--cert", "c.json", "-o", "r.csv"],
        &d,
    );
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("못 채운 자리 0"));
    let r = std::fs::read_to_string(d.join("r.csv")).unwrap();
    assert!(r.starts_with("이름,자리1,자리2,자리3\n"));
    let v = run(&["verify", "scores.csv", "--cap", "cap.csv", "r.csv", "c.json"], &d);
    assert_eq!(v.status.code(), Some(0), "{}", text(&v.stderr));
    // give applicant 0 an excluded reviewer
    let mut lines: Vec<String> = r.lines().map(String::from).collect();
    lines[1] = "지원자0,김,이,정".to_string();
    write(&d, "bad.csv", &(lines.join("\n") + "\n"));
    let e = run(&["verify", "scores.csv", "--cap", "cap.csv", "bad.csv", "c.json"], &d);
    assert_eq!(e.status.code(), Some(1));
    // a choices certificate does not verify a score table
    let p = run(&["pairs", "scores.csv", "--cap", "cap.csv"], &d);
    assert_eq!(p.status.code(), Some(2), "pairs without --per is a usage error");
}
